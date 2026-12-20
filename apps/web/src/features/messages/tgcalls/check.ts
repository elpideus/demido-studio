/* A check of the ported call code, run in Node by apps/web/scripts/check-tgcalls.mjs (DECISIONS G49): two phones'
   key exchange agree on one key and the same emojis and refuse what is tampered with; two signaling channels carry
   messages both ways over their SCTP, in order, a large one in pieces, with packets lost and sent again. */
import { CallKeyExchange } from './lib/calls/signaling/callKeyExchange'
import { SignalingChannel } from './lib/calls/signaling/signalingChannel'
import { bufferFromHex } from './util/encoding/buffer'
import { EMOJI_DATA, EMOJI_OFFSETS } from './util/phoneCallEmojiConstants'

const PRIME = bufferFromHex(
  'c71caeb9c6b1c9048e6c522f70f13f73980d40238e3e21c14934d037563d930f48198a0aa7c14058229493d22530f4dbfa336f6e0ac925139543aed44cce7c37'
  + '20fd51f69458705ac68cd4fe6b6b13abdc9746512969328454f18faf8c595f642477fe96bb2a941d5bcd1d4ac8cc49880708fa9b378e3c4f3a9060bee67cf9a'
  + '4a4a695811051907e162753b56b0f6b410dba74d8a84b2a14b3144e0ef1284754fd17ed950d5965b4b9dd46582db1178d169c6bc465b0d6ff9ca3928fef5b9ae'
  + '4e418fc15e83ebea0f87fa9ff5eed70050ded2849f47bf959d956850ce929851f0d8115f635b105ee2e4e15d04b2454bf6f4fadf034b10403119cd8e3b92fcc5b',
)

function ok(what: boolean, said: string) {
  if (!what) throw new Error(`failed: ${said}`)
  console.log(`ok: ${said}`)
}

async function throws(run: () => unknown, said: string) {
  try {
    await run()
  } catch {
    console.log(`ok: ${said}`)
    return
  }
  throw new Error(`failed: ${said}`)
}

const dh = () => ({ p: PRIME, g: 3, random: crypto.getRandomValues(new Uint8Array(256)) })
const table = { data: EMOJI_DATA, offsets: EMOJI_OFFSETS }
const setTimer = (callback: () => void, ms: number) => { const t = setTimeout(callback, ms); return () => clearTimeout(t) }

export async function check() {
  // The key exchange, as Telegram carries it: the caller's hash, the answer's half, the caller's half.
  const a = new CallKeyExchange(true)
  const b = new CallKeyExchange(false)
  const gAHash = await a.requestCall(dh())
  const gB = b.acceptCall(dh(), gAHash)
  const mine = await a.confirmCall({ peerValue: gB, emojiTable: table })
  const theirs = await b.confirmCall({ peerValue: mine.gA, emojiTable: table, expectedKeyFingerprint: mine.keyFingerprint })
  a.verifyKeyFingerprint(mine.keyFingerprint)
  const keyA = a.getVerifiedKey()!
  const keyB = b.getVerifiedKey()!
  ok(keyA.length === 256 && keyA.every((x, i) => x === keyB[i]), 'both phones hold one 256-byte key')
  ok(mine.emojis === theirs.emojis && [...new Intl.Segmenter().segment(mine.emojis)].length === 4, `both show the same four emojis (${mine.emojis})`)
  await throws(() => new CallKeyExchange(true).requestCall({ ...dh(), p: PRIME.map((x, i) => (i === 255 ? x ^ 2 : x)) }), 'a prime not Telegram\'s is refused')
  const c = new CallKeyExchange(false)
  c.acceptCall(dh(), gAHash)
  const forged = mine.gA.slice()
  forged[10] ^= 1
  await throws(() => c.confirmCall({ peerValue: forged, emojiTable: table, expectedKeyFingerprint: mine.keyFingerprint }), 'a half that is not the one promised is refused')
  const d = new CallKeyExchange(false)
  d.acceptCall(dh(), gAHash)
  await throws(() => d.confirmCall({ peerValue: mine.gA, emojiTable: table, expectedKeyFingerprint: '1' }), 'a fingerprint that does not match is refused')
  await throws(() => a.confirmCall({ peerValue: gB, emojiTable: table }), 'a key is made once a call')

  // Signaling both ways over SCTP, with one packet in five lost on the way.
  let lost = 0
  const heard: { a: unknown[]; b: unknown[] } = { a: [], b: [] }
  // eslint-disable-next-line prefer-const
  let chA: SignalingChannel, chB: SignalingChannel
  const carry = (to: () => SignalingChannel, into: unknown[]) => (packet: Uint8Array) => {
    if (Math.random() < 0.2) { lost++; return }
    setTimeout(() => { void to().receive(packet).then((m) => into.push(...m)) }, 5)
  }
  chA = new SignalingChannel({ key: keyA, isOutgoing: true, setTimer, onPacket: carry(() => chB, heard.b) })
  chB = new SignalingChannel({ key: keyB, isOutgoing: false, setTimer, onPacket: carry(() => chA, heard.a) })
  const large = Array.from({ length: 3000 }, () => Math.random().toString(36).slice(2)).join(' ')
  for (let i = 0; i < 20; i++) void chA.send({ '@type': 'Candidates', n: i })
  void chA.send({ '@type': 'Large', text: large })
  for (let i = 0; i < 10; i++) void chB.send({ '@type': 'MediaState', n: i })
  const until = Date.now() + 20000
  while ((heard.b.length < 21 || heard.a.length < 10) && Date.now() < until) await new Promise((r) => setTimeout(r, 50))
  const nb = heard.b.map((m) => (m as { n?: number }).n)
  ok(heard.b.length === 21 && nb.slice(0, 20).every((n, i) => n === i), `20 messages one way, in order (${lost} packets lost and sent again)`)
  ok((heard.b[20] as { text: string }).text === large, `a message of ${Math.round(large.length / 1024)} KB, in pieces, whole`)
  ok(heard.a.length === 10 && heard.a.every((m, i) => (m as { n: number }).n === i), '10 messages the other way, in order')
  // Packets from another key are dropped.
  const other = new SignalingChannel({ key: crypto.getRandomValues(new Uint8Array(256)), isOutgoing: true, shouldUseSctp: false, setTimer, onPacket: (p) => { void chB.receive(p).then((m) => heard.b.push(...m)) } })
  await other.send({ '@type': 'Candidates', n: 99 })
  await new Promise((r) => setTimeout(r, 200))
  ok(heard.b.length === 21, 'a packet under another key is dropped')
  chA.destroy(); chB.destroy(); other.destroy()
}
