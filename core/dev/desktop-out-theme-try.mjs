// A window out of Demido follows the theme (DECISIONS I7), in a headless Chromium driven over its debugging protocol.
// The scratch server on 7399 (launch config "providers-trial"), a theme "harbour" added there, a Schedules window on its
// desktop. Run: node core/dev/desktop-out-theme-try.mjs <file with a one-use sign-in link>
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

  // A window out of Demido takes the theme in use, and follows it when it changes (DECISIONS I7).
  await click(await centre('.win[aria-label=Schedules] [aria-label="Out of Demido"]'))
  await sleep(2000)
  const first = popups()[0]
  results.popupOpened = Boolean(first)
  if (first) {
    const { sessionId: pop } = await send('Target.attachToTarget', { targetId: first.params.targetInfo.targetId, flatten: true })
    const look = `({ buttons: document.documentElement.dataset.buttons, dock: document.documentElement.dataset.dock, tokens: document.getElementById('demido-theme')?.textContent.length ?? -1, css: document.getElementById('demido-theme-css')?.textContent ?? null, canvas: getComputedStyle(document.documentElement).getPropertyValue('--d-color-bg-canvas'), italic: document.querySelector('.out .win__title') ? getComputedStyle(document.querySelector('.out .win__title')).fontStyle : null })`
    results.before = { main: await evaluate(main, look), out: await evaluate(pop, look) }
    await evaluate(main, `fetch('/api/v1/settings/appearance.look', { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ value: 'harbour' }) }).then(r => r.status)`)
    await sleep(2500)
    results.after = { main: await evaluate(main, look), out: await evaluate(pop, look) }
  }
} catch (e) {
  results.error = String(e)
} finally {
  console.log(JSON.stringify(results, null, 2))
  ws.close()
  chrome.kill()
}
