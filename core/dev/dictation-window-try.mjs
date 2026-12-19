// Dictation tidied in the message box (DECISIONS V16), in headless Chromium with a WAV file as the microphone:
// signs in with a one-use link, opens a session, presses the microphone, waits for the box to fill, then presses
// "As said" and prints the box before and after, and what the page complained of.
// Usage: node core/dev/dictation-window-try.mjs <profile dir> <sign-in url> <session id> <microphone.wav> [seconds]
import { spawn } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'

const [profile, signIn, session, mic, secondsArg] = process.argv.slice(2)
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
await js(`location.hash = '#/sessions/${session}'; 1`)
await sleep(2500)
const box = `document.querySelector('.d-composer textarea')?.value`
console.log('microphone pressed:', await js(`(() => { const b = document.querySelector('button[aria-label="Dictate"]'); b?.click(); return !!b })()`))
const seconds = Number(secondsArg || 30)
let written = ''
for (let t = 0; t < seconds && !written; t += 1) {
  await sleep(1000)
  written = (await js(box)) ?? ''
  // Smart Turn may wait for more (V2): the window offers Done.
  if (!written && t > 8) await js(`[...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Done')?.click(); 1`)
}
console.log('written:', JSON.stringify(written))
const asSaid = await js(`(() => { const b = [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'As said'); b?.click(); return !!b })()`)
await sleep(500)
console.log('"As said" offered and pressed:', asSaid)
console.log('after:  ', JSON.stringify(await js(box)))
await js(`document.querySelector('button[aria-label="Stop dictating"]')?.click(); 1`)
console.log('--- page said ---')
console.log(logs.slice(0, 20).join('\n') || '(nothing)')
ws.close()
chrome.kill()
process.exit(0)
