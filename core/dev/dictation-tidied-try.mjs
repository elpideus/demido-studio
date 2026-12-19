// Dictation tidied (DECISIONS V16, V17), against the core's dictation socket as the window uses it: feeds each WAV as
// a microphone would, in real time, and prints what was written into the box, what was heard word for word, what was
// taken out and by what. The setting `voice.tidy` decides how (set it first: PUT /api/v1/settings/voice.tidy).
// Usage: node core/dev/dictation-tidied-try.mjs <host:port> <key> <session-id or -> <speech.wav>...  (16 kHz mono 16-bit WAVs)
import { readFileSync } from 'node:fs'

const [host, key, session, ...wavs] = process.argv.slice(2)
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

for (const wav of wavs) {
  const started = Date.now()
  const pcm = readFileSync(wav).subarray(44)
  const ws = new WebSocket(`ws://${host}/api/v1/voice/dictate${session && session !== '-' ? `?session=${encodeURIComponent(session)}` : ''}`, { headers: { Authorization: `Bearer ${key}` } })
  ws.binaryType = 'arraybuffer'
  const seen = []
  ws.onmessage = (m) => { if (typeof m.data === 'string') seen.push({ ...JSON.parse(m.data), at: Date.now() - started }) }
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j })
  const until = async (test, seconds) => { for (let i = 0; i < seconds * 10; i++) { if (seen.some(test)) return true; await sleep(100) } return false }
  await until((e) => e.type === 'ready', 30)
  const quiet = (s) => Buffer.alloc(Math.round(16000 * s) * 2)
  const spokenEnd = Date.now() - started + 500 + pcm.length / 32
  const bytes = Buffer.concat([quiet(0.5), pcm, quiet(1.5)])
  for (let i = 0; i < bytes.length; i += 640) { ws.send(bytes.subarray(i, i + 640)); await sleep(20) }
  // Smart Turn may judge a sentence unfinished and wait (V2): then the person presses Done, as the window offers.
  if (!(await until((e) => e.type === 'heard', 2)) && seen.some((e) => e.type === 'waiting')) ws.send(JSON.stringify({ type: 'answer_now' }))
  await until((e) => e.type === 'heard' || e.type === 'heard_nothing' || e.type === 'error', 20)
  const name = wav.split('/').pop()
  for (const e of seen.filter((e) => e.type === 'heard' || e.type === 'error')) {
    if (e.type === 'error') { console.log(`${name}: error ${JSON.stringify(e)}`); continue }
    console.log(`${name}, ${e.at - spokenEnd} ms after the speech ended, by ${e.by}:\n  said:    ${e.said}\n  written: ${e.text}\n  cut:     ${(e.cut ?? []).join(', ')}`)
  }
  if (!seen.some((e) => e.type === 'heard')) console.log(`${name}: nothing written`)
  ws.close()
  await sleep(300)
}
process.exit(0)
