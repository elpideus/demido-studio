// Reading an answer aloud and dictation (DECISIONS V11), against the core's two sockets, as the window uses
// them. Reads one answer aloud and says when its first sound came and how much came; then feeds each WAV to
// dictation as a microphone would, in real time, and prints what was written into the box.
// Usage: node core/dev/voice-read-dictate-try.mjs <host:port> <key> <message-id> <speech.wav>...  (16 kHz mono 16-bit WAVs)
import { readFileSync } from 'node:fs'

const [host, key, message, ...wavs] = process.argv.slice(2)
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const open = (path) => {
  const ws = new WebSocket(`ws://${host}/api/v1/voice/${path}`, { headers: { Authorization: `Bearer ${key}` } })
  ws.binaryType = 'arraybuffer'
  return ws
}

// ───────── reading aloud ─────────
// One read: when its first sound came after the socket was opened (as a press does), how much came, which sentences.
async function read(label, { stopAfter = 0, voice = '', thenAnother = false } = {}) {
  const started = Date.now()
  const at = () => `${((Date.now() - started) / 1000).toFixed(2).padStart(6)} s`
  const ws = open(`read?message=${encodeURIComponent(message)}${voice ? `&voice=${voice}` : ''}`)
  let samples = 0, first = null, end = null, stopped = false, finish
  const ended = new Promise((r) => { finish = r })
  const sentences = new Set()
  const over = (why) => { if (!end) { end = why; finish() } }
  ws.onmessage = (m) => {
    if (typeof m.data !== 'string') {
      if (first === null) first = Date.now() - started
      samples += (m.data.byteLength - 4) / 2
      if (stopAfter && !stopped && samples / 24000 >= stopAfter) {
        stopped = true
        console.log(at(), `${label}: ${thenAnother ? 'another speaker pressed' : 'stop pressed'}`)
        ws.send(JSON.stringify({ type: 'stop' }))
        over('stopped')
      }
      return
    }
    const e = JSON.parse(m.data)
    if (e.type === 'say') sentences.add(e.sentence)
    if (e.type === 'error') console.log(at(), `${label}: ${JSON.stringify(e).slice(0, 200)}`)
    if (e.type === 'done' || e.type === 'error') over(e.type)
  }
  ws.onclose = () => over('closed')
  await Promise.race([ended, sleep(120_000)])
  console.log(`${label}: ended "${end ?? 'timed out'}", first sound after ${first ?? '-'} ms, ${(samples / 24000).toFixed(1)} s of voice, sentences ${[...sentences].join(', ')}`)
  ws.close()
  // Another speaker pressed: the window opens the next read at once, as this one closes.
  if (!thenAnother) await sleep(300)
}

// Reading aloud keeps a speaking engine ready (DECISIONS V15): the first read starts one, the next find it ready,
// after a stop too; and the window gets one ready when the pointer comes over a speaker.
await read('read, nothing ready')
await read('read again')
await read('read, stopped after 1 s of voice', { stopAfter: 1 })
await read('read after the stop', { stopAfter: 1, thenAnother: true })
await read('read at once, another speaker pressed')
await fetch(`http://${host}/api/v1/voice/read/ready?voice=1410`, { method: 'POST', headers: { Authorization: `Bearer ${key}` } }).then((r) => r.json()).then((r) => console.log('got ready for voice 1410:', JSON.stringify(r)))
await sleep(1500)
await read('read in voice 1410, got ready 1.5 s before', { voice: '1410' })

// ───────── dictation ─────────
for (const wav of wavs) {
  const started = Date.now()
  const at = () => `${((Date.now() - started) / 1000).toFixed(2).padStart(6)} s`
  const pcm = readFileSync(wav).subarray(44)
  const ws = open('dictate')
  const seen = []
  ws.onmessage = (m) => { if (typeof m.data === 'string') { const e = JSON.parse(m.data); seen.push({ ...e, at: Date.now() - started }); console.log(at(), 'dictate:', JSON.stringify(e).slice(0, 200)) } }
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j })
  const until = async (test, seconds) => { for (let i = 0; i < seconds * 10; i++) { if (seen.some(test)) return true; await sleep(100) } return false }
  await until((e) => e.type === 'ready', 30)
  const quiet = (s) => Buffer.alloc(Math.round(16000 * s) * 2)
  const feed = async (bytes) => { for (let i = 0; i < bytes.length; i += 640) { ws.send(bytes.subarray(i, i + 640)); await sleep(20) } }
  const spokenEnd = Date.now() - started + 500 + pcm.length / 32
  await feed(Buffer.concat([quiet(0.5), pcm, quiet(1.5)]))
  // Smart Turn may judge a sentence unfinished and wait (V2): then the person presses Done, as the window offers.
  if (!(await until((e) => e.type === 'heard', 2)) && seen.some((e) => e.type === 'waiting')) {
    console.log(at(), 'dictate: Done pressed')
    ws.send(JSON.stringify({ type: 'answer_now' }))
  }
  await until((e) => e.type === 'heard' || e.type === 'heard_nothing' || e.type === 'error', 15)
  const heard = seen.filter((e) => e.type === 'heard')
  console.log(`dictate ${wav.split('/').pop()}: ${heard.length ? `"${heard.map((e) => e.text).join(' ')}", ${heard[0].at - spokenEnd} ms after the speech ended` : 'nothing written'}`)
  ws.close()
  await sleep(300)
}
process.exit(0)
