#!/usr/bin/env node
// Pictures of every screen of a demo that up.sh is running, in the desktop view, with what went wrong on each.
//
//   node core/dev/demo/look.mjs <demo folder> <pictures folder> [--screens a,b] [--size 1440x900] [--theme light]
//
// --screens takes the beginnings of names (--screens messages,settings-voice); --list prints them; --port is the
// browser's debugging port (9460). The browser can reach this computer only.
import { execFileSync, spawn } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

const args = process.argv.slice(2)
const option = (name, or) => { const i = args.indexOf(`--${name}`); if (i < 0) return or; const [, v] = args.splice(i, 2); return v }
const list = args.includes('--list') && args.splice(args.indexOf('--list'), 1)
const only = option('screens', '')?.split(',').filter(Boolean)
const sizes = option('size', '1440x900,1280x720').split(',').map((s) => s.split('x').map(Number))
const themes = option('theme', 'light,dark').split(',')
const port = Number(option('port', 9460))
if (args.length !== 2) { console.error('use: look.mjs <demo folder> <pictures folder> [--screens a,b] [--size 1440x900] [--theme light|dark]'); process.exit(2) }
const demo = JSON.parse(readFileSync(join(resolve(args[0]), 'demo.json'), 'utf8'))
const out = resolve(args[1])
mkdirSync(out, { recursive: true })
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

// ---------------------------------------------------------------- the server, from here

const link = () => execFileSync(demo.program, ['open', '--print'], { env: { ...process.env, DEMIDO_HOME: demo.home }, encoding: 'utf8' }).split('\n')[0].trim()
const cookie = (await fetch(link(), { redirect: 'manual' })).headers.getSetCookie().map((c) => c.split(';')[0]).join('; ')
async function api(method, path, body) {
  const r = await fetch(`${demo.url}/api/v1${path}`, { method, headers: { cookie, origin: demo.url, ...(body ? { 'content-type': 'application/json' } : {}) }, body: body && JSON.stringify(body) })
  if (!r.ok) throw new Error(`${method} ${path}: ${r.status} ${(await r.text()).slice(0, 200)}`)
  return r.json().catch(() => null)
}
const listed = (got, key) => (Array.isArray(got) ? got : got?.[key] ?? [])

// ---------------------------------------------------------------- the screens

