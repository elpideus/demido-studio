// Telegram's side of calls, stood in for, for a trial of the window with no real account (DECISIONS G49): two
// development servers, each with a stand-in Telegram account (DEMIDO_DEV_LINKED=stand-in), the second as another
// phone (DEMIDO_DEV_TELEGRAM_ME=100:Charles), both pointed here (DEMIDO_DEV_TELEGRAM_CALLS=http://127.0.0.1:8463).
// It carries what Telegram's servers carry: a call's states and the key exchange's public values from one phone to
// the other, and their signaling, untouched. The call itself goes straight between the two windows (WebRTC, no
// TURN). Run: node core/dev/telegram-calls-stand-in.mjs [port]
import { createServer } from 'node:http'
import { randomBytes } from 'node:crypto'

const port = Number(process.argv[2] ?? 8463)
// Telegram's 2048-bit prime for calls, the one Telegram Web A checks for, with generator 3.
const PRIME = Buffer.from(
  'c71caeb9c6b1c9048e6c522f70f13f73980d40238e3e21c14934d037563d930f48198a0aa7c14058229493d22530f4dbfa336f6e0ac925139543aed44cce7c37'
  + '20fd51f69458705ac68cd4fe6b6b13abdc9746512969328454f18faf8c595f642477fe96bb2a941d5bcd1d4ac8cc49880708fa9b378e3c4f3a9060bee67cf9a'
  + '4a4a695811051907e162753b56b0f6b410dba74d8a84b2a14b3144e0ef1284754fd17ed950d5965b4b9dd46582db1178d169c6bc465b0d6ff9ca3928fef5b9ae'
  + '4e418fc15e83ebea0f87fa9ff5eed70050ded2849f47bf959d956850ce929851f0d8115f635b105ee2e4e15d04b2454bf6f4fadf034b10403119cd8e3b92fcc5b',
  'hex',
)
const PROTOCOL = ['13.0.0']

const calls = new Map()
// Ids that differ from one run to the next, as Telegram's never repeat.
let made = (Math.floor(Date.now() / 1000) % 100000) * 10
const queues = new Map()
const waiting = new Map()

function tell(who, update) {
  const q = queues.get(who) ?? []
  q.push(update)
  queues.set(who, q)
  const w = waiting.get(who)
  if (w) { waiting.delete(who); w() }
}

const other = (call, me) => (call.admin === me ? call.participant : call.admin)
const base = (c) => ({ id: c.id, access_hash: c.access_hash, admin: c.admin, participant: c.participant, video: c.video, date: c.date, protocol: PROTOCOL })
const active = (c, gAOrB) => ({ ...base(c), state: 'active', g_a_or_b: gAOrB, fingerprint: c.fingerprint, p2p: true, connections: [], custom: null, started: Math.floor(Date.now() / 1000) })

function ask(me, what) {
  const c = calls.get(String(what.call))
  switch (what.do) {
    case 'call_dh': return { g: 3, p: PRIME.toString('base64'), random: randomBytes(256).toString('base64') }
    case 'call_config': return { data: '{}' }
    case 'call_request': {
      made++
      const call = { id: String(7000 + made), access_hash: String(1000 + made), admin: me, participant: String(what.user), video: what.video === true, date: Math.floor(Date.now() / 1000), g_a_hash: what.g_a_hash }
      calls.set(call.id, call)
      tell(call.participant, { call: { ...base(call), state: 'requested', g_a_hash: call.g_a_hash } })
      return { call: { ...base(call), state: 'waiting' } }
    }
    case 'call_received':
      if (!c) return { error: 'CALL_PEER_INVALID' }
      tell(c.admin, { call: { ...base(c), state: 'waiting', received: Math.floor(Date.now() / 1000) } })
      return {}
    case 'call_accept':
      if (!c || me !== c.participant) return { error: 'CALL_PEER_INVALID' }
      c.g_b = what.g_b
      tell(c.admin, { call: { ...base(c), state: 'accepted', g_b: c.g_b } })
      return { call: { ...base(c), state: 'waiting' } }
    case 'call_confirm':
      if (!c || me !== c.admin || !c.g_b) return { error: 'CALL_PEER_INVALID' }
      c.g_a = what.g_a
      c.fingerprint = what.fingerprint
      tell(c.participant, { call: active(c, c.g_a) })
      return { call: active(c, c.g_b) }
    case 'call_discard':
      if (!c) return {}
      tell(other(c, me), { call: { id: c.id, state: 'discarded', video: c.video, reason: what.reason ?? 'hangup', duration: what.duration ?? 0 } })
      calls.delete(c.id)
      return {}
    case 'call_signal':
      if (!c) return { error: 'CALL_PEER_INVALID' }
      tell(other(c, me), { signal: { call: c.id, data: what.data } })
      return {}
    default: return { error: `not stood in for: ${what.do}` }
  }
}

createServer((req, res) => {
  const url = new URL(req.url, 'http://x')
  const me = url.searchParams.get('me') ?? ''
  const json = (v) => { res.writeHead(200, { 'content-type': 'application/json' }); res.end(JSON.stringify(v)) }
  if (req.method === 'POST' && url.pathname === '/ask') {
    let body = ''
    req.on('data', (d) => { body += d })
    req.on('end', () => {
      const what = JSON.parse(body || '{}')
      if (what.do !== 'call_signal') console.log(me, what.do, what.call ?? '')
      json(ask(me, what))
    })
    return
  }
  if (url.pathname === '/updates') {
    const give = () => { const q = queues.get(me) ?? []; queues.set(me, []); json(q) }
    if ((queues.get(me) ?? []).length) return give()
    const timer = setTimeout(() => { waiting.delete(me); give() }, 25000)
    waiting.set(me, () => { clearTimeout(timer); give() })
    req.on('close', () => { if (waiting.get(me)) { clearTimeout(timer); waiting.delete(me) } })
    return
  }
  res.writeHead(404); res.end()
}).listen(port, '127.0.0.1', () => console.log(`Telegram's calls stood in for at http://127.0.0.1:${port}`))
