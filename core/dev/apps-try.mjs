// An app of Demido's, tried in headless Chromium (DECISIONS I14 to I16): the browser pane of the desktop app refuses a
// sandboxed frame that loads an address, so an app's frame is tried here. Signs in with a one-use link, opens the app's
// window, presses in its page, and reads back what the page shows and what the core kept for it.
// Usage: [SHOT=<file.png>] node core/dev/apps-try.mjs <sign-in link> <app id> [<expression run in the app's page>]
// The link: DEMIDO_HOME=<scratch home> DEMIDO_VAULT=file core/target/debug/demido open --print (it lasts a minute).
import { spawn } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const [link, app, expression] = process.argv.slice(2)
if (!link || !app) { console.error('Usage: node apps-try.mjs <sign-in link> <app id> [expression]'); process.exit(2) }
const origin = new URL(link).origin
const profile = mkdtempSync(join(tmpdir(), 'demido-apps-try-'))
const chrome = spawn(process.env.CHROME || 'chromium', ['--headless=new', '--disable-gpu', '--no-first-run', '--no-default-browser-check', `--user-data-dir=${profile}`, '--remote-debugging-port=0', '--window-size=1280,860', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] })
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
let port = null
for (let i = 0; i < 100 && !port; i++) {
  await sleep(100)
  const f = `${profile}/DevToolsActivePort`
  if (existsSync(f)) port = readFileSync(f, 'utf8').split('\n')[0]
}
const page = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find((t) => t.type === 'page')
const ws = new WebSocket(page.webSocketDebuggerUrl)
await new Promise((r) => ws.addEventListener('open', r))
let id = 0
const pending = new Map()
const frames = []
const said = []
const send = (method, params = {}, sessionId) => new Promise((res) => { const m = { id: ++id, method, params }; if (sessionId) m.sessionId = sessionId; pending.set(m.id, res); ws.send(JSON.stringify(m)) })
ws.addEventListener('message', async (ev) => {
  const m = JSON.parse(ev.data)
  if (m.id && pending.has(m.id)) { pending.get(m.id)(m.result ?? m.error); pending.delete(m.id); return }
  if (m.method === 'Target.attachedToTarget' && m.params.targetInfo.type === 'iframe') {
    frames.push({ session: m.params.sessionId, url: m.params.targetInfo.url })
    await send('Runtime.enable', {}, m.params.sessionId)
    await send('Runtime.runIfWaitingForDebugger', {}, m.params.sessionId)
  }
  if (m.method === 'Runtime.consoleAPICalled') said.push(`${m.sessionId ? 'app' : 'window'} console.${m.params.type}: ${m.params.args.map((a) => a.value ?? a.description).join(' ')}`)
  if (m.method === 'Runtime.exceptionThrown') said.push(`${m.sessionId ? 'app' : 'window'} exception: ${m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text}`)
})
await send('Runtime.enable')
await send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true })
const evalIn = async (expr, session) => (await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true }, session))?.result?.value
try {
  await send('Page.navigate', { url: link })
  await sleep(2500)
  await send('Page.navigate', { url: `${origin}/#/apps/${app}` })
  await sleep(4000)
  // A frame is attached before it has an address: each is asked where it is.
  let frame = null
  for (const f of frames) {
    f.url = (await evalIn('location.href', f.session)) ?? f.url
    if (f.url.includes(`/apps/${app}/page`)) frame = f
  }
  if (!frame) throw new Error(`no frame of the app opened; frames: ${JSON.stringify(frames)}`)
  console.log('frame:', frame.url)
  const run = expression ?? `(async () => { for (let i = 0; i < 3; i++) { document.getElementById('more').click(); await new Promise((r) => setTimeout(r, 300)); } return { shown: document.getElementById('n').textContent, said: document.getElementById('said').textContent, bg: getComputedStyle(document.body).backgroundColor, demido: typeof window.demido } })()`
  console.log('in the app:', JSON.stringify(await evalIn(run, frame.session)))
  console.log('kept by the core:', JSON.stringify(await evalIn(`fetch('/api/v1/apps/${app}/data').then((r) => r.json()).then(async (keys) => ({ keys, n: await fetch('/api/v1/apps/${app}/data/n').then((r) => r.json()) }))`)))
  console.log('the app reaching out by itself:', JSON.stringify(await evalIn(`fetch('${origin}/api/v1/apps').then((r) => 'reached: ' + r.status, (e) => 'refused: ' + e.message)`, frame.session)))
  console.log('the app asking for what it was not granted:', JSON.stringify(await evalIn(`demido.use('models').then((m) => m === null ? 'null, as it should' : 'given')`, frame.session)))
  // SHOT=<file.png>: a picture of the window as it is now.
  if (process.env.SHOT) {
    const shot = await send('Page.captureScreenshot', { format: 'png' })
    writeFileSync(process.env.SHOT, Buffer.from(shot.data, 'base64'))
    console.log('picture:', process.env.SHOT)
  }
  for (const line of said) console.log(line)
} finally {
  chrome.kill()
  await sleep(300)
  rmSync(profile, { recursive: true, force: true })
}