const sessions = listed(await api('GET', '/sessions'), 'sessions')
const places = listed(await api('GET', '/places').catch(() => []), 'places')
const apps = listed(await api('GET', '/apps').catch(() => []), 'apps')
const accounts = listed(await api('GET', '/linked').catch(() => []), 'accounts')
// The demo's own, not the ones Demido makes for itself.
const vault = places.find((p) => p.kind === 'vault' && p.own)
const folder = places.find((p) => p.path === join(resolve(args[0]), 'files'))
// The whole name and no more: a folder called "A" is in the words of half the buttons.
const exact = (name) => new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}$`)

/** A screen: its name, its address in the window, and what to do there before the picture. */
const screens = [['home', '/']]
const add = (name, path, then) => screens.push([name, path, then])

for (const s of ['sessions', 'apps', 'browser', 'changes', 'characters', 'email', 'files', 'markets', 'models', 'providers', 'schedules', 'settings', 'setup', 'signing-in', 'tools', 'updates', 'vault', 'voice']) add(s, `/${s}`)
if (folder) add('files-folder', '/files', (page) => page.press(exact(folder.name), true))
add('voice-talk', '/voice/talk')

const session = (name, title, then) => { const s = sessions.find((x) => x.title === title); if (s) add(`session-${name}`, `/sessions/${s.id}`, then) }
const top = async (page) => page.run(`document.querySelectorAll('.win *').forEach((e) => { if (e.scrollHeight > e.clientHeight + 40 && /(auto|scroll)/.test(getComputedStyle(e).overflowY)) e.scrollTop = 0 })`)
session('plan', 'Spring plan for plot 12', top)
session('code', 'Counting log levels, three ways', top)
session('maths', 'How long is a year, from first principles', top)
session('diagram', 'What happens when I press the kettle button', top)
session('pictures', 'What is in these pictures?')
session('file-made', 'A packing list to print')
session('tools', 'Tidy the recipe folder', async (page) => { await page.press(/^Changes\s*\+/, true); await sleep(300) })
session('tasks', 'Planning the harvest supper')
session('error', 'Why does the export fail?')
session('stopped', 'A very long story about a lighthouse')
session('asking', 'Garden notes into one plan')
session('writing', 'Heron migration, the long version')
session('300-messages', 'Italian, a little every day')
const odd = sessions.find((x) => x.title.startsWith('Donaudampf'))
if (odd) add('session-awkward', `/sessions/${odd.id}`, top)

for (const service of ['whatsapp', 'telegram', 'discord']) {
  if (!accounts.some((a) => a.service === service)) continue
  add(`messages-${service}`, `/messages/${service}`)
  const open = async (page) => {
    if (service === 'discord') await page.press(/^(MA|Makers)/, true)
    await page.press(service === 'discord' ? '#general' : 'Allotment volunteers', true)
    // The member list is asked of the service itself, which does not know the channels the demo wrote.
    if (service === 'discord') await page.press(/^Member list$/, true)
    await sleep(900)
  }
  add(`messages-${service}-chat`, `/messages/${service}`, open)
  // Further up: calls, an edit, a deletion; and above those a voice message, a document, a link and a poll.
  if (service !== 'discord') add(`messages-${service}-more`, `/messages/${service}`, async (page) => { await open(page); await page.run(`document.querySelector('.win .wa__voice')?.scrollIntoView({ block: 'start' })`); await sleep(600) })
  if (service !== 'discord') add(`messages-${service}-kinds`, `/messages/${service}`, async (page) => { await open(page); await page.run(`document.querySelectorAll('.win *').forEach((e) => { if (e.scrollHeight > e.clientHeight + 40 && e.querySelector('.wa__row')) e.scrollTop = e.scrollHeight - e.clientHeight * 2.1 })`); await sleep(600) })
}
if (accounts.some((a) => a.service === 'whatsapp')) add('messages-whatsapp-1000', '/messages/whatsapp', async (page) => { await page.press('Heron survey team', true); await sleep(900) })
// A fresh home has no mail to open and no note.
const lived = demo.set !== 'empty'
if (lived) add('email-mail', '/email', async (page) => { await page.press(/Re: |Saturday|The Slow Gardener|fence/, true); await sleep(900) })
if (lived && vault) {
  add('vault-note', `/vault/${vault.id}/Allotment.md`)
  add('vault-graph', `/vault/${vault.id}`, async (page) => { await page.press(/^The graph/, true); await sleep(1500) })
}
if (folder) {
  // Opened as a person opens them, down the list: an address alone does not tell the window a file's size or kind.
  for (const [name, ...way] of [['code', 'scripts', 'check.py'], ['pdf', "Treasurer's report.pdf"], ['sheet', 'Seed stock.xlsx'], ['doc', 'Welcome letter.docx'], ['picture', 'pictures', 'pond.png']]) {
    add(`files-${name}`, '/files', async (page) => {
      await page.press(exact(folder.name), true)
      for (const step of way) await page.enter(step)
      await sleep(900)
    })
  }
}
if (apps[0]) add('app-running', `/apps/${apps[0].id}`, () => sleep(600))
for (const tab of ['Discover', 'All', 'On this computer']) add(`models-${tab.toLowerCase().replaceAll(' ', '-')}`, '/models', async (page) => { await page.press(tab, true); await sleep(1200) })
// Settings is one long page: a picture for each of its sections, scrolled to.
add('settings-sections', '/settings', 'sections')

const wanted = screens.filter(([name]) => !only?.length || only.some((o) => name.startsWith(o)))
if (list) { console.log(screens.map(([name]) => name).join('\n')); process.exit(0) }
if (!wanted.length) { console.error('look.mjs: no screen has such a name; --list shows them'); process.exit(2) }

// ---------------------------------------------------------------- a headless browser over its debugging port

const profile = mkdtempSync(join(tmpdir(), 'demido-look-'))
// A page kept for the back button keeps its event stream, and six of those are all the connections a browser gives
// one server over plain HTTP: every screen after them would wait for ever.
const chrome = spawn(process.env.CHROMIUM ?? 'chromium', ['--headless=new', '--disable-gpu', '--disable-back-forward-cache', '--disable-features=BackForwardCache', '--no-first-run', '--no-default-browser-check', '--mute-audio', '--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream',
  '--disable-background-networking', '--disable-component-update', '--disable-sync', '--no-pings', '--no-proxy-server', '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost',
  `--user-data-dir=${profile}`, `--remote-debugging-port=${port}`, 'about:blank'], { stdio: 'ignore' })
chrome.on('error', (e) => { console.error(`look.mjs: chromium did not start: ${e.message}`); process.exit(1) })
const end = () => { chrome.kill(); setTimeout(() => rmSync(profile, { recursive: true, force: true, maxRetries: 5 }), 400) }
for (const signal of ['SIGINT', 'SIGTERM']) process.on(signal, () => { end(); setTimeout(() => process.exit(130), 600) })

let version
for (let i = 0; i < 80 && !version; i++) { await sleep(150); version = await fetch(`http://127.0.0.1:${port}/json/version`).then((r) => r.json()).catch(() => null) }
if (!version) { end(); throw new Error(`no browser on port ${port}`) }
const ws = new WebSocket(version.webSocketDebuggerUrl)
await new Promise((ok, no) => { ws.addEventListener('open', ok, { once: true }); ws.addEventListener('error', no, { once: true }) })
let next = 1, session_
const waiting = new Map(), going = new Set()
let wrong = []
ws.addEventListener('message', (m) => {
  const msg = JSON.parse(m.data)
  if (msg.id) { waiting.get(msg.id)?.(msg); waiting.delete(msg.id); return }
  const p = msg.params
  if (msg.method === 'Network.requestWillBeSent' && !/\/events\b|\/stream\b/.test(p.request.url)) going.add(p.requestId)
  else if (msg.method === 'Network.loadingFinished' || msg.method === 'Network.loadingFailed') going.delete(p.requestId)
  else if (msg.method === 'Page.javascriptDialogOpening') void send('Page.handleJavaScriptDialog', { accept: false })
  else if (msg.method === 'Runtime.exceptionThrown') wrong.push(`exception: ${p.exceptionDetails.exception?.description ?? p.exceptionDetails.text}`)
  else if (msg.method === 'Runtime.consoleAPICalled' && ['error', 'warning', 'assert'].includes(p.type)) wrong.push(`console.${p.type}: ${p.args.map((a) => a.value ?? a.description).join(' ')}`)
  else if (msg.method === 'Log.entryAdded' && p.entry.level === 'error') wrong.push(`log: ${p.entry.text} ${p.entry.url ?? ''}`)
})
const send = (method, params = {}) => new Promise((ok, no) => { const id = next++; waiting.set(id, (m) => (m.error ? no(new Error(`${method}: ${m.error.message}`)) : ok(m.result))); ws.send(JSON.stringify({ id, method, params, ...(session_ ? { sessionId: session_ } : {}) })) })
const { targetInfos } = await send('Target.getTargets')
session_ = (await send('Target.attachToTarget', { targetId: targetInfos.find((t) => t.type === 'page').targetId, flatten: true })).sessionId
for (const domain of ['Page', 'Runtime', 'Log', 'Network']) await send(`${domain}.enable`)

