#!/usr/bin/env node
/* The desktop app's installers, as the release workflow handles them (DECISIONS F9 to F13, R17 and R18).

     node scripts/desktop-installers.mjs collect --bundle <tauri's bundle folder> --version 0.1.0 --platform linux-x64 --out installers
     node scripts/desktop-installers.mjs manifest --in release --version 0.1.0 --tag v0.1.0 --repo owner/name
     node scripts/desktop-installers.mjs server --archive release/demido-studio-0.1.0-linux-x64.tar.gz --platform linux-x64 --out installers

   `collect` copies what Tauri's bundler made into one folder, each named for the version and the platform
   (demido-studio-desktop-0.1.0-linux-x64.deb, …), and stops when one of the platform's installers is missing.

   `manifest` writes `latest.json`, the file the desktop app and `demido update` read from the newest release
   (`releases/latest/download/latest.json`): for each file the updater can install, the name it is asked for by
   (scripts/release-files.mjs), its signature (`<file>.sig`, made by scripts/signing.mjs) and its address in the
   release. It stops when a file or its signature is missing: half an announcement would leave some computers
   without their update, unnoticed.

   `server` writes the same for one server package alone, as `updater-server-<platform>.json`. The release does
   not use it; the trial of `demido update` does (core/dev/server-update-trial.sh). */
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'
import { MANIFEST, PLATFORMS, downloads, installerName, readGiven, updaterNames } from './release-files.mjs'

const [, , action, ...rest] = process.argv
const stop = (why) => { console.error(`desktop-installers: ${why}`); process.exit(1) }
let given
try {
  given = readGiven(rest)
} catch (e) {
  stop(e.message)
}

/** What Tauri's bundler calls each kind of installer. */
const MADE = { deb: '.deb', rpm: '.rpm', AppImage: '.AppImage', 'setup.exe': '-setup.exe', 'app.tar.gz': '.app.tar.gz', dmg: '.dmg' }
/** What Tauri names what it makes after: the app's product name. Its bundle folder holds the tools it used too
    (`linuxdeploy-x86_64.AppImage` and `linuxdeploy-plugin-appimage.AppImage` beside the app's AppImage), which once
    took the app's place in a rehearsal: only files named after the app are installers. Read only where installers are
    collected: the machine that signs has these scripts and nothing else of the repository. */
const product = () => JSON.parse(readFileSync(new URL('../apps/desktop/src-tauri/tauri.conf.json', import.meta.url), 'utf8')).productName

function files(dir) {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name)
    // An app or an AppDir is what an installer is made of, not one.
    return statSync(path).isDirectory() && !name.endsWith('.app') && !name.endsWith('.AppDir') ? files(path) : [path]
  })
}

if (action === 'collect') {
  const { bundle, version, platform, out } = given
  if (!bundle || !version || !platform || !out) stop('collect needs --bundle, --version, --platform and --out')
  const { installers } = PLATFORMS[platform] ?? stop(`unknown platform ${platform}`)
  mkdirSync(out, { recursive: true })
  const taken = new Map()
  const app = product()
  for (const path of files(bundle)) {
    const kind = Object.keys(MADE).find((k) => path.endsWith(MADE[k]))
    if (!kind || !basename(path).startsWith(app)) continue
    const name = installerName(version, platform, kind)
    // Two for one name: one would replace the other, unnoticed.
    if (taken.has(kind)) stop(`both ${taken.get(kind)} and ${path} would be ${name}`)
    taken.set(kind, path)
    copyFileSync(path, join(out, name))
    console.log(`${basename(path)} -> ${name}`)
  }
  const missing = installers.filter((kind) => !taken.has(kind))
  if (missing.length) stop(`${bundle} holds no ${missing.join(', no ')} of ${app}: Tauri did not make every installer of ${platform}`)
} else if (action === 'server') {
  const { archive, platform, out } = given
  if (!archive || !platform || !out) stop('server needs --archive, --platform and --out')
  if (!PLATFORMS[platform]) stop(`unknown platform ${platform}`)
  if (!existsSync(`${archive}.sig`)) stop(`${archive} is not signed (no ${basename(archive)}.sig beside it)`)
  mkdirSync(out, { recursive: true })
  const entry = { signature: readFileSync(`${archive}.sig`, 'utf8').trim(), file: basename(archive) }
  const [name] = updaterNames(platform, 'archive')
  writeFileSync(join(out, `updater-server-${platform}.json`), JSON.stringify({ [name]: entry }, null, 1))
  console.log(`${basename(archive)}: signed for demido update, as ${name}`)
} else if (action === 'manifest') {
  const { in: dir, version, tag, repo } = given
  if (!dir || !version || !tag || !repo) stop('manifest needs --in, --version, --tag and --repo')
  const platforms = {}
  const missing = []
  for (const { name, updater } of downloads(version)) {
    if (!updater.length) continue
    for (const file of [name, `${name}.sig`]) if (!existsSync(join(dir, file))) missing.push(file)
    if (missing.length) continue
    const entry = { signature: readFileSync(join(dir, `${name}.sig`), 'utf8').trim(), url: `https://github.com/${repo}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(name)}` }
    for (const asked of updater) platforms[asked] = entry
  }
  if (missing.length) stop(`not in ${dir}: ${missing.join(', ')}. No ${MANIFEST} is written, so that no computer is offered half an update.`)
  writeFileSync(join(dir, MANIFEST), JSON.stringify({ version, notes: `Demido Studio ${version}`, pub_date: new Date().toISOString(), platforms }, null, 1))
  console.log(`${MANIFEST}: ${Object.keys(platforms).sort().join(', ')}`)
} else {
  stop('say collect, manifest or server')
}
