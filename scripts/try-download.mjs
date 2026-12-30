#!/usr/bin/env node
/* Installs every file a person can download, opens it, uses it, and takes it off again (DECISIONS R21):

     node scripts/try-download.mjs --in release --version 0.1.0 --platform linux-x64 --only AppImage,archive \
       --pictures pictures --throw-away-machine

   ONLY FOR A MACHINE THAT IS THROWN AWAY AFTERWARDS: a runner of GitHub's, or a container (scripts/try-in-container.sh).
   It installs and removes packages, starts Demido at its usual port, and ends every program called demido-desktop,
   demido and demido-whatsapp. `--throw-away-machine` says that it is one; without it nothing is done.

   For each file it does what a person would. Each of these is a part with a name, and a fault says in which it was:

   - install: a .deb with apt, a .rpm with dnf, the Windows setup by itself (`/S`), the app out of the .dmg into
     Applications, an archive unpacked; an AppImage is only made runnable. On Linux, every library its programs need came
     with the package; with `--bare`, only what the package needs is installed with it, and not what its libraries
     recommend, so that something it forgot to ask for is missing. On macOS, the seal and the permissions the app and the
     core are signed with (DECISIONS F53).
   - open: the desktop app on a screen (Xvfb on Linux), or the server from its folder (`demido serve`). A core answers,
     well, with the right version, and is the installed one.
   - files: `index.html` and `notices.txt` come from it, the same as those that were installed.
   - helper: WhatsApp's helper lies beside the core's program, where the core looks for it, and starts.
   - tool: one WASM tool runs in it (scripts/try-tool.mjs).
   - browser: with `--browser`, Demido downloads its browser (about 130 MB) and opens a tab in it (scripts/try-browser.mjs); with
     the first file only. Where Ubuntu asks for a profile and the file brings none, it says how to allow it.
   - sandbox: with `--sandbox bubblewrap`, the programs of a model have that one, by the system's own rules.
   - window: it is there and signed in to the core, which only a webview that shows pages can do.
   - closed: the window's program ends; the core goes on, from a program that is still there, and its page still loads.
   - stop: `demido stop` stops it.
   - update: with `--updates <folder>` (a rehearsal's, scripts/update-trial.mjs), the app is offered a newer version and puts it
     in its own place: every file is the new one, and the app and a core run again. A .deb or .rpm is given to the installed
     Demido by an administrator, as the app does it once the password was given (DECISIONS F54).
   - setup again: on Windows, the setup run over a server that runs replaces its program.
   - take off: all of it goes, on Windows while the server runs. Settings and caches of the person's are only listed.

   Every fault is listed, and the run fails at the end if there was one: one bad file does not hide the next.
   Demido's own data goes to a folder made for each try (`DEMIDO_HOME`). */