const run = async (expression) => { const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true, userGesture: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text); return r.result.value }
/** Until the page asks for nothing more, and what it got is drawn. */
async function settled(most = 4000) {
  const stop = Date.now() + most
  let quiet = 0
  while (Date.now() < stop && quiet < 5) { await sleep(100); quiet = going.size ? 0 : quiet + 1 }
  await run('new Promise((r) => document.fonts.ready.then(() => requestAnimationFrame(() => requestAnimationFrame(() => r(true)))))')
}
/** Presses the smallest visible thing in the window that can be pressed and holds the words. */
async function press(words, missingIsSaid) {
  const test = words instanceof RegExp ? `${words}.test(t)` : `t.includes(${JSON.stringify(words)})`
  const tried = () => run(`(() => {
    const all = [...document.querySelectorAll('.win button, .win a, .win [role=tab], .win [role=button], .win [role=option], .win li, .win summary, .win label, .win .d-row')].filter((e) => { const t = (e.getAttribute('aria-label') || e.textContent || '').trim(); return e.getClientRects().length && ${test} })
    const e = all.find((x) => !all.some((y) => y !== x && x.contains(y)))
    if (!e) return false
    e.scrollIntoView({ block: 'nearest' }); e.click(); return true
  })()`)
  // What a list holds may still be on its way.
  let pressed = await tried()
  for (let i = 0; i < 20 && !pressed && missingIsSaid; i++) { await sleep(200); pressed = await tried() }
  if (pressed) await settled()
  else if (missingIsSaid) wrong.push(`look.mjs: nothing to press for ${words}`)
  return pressed
}
/** Double-clicks the row of a file or folder, which opens it. */
async function enter(name) {
  const tried = () => run(`(() => {
    const n = ${JSON.stringify(name)}
    const e = [...document.querySelectorAll('.win [role=row], .win [role=treeitem], .win [role=option]')].find((x) => x.getClientRects().length && (x.dataset.name === n || x.textContent.trim().startsWith(n)))
    if (!e) return false
    e.scrollIntoView({ block: 'nearest' }); e.click(); e.dispatchEvent(new MouseEvent('dblclick', { bubbles: true })); return true
  })()`)
  let found = await tried()
  for (let i = 0; i < 20 && !found; i++) { await sleep(200); found = await tried() }
  if (found) await settled()
  else wrong.push(`look.mjs: no file or folder named ${name}`)
}
async function until(test, most = 10000) {
  const stop = Date.now() + most
  while (!await run(`Boolean(${test})`).catch(() => false)) {
    if (Date.now() > stop) throw new Error(`not seen in ${most / 1000} s: ${test}`)
    await sleep(50)
  }
}
const page = { run, press, enter }

