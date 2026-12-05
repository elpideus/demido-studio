// Voice mode in a session (IDEAS 43) in headless Chromium, with a WAV file as the microphone: opens a session,
// presses Voice mode, talks, presses "Continue by typing", and prints where each press led and what the session
// holds by then.
// Usage: node core/dev/voice-session-try.mjs <profile dir> <sign-in url> <microphone.wav> <session id> [seconds]
import { spawn } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'

const [profile, signIn, mic, session, secondsArg] = process.argv.slice(2)
const origin = new URL(signIn).origin
const chrome = spawn('chromium', ['--headless=new', '--disable-gpu', '--no-first-run', '--no-default-browser-check', `--user-data-dir=${profile}`, '--remote-debugging-port=0',
  '--use-fake-ui-for-media-stream', '--use-fake-device-for-media-stream', `--use-file-for-fake-audio-capture=${mic}%noloop`, '--autoplay-policy=no-user-gesture-required', 'about:blank'], { stdio: 'ignore' })
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
let port = null
for (let i = 0; i < 100 && !port; i++) { await sleep(100); const f = `${profile}/DevToolsActivePort`; if (existsSync(f)) port = readFileSync(f, 'utf8').split('\n')[0] }
const page = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find((t) => t.type === 'page')
const ws = new WebSocket(page.webSocketDebuggerUrl)
await new Promise((r) => ws.addEventListener('open', r))
let id = 0
const pending = new Map()
const logs = []
const send = (method, params = {}) => new Promise((res) => { const m = { id: ++id, method, params }; pending.set(m.id, res); ws.send(JSON.stringify(m)) })
ws.addEventListener('message', (ev) => {
  const m = JSON.parse(ev.data)
  if (m.id && pending.has(m.id)) { pending.get(m.id)(m.result ?? m.error); pending.delete(m.id); return }
  if (m.method === 'Runtime.exceptionThrown') logs.push(`exception: ${m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text}`)
  if (m.method === 'Log.entryAdded' && m.params.entry.level !== 'verbose') logs.push(`${m.params.entry.level}: ${m.params.entry.text.slice(0, 200)}`)
  if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') logs.push(`console: ${m.params.args.map((a) => a.value ?? a.description).join(' ')}`)
})
const js = async (expression) => (await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }))?.result?.value
await send('Runtime.enable')
await send('Log.enable')
await send('Page.enable')
await send('Browser.grantPermissions', { origin, permissions: ['audioCapture'] })
await send('Page.navigate', { url: signIn })
await sleep(2500)
const count = () => js(`fetch('/api/v1/sessions/${session}').then((r) => r.json()).then((d) => d.messages.length)`)
const before = await count()
await js(`location.hash = '#/sessions/${session}'; 1`)
await sleep(2000)
console.log('voice mode pressed:', await js(`(() => { const b = document.querySelector('[aria-label="Voice mode"]'); b?.click(); return Boolean(b) })()`))
await sleep(500)
console.log('now at:', await js('location.hash'))
const seconds = Number(secondsArg || 40)
const seen = []
for (let t = 0; t < seconds; t += 2) {
  await sleep(2000)
  const state = await js(`document.querySelector('.talk__state')?.textContent`)
  if (seen.at(-1) !== state) { seen.push(state); console.log(`${String(t + 2).padStart(3)} s  ${state}`) }
  if ((await count()) >= before + 2 && state && /listening/i.test(state)) break
}
console.log('continue pressed:', await js(`(() => { const b = [...document.querySelectorAll('button')].find((b) => b.textContent.includes('Continue by typing')); b?.click(); return Boolean(b) })()`))
await sleep(1500)
console.log('now at:', await js('location.hash'))
console.log(`messages in the session: ${before} before, ${await count()} after`)
console.log('--- page said ---')
console.log(logs.slice(0, 20).join('\n') || '(nothing)')
ws.close()
chrome.kill()
