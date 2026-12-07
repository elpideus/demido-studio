// Does chrome-headless-shell keep a site's cookie and local storage in its profile folder across a restart?
import { spawn } from 'node:child_process'
import http from 'node:http'
import { mkdtempSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
const shell = process.argv[2]
const profile = mkdtempSync(join(tmpdir(), 'keep-trial-profile-'))
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const site = http.createServer((req, res) => {
  res.setHeader('Set-Cookie', 'signed=yes; Max-Age=86400; Path=/; SameSite=Lax')
  res.setHeader('content-type', 'text/html')
  res.end('<script>localStorage.setItem("token", "kept")</script><p>hi</p>')
}).listen(0, '127.0.0.1')
await new Promise((r) => site.on('listening', r))
const url = `http://127.0.0.1:${site.address().port}/`
async function round(set) {
  const port = 9300 + Math.floor(Math.random() * 400)
  const chrome = spawn(shell, ['--headless', `--user-data-dir=${profile}`, `--remote-debugging-port=${port}`, '--no-first-run', 'about:blank'], { stdio: 'ignore' })
  let version
  for (let i = 0; i < 50 && !version; i++) { await sleep(200); version = await fetch(`http://127.0.0.1:${port}/json/version`).then((r) => r.json()).catch(() => null) }
  const ws = new WebSocket(version.webSocketDebuggerUrl)
  await new Promise((r) => ws.addEventListener('open', r, { once: true }))
  let next = 1; const waiting = new Map()
  ws.addEventListener('message', (m) => { const msg = JSON.parse(m.data); if (msg.id && waiting.has(msg.id)) { waiting.get(msg.id)(msg); waiting.delete(msg.id) } })
  const send = (method, params = {}, sessionId) => new Promise((resolve) => { const id = next++; waiting.set(id, (m) => resolve(m.result ?? m.error)); ws.send(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) })) })
  const { targetId } = await send('Target.createTarget', { url: set ? url : 'about:blank' })
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true })
  await sleep(1500)
  const cookies = await send('Storage.getCookies', {})
  let stored = null
  if (!set) {
    await send('Page.navigate', { url: `${url}read` }, sessionId)
    await sleep(800)
  }
  stored = (await send('Runtime.evaluate', { expression: 'localStorage.getItem("token")', returnByValue: true }, sessionId))?.result?.value
  // A context of its own, as Demido makes one for each session today.
  const ctx = await send('Target.createBrowserContext', {})
  const other = await send('Storage.getCookies', { browserContextId: ctx.browserContextId })
  await send('Browser.close')
  await sleep(800)
  chrome.kill()
  return { cookies: (cookies.cookies ?? []).map((c) => `${c.name}=${c.value}`), stored, contextCookies: (other.cookies ?? []).length }
}
const first = await round(true)
const second = await round(false)
console.log(JSON.stringify({ first, second }, null, 1))
site.close()