/** What is wider than the window it is in, or sticks out of it, and is not held in by something that scrolls. */
const WIDE = `(() => {
  const found = []
  const name = (e) => e.tagName.toLowerCase() + (typeof e.className === 'string' && e.className ? '.' + e.className.trim().split(/\\s+/).join('.') : '')
  for (const win of document.querySelectorAll('.win:not([data-minimized])')) {
    const box = win.getBoundingClientRect()
    const held = (e) => { for (let p = e.parentElement; p && p !== win; p = p.parentElement) if (getComputedStyle(p).overflowX !== 'visible') { const r = p.getBoundingClientRect(); if (r.left >= box.left - 1 && r.right <= box.right + 1) return true } return false }
    for (const e of win.querySelectorAll('*')) {
      if (e.ownerSVGElement) continue
      const r = e.getBoundingClientRect(), s = getComputedStyle(e)
      if (!r.width || !r.height || s.visibility === 'hidden') continue
      const out = r.width > box.width + 1 || r.right > box.right + 1.5 || r.left < box.left - 1.5
      const sideways = e.scrollWidth > e.clientWidth + 2 && /(auto|scroll)/.test(s.overflowX) && !e.matches('pre, pre *, table, .md-table, .d-tabs, [class*=scroll]') && !e.querySelector(':scope > table')
      if ((out && !held(e)) || sideways) {
        if (found.some((f) => f.e.contains(e))) continue
        found.push({ e, say: (sideways ? 'scrolls sideways: ' : 'sticks out: ') + name(e) + ' ' + Math.round(sideways ? e.scrollWidth : r.width) + ' px in ' + Math.round(sideways ? e.clientWidth : box.width) + ' “' + (e.textContent || '').trim().slice(0, 50) + '”' })
      }
    }
  }
  return found.slice(0, 8).map((f) => f.say)
})()`