import { spawn, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { appendFileSync, chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, readdirSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { homedir, tmpdir } from 'node:os'
import { dirname, join, resolve, sep } from 'node:path'
import { downloads, installerName, readGiven, whenStarted } from './release-files.mjs'
import { useBrowser } from './try-browser.mjs'
import { useTool } from './try-tool.mjs'
import { NEXT, announce } from './update-trial.mjs'

const SYSTEM = process.platform
const EXE = SYSTEM === 'win32' ? '.exe' : ''
const APP = 'Demido Studio'
const OURS = ['demido-desktop', 'demido', 'demido-whatsapp']

const wait = (ms) => new Promise((done) => setTimeout(done, ms))

/** Asks again and again until something is there, or the time is over. */
export async function until(seconds, ask) {
  const end = Date.now() + seconds * 1000
  for (;;) {
    const got = await ask()
    if (got || Date.now() > end) return got || null
    await wait(500)
  }
}

/** Runs a program to its end; its words when it did not end well. */
function run(program, words, { env, ok = false, minutes = 10 } = {}) {
  const done = spawnSync(program, words, { encoding: 'utf8', env: env ?? process.env, maxBuffer: 64 * 1024 * 1024, timeout: minutes * 60_000, windowsHide: true })
  const said = `${done.stdout ?? ''}${done.stderr ?? ''}`.trim()
  if (!ok && (done.error || done.status !== 0)) throw new Error(`${program} ${words.join(' ')}: ${done.error?.message ?? `ended with ${done.status ?? done.signal}`}\n${said.split('\n').slice(-15).join('\n')}`)
  return { ok: !done.error && done.status === 0, said, out: (done.stdout ?? '').trim() }
}
/** The same as the machine's administrator. */
const asRoot = (program, words, more) => (process.getuid() === 0 ? run(program, words, more) : run('sudo', [program, ...words], more))
const powershell = (text) => run('powershell', ['-NoProfile', '-NonInteractive', '-Command', text], { ok: true })

/** Everything in a folder, however deep. */
function inside(folder) {
  return readdirSync(folder, { withFileTypes: true }).flatMap((e) => {
    const path = join(folder, e.name)
    return e.isDirectory() ? [path, ...inside(path)] : [path]
  })
}
const sum = (path) => createHash('sha256').update(readFileSync(path)).digest('hex')
const apt = (...words) => ['env', ['DEBIAN_FRONTEND=noninteractive', 'apt-get', ...words]]
/** A screen nobody sees, and what looks at it. */
const SCREEN = { apt: apt('install', '-y', '-qq', 'xvfb', 'dbus', 'x11-utils', 'imagemagick'), dnf: ['dnf', ['install', '-y', '-q', 'xorg-x11-server-Xvfb', 'dbus-daemon', 'xwininfo', 'ImageMagick']] }
const isFile = (path) => statSync(path, { throwIfNoEntry: false })?.isFile() ?? false

/** What of an installed app matters here, found among its files. */
export function parts(files) {
  const named = (name) => files.find((f) => f.endsWith(`${sep}${name}`) && isFile(f))
  const page = files.find((f) => f.endsWith(`${sep}ui${sep}index.html`))
  return { app: named(`demido-desktop${EXE}`), core: named(`demido${EXE}`), ui: page && dirname(page), files }
}

// ───────── putting each kind of file on the machine, and taking it off ─────────

/** A Linux package. Before anything else is added to the machine, every library its programs need must be there: what
    the package asks for has to be enough on a computer that has nothing else. */
function linuxPackage(file, bare, { name, install, only, list, shows, remove, tools }) {
  asRoot(...install(file, ...(bare ? [only] : [])))
  const found = parts(run(...list(name)).out.split('\n').filter(isFile))
  const lacks = [found.app, found.core].flatMap((p) => run('ldd', [p], { ok: true }).said.split('\n').filter((l) => l.includes('not found')).map((l) => `${p}: ${l.trim()}`))
  asRoot(...tools)
  return {
    ...found,
    version: () => run(...shows(name)).out,
    faults: lacks.map((l) => `a library is missing after the install: ${l}`),
    remove: ({ see }) => {
      asRoot(...remove(name))
      see(!existsSync(PROFILE), 'no AppArmor profile of it is left', `${PROFILE} is still there`)
    },
  }
}
/** What lets Demido make its sandbox on Ubuntu 24.04 and later (DECISIONS F53), and the rule of Ubuntu's that asks for it. */
const PROFILE = '/etc/apparmor.d/demido'
const RULE = '/proc/sys/kernel/apparmor_restrict_unprivileged_userns'
const asksForProfiles = () => existsSync(RULE) && readFileSync(RULE, 'utf8').trim() === '1'

/** Every kind: `(file, folder, env, bare)` to `{ app, core, ui, files, faults?, again?, remove }`. `folder` is this try's own. */
const KINDS = {
  deb: (file, _, __, bare) =>
    linuxPackage(file, bare, {
      name: run('dpkg-deb', ['-f', file, 'Package']).out,
      install: (f, ...how) => apt('install', '-y', '-qq', ...how, f),
      only: '--no-install-recommends',
      list: (n) => ['dpkg', ['-L', n]],
      shows: (n) => ['dpkg-query', ['-W', '-f', '${Version}', n]],
      remove: (n) => apt('remove', '-y', '-qq', n),
      tools: SCREEN.apt,
    }),
  rpm: (file, _, __, bare) =>
    linuxPackage(file, bare, {
      name: run('rpm', ['-qp', '--qf', '%{NAME}', file]).out,
      install: (f, ...how) => ['dnf', ['install', '-y', '-q', ...how, f]],
      only: '--setopt=install_weak_deps=False',
      list: (n) => ['rpm', ['-ql', n]],
      shows: (n) => ['rpm', ['-q', '--qf', '%{VERSION}', n]],
      remove: (n) => ['dnf', ['remove', '-y', '-q', n]],
      tools: SCREEN.dnf,
    }),
  AppImage: (file, folder) => {
    // What every desktop has and a server need not: what opens an AppImage (FUSE), and the drivers of the screen, which an
    // AppImage never brings with it (AppImage's own list of what to leave out).
    asRoot(...apt('update', '-qq'))
    asRoot(...apt('install', '-y', '-qq', 'fuse3', 'libegl1', 'libgl1', 'libgles2', 'libgl1-mesa-dri', 'fonts-dejavu-core'))
    asRoot(...SCREEN.apt)
    const app = join(folder, 'Demido-Studio.AppImage')
    copyFileSync(file, app)
    chmodSync(app, 0o755)
    // Only to compare with: opened, it lies in a folder of its own that is gone when it ends.
    const look = join(folder, 'look')
    mkdirSync(look)
    const unpacked = spawnSync(app, ['--appimage-extract'], { cwd: look, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 })
    if (unpacked.status !== 0) throw new Error(`--appimage-extract: ${unpacked.error?.message ?? unpacked.stderr}`)
    const within = parts(inside(look))
    return { app, core: null, ui: within.ui, sample: within.core, files: [app], remove: () => rmSync(app) }
  },
  'setup.exe': (file, _, env) => {
    run(file, ['/S'], { env })
    const folder = join(process.env.LOCALAPPDATA, APP)
    if (!existsSync(folder)) throw new Error(`the setup ended well, and ${folder} is not there`)
    const got = parts(inside(folder))
    return { ...got, again: (t) => setUpAgain(t, file, got.core), remove: (t) => takeOffWindows(t, folder, got.core) }
  },
  dmg: (file, folder) => {
    const disk = join(folder, 'disk')
    mkdirSync(disk)
    run('hdiutil', ['attach', '-nobrowse', '-readonly', '-mountpoint', disk, file])
    const app = join('/Applications', `${APP}.app`)
    try {
      run('ditto', [join(disk, `${APP}.app`), app])
    } finally {
      run('hdiutil', ['detach', '-force', disk], { ok: true })
    }
    return macApp(app)
  },
  // What the app's own updater puts in the app's place (it is not offered to people, but it must open as well).
  'app.tar.gz': (file, folder) => {
    run('tar', ['-xzf', file, '-C', folder])
    return macApp(join(folder, `${APP}.app`))
  },
  archive: (file, folder) => {
    const to = join(folder, 'unpacked')
    mkdirSync(to)
    if (SYSTEM === 'win32') run('powershell', ['-NoProfile', '-NonInteractive', '-Command', `Expand-Archive -LiteralPath '${file}' -DestinationPath '${to}'`])
    else run('tar', ['-xzf', file, '-C', to])
    const [only, ...more] = readdirSync(to)
    if (!only || more.length) throw new Error(`the archive holds ${[only, ...more].join(', ') || 'nothing'}, and should hold one folder`)
    const whole = join(to, only)
    return { ...parts(inside(whole)), app: null, remove: () => rmSync(whole, { recursive: true }) }
  },
}

/** What the app and the core are signed to be allowed (apps/desktop/src-tauri/Entitlements.plist). */
const MAY = ['device.audio-input', 'device.camera', 'cs.allow-jit', 'cs.allow-unsigned-executable-memory'].map((p) => `com.apple.security.${p}`)

function macApp(app) {
  const got = parts(inside(app))
  const faults = []
  const seal = run('codesign', ['--verify', '--deep', '--strict', app], { ok: true })
  if (!seal.ok) faults.push(`macOS says the app was changed after it was put together: ${seal.said}`)
  for (const signed of [app, got.core].filter(Boolean)) {
    const says = run('codesign', ['-d', '--entitlements', '-', '--xml', signed], { ok: true }).said
    const lacks = MAY.filter((p) => !says.includes(p))
    if (lacks.length) faults.push(`${signed} is not signed with ${lacks.join(', ')}`)
  }
  // What macOS shows when it asks the person. An app that asks without such words is ended on the spot.
  for (const asks of ['NSMicrophoneUsageDescription', 'NSCameraUsageDescription']) {
    const words = run('plutil', ['-extract', asks, 'raw', '-o', '-', join(app, 'Contents', 'Info.plist')], { ok: true })
    if (!words.ok || !words.out.trim()) faults.push(`the app does not say why it asks (${asks})`)
  }
  return { ...got, bundle: app, faults, remove: () => rmSync(app, { recursive: true }) }
}

// ───────── Windows: a setup over a server that runs ─────────

const START = 'Demido Studio server'
const startsWithComputer = () => run('reg', ['query', 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run', '/v', START], { ok: true }).ok

/** The server alone, from its installed program, once it answers. */
async function serve(core, env, home) {
  rmSync(join(home, 'running.json'), { force: true })
  spawn(core, ['serve'], { env, cwd: home, stdio: 'ignore', detached: true, windowsHide: true }).unref()
  const up = await until(60, async () => {
    const said = note(home)
    return said && (await health(said.address))
  })
  if (!up) throw new Error(`the installed server (${core} serve) did not answer within a minute`)
}

/** Windows replaces no program that runs: the setup has to stop the server first. The program is marked, by a few bytes at its
    end that change nothing in it, so that one which was not replaced is seen. */
async function setUpAgain({ see, env, home }, file, core) {
  const whole = sum(core)
  appendFileSync(core, 'marked by try-download')
  await serve(core, env, home)
  const again = run(file, ['/S'], { env, ok: true })
  see(again.ok, 'the same setup over a server that runs ends well', `the setup over a server that runs failed: ${again.said || 'it said nothing'}`)
  see(isFile(core) && sum(core) === whole, 'demido.exe is the new file then', 'demido.exe is still the old file: it was not replaced')
}

async function takeOffWindows({ see, env, home }, folder, core) {
  run(core, ['start-with-computer', 'on'], { env, ok: true })
  if (!startsWithComputer()) see(false, '', `"demido start-with-computer on" made no Run value "${START}", so its removal could not be tried`)
  await serve(core, env, home)
  // The uninstaller starts a copy of itself and ends at once; the copy takes everything off.
  run(join(folder, 'uninstall.exe'), ['/S'], { env })
  await until(90, () => !existsSync(folder))
  see(!existsSync(folder), 'its folder is gone', `${folder} is still there, with ${existsSync(folder) ? inside(folder).slice(0, 10).join(', ') || 'nothing in it' : ''}`)
  see(!startsWithComputer(), `the Run value "${START}" is gone`, `the Run value "${START}" is still there`)
  const still = running()
  see(!still.length, 'no program of it runs', `still running after it was taken off: ${still.map((p) => `${p.name} (${p.pid})`).join(', ')}`)
}

// ───────── an update ─────────

/** What tells the installed files from those an update puts there, though both are the same: something is added to the old
    ones that changes nothing in them. `gone()` says whether it went with them. What starts an AppImage runs a moment longer
    than what was in it, and nobody can write to a program that runs: `patience` is how many seconds that may take. */
export async function marked(got, patience = 30) {
  if (got.bundle) {
    // A file that lies in the app and is not of it: nothing in the programs' own seals is touched.
    const mark = join(got.bundle, 'Contents', 'Resources', 'marked by try-download')
    writeFileSync(mark, '')
    return { gone: () => existsSync(got.bundle) && !existsSync(mark), what: 'the app' }
  }
  const files = [got.app, got.core].filter(Boolean).map((file) => ({ file, whole: sum(file) }))
  for (const { file } of files) {
    const written = await until(patience, () => {
      try {
        appendFileSync(file, 'marked by try-download')
        return true
      } catch (e) {
        if (e.code !== 'ETXTBSY' && e.code !== 'EBUSY') throw e
      }
    })
    if (!written) throw new Error(`${file} still runs, ${patience} seconds after Demido was stopped`)
  }
  return { gone: () => files.every(({ file, whole }) => isFile(file) && sum(file) === whole), what: files.map(({ file }) => file).join(' and ') }
}

/** The app finds a newer version, installs it by itself, and is there again. */
async function updateItself({ see, env, home }, got, { file, signature, platform, kind }, said) {
  const command = got.core ?? got.sample
  run(command, ['settings', 'set', 'updates.auto', 'true'], { env })
  const mark = await marked(got)
  const from = await announce({ file, signature, platform, kind })
  const more = { DEMIDO_DESKTOP_UPDATES_AT: from.at, DEMIDO_DESKTOP_UPDATE_AFTER: '5' }
  const [program, words] = got.bundle ? ['open', ['-n', ...Object.entries({ DEMIDO_HOME: home, ...more }).flatMap(([k, v]) => ['--env', `${k}=${v}`]), got.bundle]] : [got.app, []]
  const log = openSync(said, 'a')
  rmSync(join(home, 'running.json'), { force: true })
  try {
    spawn(program, words, { env: { ...env, ...more }, cwd: home, stdio: ['ignore', log, log], detached: true }).on('error', () => {}).unref()
    const first = await until(120, async () => (await health(note(home)?.address ?? '')) && running().find((p) => p.name === 'demido-desktop'))
    if (!first) throw new Error('the app did not open again to be updated')
    const last = () => readFileSync(said, 'utf8').trim().split('\n').slice(-12).join('\n')
    if (!(await until(120, () => from.fetched() > 0))) throw new Error(`it did not fetch the update (it asked ${from.asked()} times). It said:\n${last()}`)
    const placed = await until(240, () => mark.gone())
    see(placed, `${mark.what}: replaced with the new`, `${mark.what}: still the old, four minutes after the update was fetched. It said:\n${last()}`)
    if (!placed) return
    const again = await until(120, () => running().find((p) => p.name === 'demido-desktop' && p.pid !== first.pid))
    see(again && !running().some((p) => p.pid === first.pid), 'the app that ran ended, and the new one was started', `the new app was not started, or the old one still runs. It said:\n${last()}`)
    // Windows' setup starts the app as the desktop would, without what this try gave it: it is in its usual folder then.
    const usual = SYSTEM === 'win32' ? join(process.env.LOCALAPPDATA, 'demido', 'data') : home
    const its = await until(120, async () => [home, usual].map((h) => ({ h, core: note(h) })).find(({ core }) => core && running().some((p) => p.pid === core.pid)))
    see(its && (await until(60, () => health(its.core.address))), 'a core of the new version answers', 'no core answers after the update')
    if (its) run(command, ['stop'], { env: { ...env, DEMIDO_HOME: its.h }, ok: true, minutes: 2 })
  } finally {
    from.end()
  }
}

/** What the app does with a package of the system's, once the person gave an administrator's password. */
async function updatePackage({ see }, got, { file, signature, kind }) {
  const give = (program, words) => {
    const bytes = readFileSync(file)
    const line = JSON.stringify({ version: NEXT, signature: readFileSync(signature, 'utf8').trim(), kind, bytes: bytes.length })
    const done = spawnSync(program, words, { input: Buffer.concat([Buffer.from(`${line}\n`), bytes, Buffer.from('go\n')]), timeout: 10 * 60_000, maxBuffer: 64 * 1024 * 1024 })
    return { ok: done.status === 0, said: `${done.stdout ?? ''}${done.stderr ?? ''}${done.error?.message ?? ''}`.trim() }
  }
  const alone = give(got.core, ['install-update'])
  see(!alone.ok && alone.said.includes('administrator'), 'nobody but an administrator can do it', `it was done, or refused for something else, without an administrator: ${alone.said}`)
  const done = give('sudo', [got.core, 'install-update'])
  see(done.ok && got.version().startsWith(NEXT), `the package installed is ${got.version()}`, `it is still ${got.version()}: ${done.said}`)
}

// ───────── a screen, and what is on it ─────────

/** On Linux: a screen nobody sees, and the bus that a desktop's programs talk over. */
async function screen(folder) {
  if (SYSTEM !== 'linux') return { env: {}, end: () => {} }
  const number = 90 + Math.floor(Math.random() * 100)
  const x = spawn('Xvfb', [`:${number}`, '-screen', '0', '1440x900x24', '-nolisten', 'tcp'], { stdio: 'ignore' })
  const bus = join(folder, 'bus')
  const d = spawn('dbus-daemon', ['--session', '--nofork', `--address=unix:path=${bus}`], { stdio: 'ignore' })
  for (const p of [x, d]) p.on('error', () => {})
  const up = await until(20, () => existsSync(`/tmp/.X11-unix/X${number}`) && existsSync(bus))
  const end = () => [x, d].forEach((p) => p.kill())
  if (!up) {
    end()
    throw new Error('no screen could be made: Xvfb or dbus-daemon did not start')
  }
  return { env: { DISPLAY: `:${number}`, DBUS_SESSION_BUS_ADDRESS: `unix:path=${bus}`, XDG_SESSION_TYPE: 'x11' }, end }
}

/** Whether the app's window is on the screen. macOS tells that only to programs the person allowed: null there. */
function windowThere(env) {
  if (SYSTEM === 'linux') return run('xwininfo', ['-root', '-tree'], { env, ok: true }).said.includes(`"${APP}"`)
  if (SYSTEM === 'win32') return powershell('(Get-Process demido-desktop -ErrorAction SilentlyContinue).MainWindowTitle').out.includes(APP)
  return null
}

/** A picture of the screen, for a person to look at. One that cannot be taken is no fault of the app's. */
function picture(to, env) {
  mkdirSync(dirname(to), { recursive: true })
  rmSync(to, { force: true })
  if (SYSTEM === 'linux') run('import', ['-window', 'root', to], { env, ok: true })
  else if (SYSTEM === 'darwin') run('screencapture', ['-x', to], { ok: true, minutes: 1 })
  else powershell(`Add-Type -AssemblyName System.Windows.Forms, System.Drawing; $b = [System.Windows.Forms.SystemInformation]::VirtualScreen; $p = New-Object System.Drawing.Bitmap $b.Width, $b.Height; [System.Drawing.Graphics]::FromImage($p).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size); $p.Save('${to}')`)
  return existsSync(to)
}

// ───────── Demido's programs that run ─────────

/** The programs of ours that run, as `[{ pid, name }]`. */
function running() {
  if (SYSTEM === 'win32') {
    return powershell('Get-Process demido-desktop, demido, demido-whatsapp -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Id) $($_.ProcessName)" }')
      .out.split('\n').map((l) => l.trim().split(' ')).filter(([pid, name]) => pid && name).map(([pid, name]) => ({ pid: Number(pid), name }))
  }
  if (SYSTEM === 'linux') {
    // From /proc, as a bare container has no `ps`. One that ended and is not yet counted out ("Z") runs no more.
    return readdirSync('/proc').filter((n) => /^\d+$/.test(n)).flatMap((pid) => {
      try {
        const [, name, state] = /^\d+ \((.*)\) (\S)/.exec(readFileSync(`/proc/${pid}/stat`, 'utf8'))
        return state !== 'Z' && OURS.includes(name) ? [{ pid: Number(pid), name }] : []
      } catch {
        return []
      }
    })
  }
  return run('ps', ['-A', '-o', 'pid=,stat=,comm='])
    .out.split('\n').map((l) => /^\s*(\d+)\s+(\S+)\s+(.*)$/.exec(l)).filter((m) => m && !m[2].startsWith('Z')).map(([, pid, , comm]) => ({ pid: Number(pid), name: comm.split('/').pop() }))
    .filter((p) => OURS.includes(p.name))
}
function end(pid, how = 'SIGTERM') {
  try {
    process.kill(pid, how)
  } catch {
    // It has ended by itself.
  }
}

/** What the core wrote about itself in its data folder, once it listens. */
function note(home) {
  try {
    return JSON.parse(readFileSync(join(home, 'running.json'), 'utf8'))
  } catch {
    return null
  }
}
async function get(address, path) {
  try {
    const answer = await fetch(`http://${address}${path}`, { signal: AbortSignal.timeout(10_000) })
    return answer.ok ? Buffer.from(await answer.arrayBuffer()) : null
  } catch {
    return null
  }
}
async function health(address) {
  const said = await get(address, '/api/v1/health')
  return said ? JSON.parse(said.toString('utf8')) : null
}

// ───────── what is left behind ─────────

/** Where a program leaves things on each system; what is there with Demido's name on it. */
function traces() {
  const home = homedir()
  const roots = {
    linux: ['.config', '.config/autostart', '.local/share', '.local/share/applications', '.local/state', '.cache'].map((p) => join(home, p)).concat('/usr/share/applications', '/usr/bin', '/usr/lib', '/usr/lib64', '/usr/share/doc', '/opt', '/etc'),
    darwin: ['Application Support', 'Caches', 'HTTPStorages', 'LaunchAgents', 'Logs', 'Preferences', 'Saved Application State', 'WebKit'].map((p) => join(home, 'Library', p)).concat('/Applications'),
    win32: [process.env.LOCALAPPDATA, process.env.APPDATA, join(process.env.LOCALAPPDATA ?? '', 'Programs'), join(process.env.APPDATA ?? '', 'Microsoft', 'Windows', 'Start Menu', 'Programs'), join(home, 'Desktop')],
  }[SYSTEM]
  const found = roots.filter((r) => existsSync(r)).flatMap((r) => readdirSync(r).filter((n) => /demido/i.test(n)).map((n) => join(r, n)))
  if (SYSTEM === 'win32') {
    const keys = ['HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall', 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run', 'HKCU\\Software']
    for (const key of keys) found.push(...run('reg', ['query', key], { ok: true }).out.split('\n').map((l) => l.trim()).filter((l) => /demido/i.test(l)).map((l) => `registry: ${l}`))
  }
  return found
}

// ───────── one file, from the install to what is left ─────────

export async function tryOne({ file, kind, version, platform, updates, pictures, sandbox, browser, bare }) {
  const folder = realpathSync(mkdtempSync(join(tmpdir(), 'demido-try-')))
  const home = join(folder, 'home')
  mkdirSync(home)
  const [faults, notes] = [[], []]
  let part = 'install'
  const see = (ok, good, bad) => (ok ? notes.push(`${part}: ${good}`) : faults.push(`${part}: ${bad}`))
  /** One part. What goes wrong in it is its fault; the parts after it are still tried. */
  const during = async (name, does) => {
    part = name
    try {
      await does()
    } catch (e) {
      faults.push(`${name}: ${e.message}`)
    }
  }
  const before = new Set(traces())
  let env = { ...process.env, DEMIDO_HOME: home }
  let got
  let core
  let shown = { env: {}, end: () => {} }

  await during('install', async () => {
    const found = await KINDS[kind](file, folder, env, bare)
    got = found
    for (const f of got.faults ?? []) faults.push(`install: ${f}`)
    if (kind !== 'archive' && !got.app) throw new Error("the window's program (demido-desktop) is not among what was installed")
    if (kind !== 'AppImage' && !got.core) throw new Error('the core (demido) is not among what was installed')
    if (!got.ui) throw new Error("the window's files (ui/index.html) are not among what was installed")
    notes.push('install: done')
  })
  const whole = got && got.ui && (got.app || kind === 'archive') && (got.core || kind === 'AppImage')

  if (whole) {
    await during('open', async () => {
      if (got.app) shown = await screen(folder)
      env = { ...env, ...shown.env }
      const log = openSync(join(folder, 'said.txt'), 'a')
      // macOS opens an app through `open`, as a double click does; everything else is started by its path.
      const [program, words] = got.bundle ? ['open', ['-n', '--env', `DEMIDO_HOME=${home}`, got.bundle]] : got.app ? [got.app, []] : [got.core, ['serve']]
      const started = spawn(program, words, { env, cwd: got.app ? home : dirname(got.core), stdio: ['ignore', log, log], detached: true })
      let ended = null
      started.on('error', (e) => (ended = e.message))
      // `open` ends well once the app is started.
      started.on('exit', (code, signal) => (ended = got.bundle && code === 0 ? null : `it ended with ${code ?? signal}`))
      started.unref()

      core = await until(120, async () => {
        const said = note(home)
        return said && (await health(said.address)) ? said : ended && 'none'
      })
      if (!core || core === 'none') {
        core = null
        if (pictures && got.app) picture(join(pictures, `${kind}.png`), env)
        const last = (text) => text.trim().split('\n').slice(-20).join('\n') || '(nothing)'
        // The app starts the core out of sight; started by itself, it says why it does not run.
        const alone = got.app ? spawnSync(got.core ?? got.sample, ['serve'], { env, encoding: 'utf8', timeout: 10_000 }) : null
        throw new Error([`no core answered: ${ended ?? 'two minutes went by'}. What was started said:`, last(readFileSync(join(folder, 'said.txt'), 'utf8')), ...(alone ? ['The core, started by itself, said:', last(`${alone.stdout}${alone.stderr}`)] : [])].join('\n'))
      }
      const { status, version: said } = await health(core.address)
      see(status === 'ok' && said === version, `the core at ${core.address} is well, and is ${said}`, `the core says it is "${said}" and "${status}", and should be "${version}" and "ok"`)
      // An AppImage is a folder that is there only while it is open: its core keeps itself in Demido's folder (DECISIONS F53).
      const its = got.core ?? join(home, 'desktop-app', 'demido')
      if (!core.program) {
        core.program = its
        throw new Error('the core does not write down which program it is ("program" in running.json)')
      }
      see(isFile(its) && realpathSync(core.program) === realpathSync(its), `it runs from ${core.program}`, `the core that runs is ${core.program}, and should be ${its}`)
    })
  }

  if (core) {
    await during('files', async () => {
      for (const name of ['index.html', 'notices.txt']) {
        const own = isFile(join(got.ui, name)) && readFileSync(join(got.ui, name))
        see(own && (await get(core.address, `/${name}`))?.equals(own), `${name} comes from it (${own.length} bytes)`, own ? `${name} is not served as it was installed` : `${name} was not installed`)
      }
    })
    await during('helper', () => {
      const helper = join(dirname(core.program), `demido-whatsapp${EXE}`)
      const answer = isFile(helper) ? run(helper, ['--version'], { ok: true }).said : ''
      see(answer === `demido-whatsapp ${version}`, `it lies beside the core and starts`, isFile(helper) ? `it says "${answer}", and should say "demido-whatsapp ${version}"` : `it is not at ${helper}`)
    })
    let has = null
    await during('tool', async () => {
      const used = await useTool({ core: core.program, env, folder, address: core.address })
      has = used.sandbox
      notes.push(`tool: a WASM tool runs in it: ${used.said}`)
    })
    if (browser) {
      await during('browser', async () => {
        const said = await useBrowser({ core: core.program, env, address: core.address }).catch((e) => e)
        // Only the package brings the profile Ubuntu asks for; a Demido put there by hand says how to get one (docs/INSTALL.md).
        if (kind !== 'deb' && asksForProfiles()) see(said instanceof Error && said.message.includes('sandbox allow'), 'without a profile, it says how to allow the browser here', `without a profile, it should say how to allow it, and says: ${said.message ?? said}`)
        else if (said instanceof Error) throw said
        else notes.push(`browser: ${said}`)
      })
    }
    await during('sandbox', () => {
      if (!sandbox) return notes.push(`sandbox: ${has ? `${has.kind}${has.why_not ? ` (${has.why_not})` : ''}` : 'not known'}; none was asked for here`)
      // Where the system lets every program make a sandbox, finding one shows nothing about the profile.
      if (kind === 'deb') see(asksForProfiles(), "Ubuntu's own rule is on here: only a program with a profile makes one", `this machine does not have Ubuntu's rule on (${RULE}), so nothing is shown here about a real one`)
      see(has?.kind === sandbox, `Demido has a working one: ${has?.kind}`, `Demido should have ${sandbox}, and has ${has ? `${has.kind}: ${has.why_not}` : 'not said which: see the part "tool"'}`)
    })
  }

  if (core && got.app) {
    await during('window', async () => {
      // The core writes down each browser it lets in; in this folder of data there is only the app's window.
      const signedIn = await until(60, () => isFile(join(home, 'browsers')) && readFileSync(join(home, 'browsers'), 'utf8').trim())
      see(signedIn, 'it signed in to the core', 'it did not sign in to the core within a minute: the webview shows no page')
      const there = await until(20, () => windowThere(env) !== false)
      see(there, windowThere(env) === null ? 'macOS does not say which windows there are; see the picture' : `"${APP}" is on the screen`, `no window called "${APP}" is on the screen`)
      await wait(5000)
      const shot = join(pictures ?? folder, `${kind}.png`)
      const taken = picture(shot, env)
      notes.push(`window: ${taken ? `a picture of the screen is kept as ${kind}.png` : 'no picture of the screen could be taken'}`)
      // On Linux the screen holds this window and nothing else: a webview that draws nothing leaves it in one colour or two.
      if (SYSTEM === 'linux' && taken) {
        const colours = Number(run('identify', ['-format', '%k', shot], { ok: true }).out)
        see(colours > 50, `its page is drawn (${colours} colours)`, `its page is not drawn: the screen has ${colours} colours`)
      }
    })
    await during('closed', async () => {
      // Closing the window hides it; this is what signing out, or a crash, does to the window's program.
      const shells = running().filter((p) => p.name === 'demido-desktop')
      see(shells.length === 1, 'one window program ran', `${shells.length} programs called demido-desktop ran, and there should be one`)
      shells.forEach((p) => end(p.pid))
      if (!(await until(15, () => !running().some((p) => p.name === 'demido-desktop')))) throw new Error("the window's program does not end")
      await wait(3000)
      see(await health(core.address), 'the core goes on', 'the core ended with the window')
      see(isFile(core.program), "the core's program is still there", `the core's program is gone with the window (${core.program})`)
      // The page, and what it names: a browser that opens Demido now must get all of it.
      const page = (await get(core.address, '/'))?.toString('utf8') ?? ''
      const named = [...page.matchAll(/(?:src|href)="\.?\/(assets\/[^"]+)"/g)].map((m) => m[1])
      const lacks = []
      for (const name of named) if (!(await get(core.address, `/${name}`))?.length) lacks.push(name)
      see(named.length && !lacks.length, `its page still loads, with the ${named.length} files it names`, page ? `its page ${named.length ? `lacks ${lacks.join(', ')}` : 'names no files: it is not the window\'s'}` : 'its page does not load any more')
    })
  }

  if (core) {
    await during('stop', async () => {
      const program = got.core ?? core.program
      const said = isFile(program) ? run(program, ['stop'], { env, ok: true, minutes: 2 }).said : 'its program is gone'
      const quiet = await until(30, async () => !(await health(core.address)) && !running().some((p) => p.name === 'demido'))
      see(quiet, 'it stops when asked', `demido stop did not stop it: ${said}`)
    })
  }
  const endAll = (when) => {
    const left = running()
    // One that never came to answer was not asked to stop either: that fault is told already.
    if (left.length && core) faults.push(`${when}: still running: ${left.map((p) => `${p.name} (${p.pid})`).join(', ')}`)
    left.forEach((p) => end(p.pid, 'SIGKILL'))
  }
  endAll('stop')
  await wait(1000)
  const tools = { see, env, home }
  // The .dmg is opened by hand; the app in it is replaced with the archive beside it.
  const newer = kind === 'deb' || kind === 'rpm' ? NEXT : version
  const as = kind === 'dmg' ? 'app.tar.gz' : kind
  const next = updates && kind !== 'archive' ? { name: installerName(newer, platform, as), platform, kind: as } : null
  if (core && next) {
    await during('update', async () => {
      const update = { ...next, file: join(newer === NEXT ? updates : dirname(file), next.name), signature: join(updates, `${next.name}.sig`) }
      if (newer === NEXT) await updatePackage(tools, got, update)
      else await updateItself(tools, got, update, join(folder, 'said.txt'))
    })
    running().forEach((p) => end(p.pid, 'SIGKILL'))
    await wait(1000)
  }
  if (core && got.again) await during('setup again', () => got.again(tools))
  if (got) {
    await during('take off', async () => {
      await got.remove(tools)
      const still = got.files.filter(isFile)
      see(!still.length, 'every file of it is gone', `left after it was taken off: ${still.slice(0, 10).join(', ')}${still.length > 10 ? `, and ${still.length - 10} more` : ''}`)
    })
    endAll('take off')
  }
  shown.end()
  const behind = traces().filter((t) => !before.has(t))
  notes.push(`left behind: ${behind.join(', ') || 'nothing, beside its folder of data'}`)
  // A person's own folders keep what the person made; the system's keep nothing of a program that was taken off.
  const system = behind.filter((t) => /^\/(usr|etc|opt|Applications)\//.test(t))
  if (got && system.length) faults.push(`take off: still in the system's folders: ${system.join(', ')}`)
  await wait(1000)
  try {
    rmSync(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 })
  } catch (e) {
    notes.push(`this try's own folder could not be deleted: ${e.message}`)
  }
  return { faults, notes }
}

async function main(words) {
  const { in: dir, version, platform, only, updates, pictures, sandbox, browser, bare, 'throw-away-machine': thrownAway } = readGiven(words)
  if (thrownAway !== true) throw new Error('this installs and removes programs, and ends every Demido that runs. It is for a machine that is thrown away afterwards; say so with --throw-away-machine')
  if (typeof dir !== 'string' || typeof version !== 'string' || typeof platform !== 'string') throw new Error('--in, --version and --platform are needed')
  const kinds = typeof only === 'string' ? only.split(',') : null
  const files = downloads(version, platform).filter((f) => !kinds || kinds.includes(f.kind))
  if (!files.length || (kinds && files.length !== kinds.length)) throw new Error(`${platform} has no ${only}`)
  if (running().length) throw new Error('a Demido runs here already: this is not a fresh machine, and nothing was done')
  let bad = 0
  for (const { name, kind } of files) {
    console.log(`\n── ${name}`)
    const file = resolve(dir, name)
    const { faults, notes } = existsSync(file) ? await tryOne({ file, kind, version, platform, updates: typeof updates === 'string' ? resolve(updates) : null, sandbox, browser: browser === true && name === files[0].name, bare: bare === true, pictures: typeof pictures === 'string' ? resolve(pictures) : null }) : { faults: ['the file is not there'], notes: [] }
    for (const n of notes) console.log(`   ok    ${n}`)
    for (const f of faults) console.log(`   FAULT ${f}`)
    if (faults.length) bad++
    if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `\n**${name}**: ${faults.length ? 'at fault' : 'installs, opens and goes'}\n\n${[...faults.map((f) => `- FAULT: ${f.replaceAll('\n', '\n  ')}`), ...notes.map((n) => `- ${n}`)].join('\n')}\n`)
  }
  if (bad) throw new Error(`${bad} of ${files.length} files are at fault`)
  console.log(`\nAll ${files.length} install, open and go.`)
}

whenStarted(import.meta.url, 'try-download', main)
