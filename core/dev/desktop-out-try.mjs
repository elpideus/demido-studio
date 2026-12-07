// Windows out of Demido (DECISIONS I5), tried in a headless Chromium driven over its debugging protocol: a click sent
// this way is a real press, so the browser lets the window open. A scratch profile, the system's Chromium, no GPU.
//
//   1. Start a scratch server on 7399 (`core/dev/providers-trial.sh`, or the launch config "providers-trial").
//   2. Make a one-use sign-in link for it, into a file:
//        DEMIDO_HOME=<its scratch home> DEMIDO_VAULT=file core/target/debug/demido open --print | head -1 > signin.txt
//   3. node core/dev/desktop-out-try.mjs signin.txt
//
// It turns the desktop on, opens Schedules, takes it out by its button (what the window then holds), closes it (back
// on the desktop), then drags it past the edge of the main window (out where it was let go, kept as out in the core),
// and closes that one with Ctrl+Alt+W pressed in it.
import { spawn } from 'node:child_process'
import { readFileSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const [signinFile] = process.argv.slice(2)
const signin = readFileSync(signinFile, 'utf8').trim()
const profile = mkdtempSync(join(tmpdir(), 'demido-out-trial-'))
const port = 9334
const chrome = spawn('chromium', ['--headless=new', '--disable-gpu', '--no-first-run', '--no-default-browser-check', `--user-data-dir=${profile}`, `--remote-debugging-port=${port}`, '--window-size=1400,900', 'about:blank'], { stdio: 'ignore' })
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
let version
for (let i = 0; i < 50 && !version; i++) { await sleep(200); version = await fetch(`http://127.0.0.1:${port}/json/version`).then((r) => r.json()).catch(() => null) }
const ws = new WebSocket(version.webSocketDebuggerUrl)
await new Promise((r) => ws.addEventListener('open', r, { once: true }))
let next = 1
const waiting = new Map()
const events = []
ws.addEventListener('message', (m) => {
  const msg = JSON.parse(m.data)
  if (msg.id && waiting.has(msg.id)) { waiting.get(msg.id)(msg); waiting.delete(msg.id) } else if (msg.method) events.push(msg)
})
const send = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
  const id = next++
  waiting.set(id, (msg) => (msg.error ? reject(new Error(`${method}: ${msg.error.message}`)) : resolve(msg.result)))
  ws.send(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }))
})
const evaluate = async (session, expression) => (await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }, session)).result.value
const results = {}
try {
  await send('Target.setDiscoverTargets', { discover: true })
  const { targetInfos } = await send('Target.getTargets')
  const page = targetInfos.find((t) => t.type === 'page')
  const { sessionId: main } = await send('Target.attachToTarget', { targetId: page.targetId, flatten: true })
  await send('Page.enable', {}, main)
  await send('Page.navigate', { url: signin }, main)
  await sleep(2500)
  await evaluate(main, `(() => { const k = 'demido-preview-settings'; const s = JSON.parse(localStorage.getItem(k) || '{}'); s['appearance.desktop'] = true; localStorage.setItem(k, JSON.stringify(s)); location.hash = '#/schedules'; location.reload(); return true })()`)
  await sleep(4000)
  results.where = await evaluate(main, `({ url: location.href, desk: Boolean(document.querySelector('.desk')), locked: Boolean(document.querySelector('.desk__notice')) })`)
  await evaluate(main, `(() => { location.hash = '#/schedules'; return true })()`)
  await sleep(1500)
  results.desktopUp = await evaluate(main, `[...document.querySelectorAll('.win')].map(w => w.getAttribute('aria-label'))`)
  const centre = async (sel) => evaluate(main, `(() => { const r = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 } })()`)
  const click = async ({ x, y }) => {
    await send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', clickCount: 1 }, main)
    await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', clickCount: 1 }, main)
  }
  const popups = () => events.filter((e) => e.method === 'Target.targetCreated' && e.params.targetInfo.type === 'page' && e.params.targetInfo.openerId)

  // 1. Out of Demido, by its button.
  await click(await centre('.win[aria-label=Schedules] [aria-label="Out of Demido"]'))
  await sleep(2000)
  const first = popups()[0]
  results.popupOpened = Boolean(first)
  if (first) {
    const { sessionId: pop } = await send('Target.attachToTarget', { targetId: first.params.targetInfo.targetId, flatten: true })
    results.inThePopup = await evaluate(pop, `({ title: document.title, bar: document.querySelector('.out .win__title')?.textContent ?? null, heading: document.querySelector('.out h1, .out .d-type-title, .out .app-page h1')?.textContent ?? null, styles: document.head.querySelectorAll('[data-demido]').length, theme: document.documentElement.getAttribute('data-theme'), size: [innerWidth, innerHeight], text: (document.querySelector('.out')?.innerText ?? '').slice(0, 160) })`)
    results.desktopWhileOut = await evaluate(main, `[...document.querySelectorAll('.win')].map(w => w.getAttribute('aria-label'))`)
    // A menu inside it opens in its own document (the layer host).
    results.layerHere = await evaluate(pop, `document.body.children.length`)
    // 2. Closed by the person: it comes back to the desktop.
    await send('Target.closeTarget', { targetId: first.params.targetInfo.targetId })
    await sleep(1500)
    results.desktopAfterClose = await evaluate(main, `[...document.querySelectorAll('.win')].map(w => w.getAttribute('aria-label'))`)
  }

  // 3. Dragged past the edge of the main window: out of Demido where it was let go.
  const bar = await evaluate(main, `(() => { const r = document.querySelector('.win[aria-label=Schedules] .win__title').getBoundingClientRect(); return { x: r.left + 20, y: r.top + r.height / 2 } })()`)
  await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: bar.x, y: bar.y, button: 'left', clickCount: 1 }, main)
  for (const [x, y] of [[bar.x + 20, bar.y + 10], [bar.x - 200, bar.y + 40], [-40, bar.y + 60]]) {
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, button: 'left', buttons: 1 }, main)
    await sleep(60)
  }
  results.leavingShown = await evaluate(main, `document.querySelector('.win[aria-label=Schedules]')?.hasAttribute('data-leaving') ?? null`)
  await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: -40, y: bar.y + 60, button: 'left', clickCount: 1 }, main)
  await sleep(2000)
  results.dragOutOpened = popups().length >= 2
  results.desktopAfterDrag = await evaluate(main, `[...document.querySelectorAll('.win')].map(w => w.getAttribute('aria-label'))`)
  results.keptAsOut = await evaluate(main, `fetch('/api/v1/desktop/' + localStorage.getItem('demido.device')).then(r => r.json()).then(j => j.layout?.wins?.find(w => w.app === 'schedules')?.out ?? null)`)

  // 4. The desktop's keys in a window out of Demido: Ctrl+Alt+W closes it.
  const second = popups()[1]
  if (second) {
    const { sessionId: pop2 } = await send('Target.attachToTarget', { targetId: second.params.targetInfo.targetId, flatten: true })
    const key = (type) => send('Input.dispatchKeyEvent', { type, key: 'w', code: 'KeyW', windowsVirtualKeyCode: 87, modifiers: 2 | 1 }, pop2)
    await key('keyDown')
    await key('keyUp')
    await sleep(1500)
    results.closedByItsKey = await evaluate(main, `fetch('/api/v1/desktop/' + localStorage.getItem('demido.device')).then(r => r.json()).then(j => !j.layout?.wins?.some(w => w.app === 'schedules'))`)
  }
} catch (e) {
  results.error = String(e)
} finally {
  console.log(JSON.stringify(results, null, 2))
  ws.close()
  chrome.kill()
}