const report = []
async function picture(name, size, theme) {
  writeFileSync(join(out, `${name}__${size.join('x')}-${theme}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'))
  // Many pictures that are not there are one thing to say, not forty.
  const counted = new Map()
  for (const w of wrong) {
    const said = w.replace(/\s+/g, ' ').slice(0, 300)
    const like = said.replace(/(pictures\/|members|chats\/)[^ ]+/g, '$1…').replace(/[0-9a-f]{8}-[0-9a-f-]{27}|\b[0-9a-f]{8}\b/g, '…')
    const got = counted.get(like) ?? { said, n: 0 }
    counted.set(like, { said: got.said, n: got.n + 1 })
  }
  const faults = [...[...counted.values()].map(({ said, n }) => (n > 1 ? `${said} (and ${n - 1} like it)` : said)), ...await run(WIDE)]
  wrong = []
  console.log(`${name} ${size.join('x')} ${theme}${faults.length ? `\n  ${faults.join('\n  ')}` : ''}`)
  if (faults.length) report.push({ screen: name, size: size.join('x'), theme, faults })
}

const before = await api('GET', '/settings/appearance.theme').then((s) => s?.value).catch(() => null)
try {
  await send('Page.addScriptToEvaluateOnNewDocument', { source: `if (location.origin === ${JSON.stringify(demo.url)}) localStorage.setItem('demido.device', 'look')` })
  await send('Page.navigate', { url: link() })
  await sleep(1500)
  for (const theme of themes) {
    await api('PUT', '/settings/appearance.theme', { value: theme })
    for (const size of sizes) {
      await send('Emulation.setDeviceMetricsOverride', { width: size[0], height: size[1], deviceScaleFactor: 1, mobile: false })
      await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: theme }] })
      for (const [name, path, then] of wanted) {
        try {
          // Gone for certain: an address that differs only after the # would else be followed inside the old page.
          await send('Page.navigate', { url: 'about:blank' })
          await until(`location.href === 'about:blank'`)
          const app = path.split(/[/?]/)[1]
          const id = { 'signing-in': 'signin' }[app] ?? app
          // The home screen is a desktop with every window put away: with none at all, Demido opens Sessions.
          const win = { id: 'look', app: path === '/' ? 'sessions' : id, path: path === '/' ? '/sessions' : path, x: 0, y: 0, w: 900, h: 600, minimized: path === '/', snap: path === '/' ? null : 'max', restore: null, pinned: false, z: 1, out: null }
          await api('PUT', '/desktop/look', { layout: { version: 1, wins: [win] } })
          going.clear()
          wrong = []
          await send('Page.navigate', { url: `${demo.url}/#${path}` })
          await until(path === '/' ? `document.querySelector('.desk')` : `document.querySelector('.win:not([data-minimized]) .win__body > *')`)
          await sleep(500)
          await settled()
          // What still says it is being read is given a while; a screen that stays so is pictured as it is.
          await until(`!document.querySelector('.win .d-skeleton, .win .app-empty [data-busy]')`).catch(() => wrong.push('look.mjs: still reading after 10 s'))
          if (then === 'sections') {
            // Either a list of sections at the side, each on a page of its own, or one long page.
            const listed = await run(`[...document.querySelectorAll('.win .scr__side .d-place')].map((e) => e.dataset.item)`)
            const long = listed.length ? [] : await run(`[...document.querySelectorAll('.win [id^=set-]')].map((e) => e.id)`)
            for (const section of [...listed, ...long]) {
              if (long.length) await run(`document.getElementById(${JSON.stringify(section)}).scrollIntoView({ block: 'start' })`)
              else await run(`[...document.querySelectorAll('.win .scr__side .d-place')].find((e) => e.dataset.item === ${JSON.stringify(section)}).click()`)
              await (long.length ? sleep(200) : settled())
              await picture(`settings-${section.replace(/^set-/, '').toLowerCase().replace(/[^a-z0-9]+/g, '-')}`, size, theme)
            }
            if (!listed.length && !long.length) throw new Error('no section of Settings was found')
          } else {
            if (then) await then(page)
            await picture(name, size, theme)
          }
        } catch (e) {
          console.log(`${name} ${size.join('x')} ${theme}\n  look.mjs: ${e.message}`)
          report.push({ screen: name, size: size.join('x'), theme, faults: [`look.mjs: ${e.message}`] })
        }
      }
    }
  }
  writeFileSync(join(out, 'faults.json'), JSON.stringify(report, null, 1))
  console.log(`\nPictures in ${out}; ${report.length} had something to say (faults.json).`)
} finally {
  if (before) await api('PUT', '/settings/appearance.theme', { value: before }).catch(() => {})
  ws.close()
  end()
}
