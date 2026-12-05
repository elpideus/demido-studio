// Reading an answer aloud and dictation (DECISIONS V11), against the core's two sockets, as the window uses
// them. Reads one answer aloud and says when its first sound came and how much came; then feeds each WAV to
// dictation as a microphone would, in real time, and prints what was written into the box.
// Usage: node core/dev/voice-read-dictate-try.mjs <host:port> <key> <message-id> <speech.wav>...  (16 kHz mono 16-bit WAVs)
// TRY_STOP_AFTER=<seconds> stops the reading after that much sound, as a press on the speaker would.
import { readFileSync } from 'node:fs'

const [host, key, message, ...wavs] = process.argv.slice(2)
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const open = (path) => {
  const ws = new WebSocket(`ws://${host}/api/v1/voice/${path}`, { headers: { Authorization: `Bearer ${key}` } })
  ws.binaryType = 'arraybuffer'
  return ws
}

// ───────── reading aloud ─────────
{
  const started = Date.now()
  const at = () => `${((Date.now() - started) / 1000).toFixed(2).padStart(6)} s`
  const ws = open(`read?message=${encodeURIComponent(message)}`)
  let samples = 0, first = null, sentences = new Set(), end = null, stopped = false
  const stopAfter = Number(process.env.TRY_STOP_AFTER || 0)
  ws.onmessage = (m) => {
    if (typeof m.data !== 'string') {
      if (first === null) { first = Date.now() - started; console.log(at(), 'read: first sound') }
      sentences.add(new DataView(m.data).getUint32(0, true))
      samples += (m.data.byteLength - 4) / 2
      if (stopAfter && !stopped && samples / 24000 >= stopAfter) { stopped = true; console.log(at(), 'read: stop pressed'); ws.send(JSON.stringify({ type: 'stop' })) }
      return
    }
    const e = JSON.parse(m.data)
    console.log(at(), 'read:', JSON.stringify(e).slice(0, 200))
    if (e.type === 'done' || e.type === 'error' || e.type === 'stopped') end = e.type
  }
  ws.onclose = () => { end ??= 'closed' }
  for (let i = 0; i < 1200 && !end; i++) await sleep(100)
  console.log(`read: ended "${end ?? 'timed out'}", first sound after ${first ?? '-'} ms, ${(samples / 24000).toFixed(1)} s of voice, ${sentences.size} sentences sounded`)
  ws.close()
}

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
