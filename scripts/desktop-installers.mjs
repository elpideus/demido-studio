#!/usr/bin/env node
/* The desktop app's installers, as the release workflow handles them (DECISIONS F9 to F13).

     node scripts/desktop-installers.mjs collect --bundle <tauri's bundle folder> --version 0.1.0 --platform linux-x64 --out installers
     node scripts/desktop-installers.mjs server --archive release/demido-studio-0.1.0-linux-x64.tar.gz --platform linux-x64 --out installers
     node scripts/desktop-installers.mjs manifest --in release --version 0.1.0 --tag v0.1.0 --repo owner/name

   `collect` copies what Tauri's bundler made into one folder, each named for the version and the platform
   (demido-studio-desktop-0.1.0-linux-x64.deb, …), with its updater signature beside it when the build was
   signed (`.sig`), and writes `updater-<platform>.json`: for each signed installer, the name the updater looks
   for it by (`linux-x86_64-deb`, `windows-x86_64-nsis`, `darwin-aarch64-app`, and `<os>-<arch>` for the
   usual one), its signature and its file.

   `server` does the same for the server's own package (DECISIONS F21), once Tauri's signer signed it with the same
   key (`<archive>.sig`): `updater-server-<platform>.json`, naming it `server-<os>-<arch>`, which `demido update`
   looks for and the desktop app's updater does not.

   `manifest` puts the platforms' `updater-*.json` together into `latest.json`, the file the desktop app reads
   from the newest release (`releases/latest/download/latest.json`), with each file's address in the release,
   and removes the pieces. With no signed installer it writes nothing: an unsigned release offers no update. */
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'

const [, , action, ...rest] = process.argv
const given = {}
for (let i = 0; i < rest.length; i += 2) given[rest[i].replace(/^--/, '')] = rest[i + 1]
const stop = (why) => { console.error(`desktop-installers: ${why}`); process.exit(1) }

/** What each kind of file is called here, and how the updater names it. `updater` is null for what it cannot install. */
const KINDS = [
  { match: (n) => n.endsWith('.deb'), ext: 'deb', updater: 'deb' },
  { match: (n) => n.endsWith('.rpm'), ext: 'rpm', updater: 'rpm' },
  { match: (n) => n.endsWith('.AppImage'), ext: 'AppImage', updater: 'appimage', usual: true },
  { match: (n) => n.endsWith('-setup.exe'), ext: 'setup.exe', updater: 'nsis', usual: true },
  { match: (n) => n.endsWith('.app.tar.gz'), ext: 'app.tar.gz', updater: 'app', usual: true },
  { match: (n) => n.endsWith('.dmg'), ext: 'dmg', updater: null },
]
/** What Tauri names what it makes after: the app's product name. Its bundle folder holds the tools it used too
    (`linuxdeploy-x86_64.AppImage` and `linuxdeploy-plugin-appimage.AppImage` beside the app's AppImage), which once
    took the app's place in a rehearsal: only files named after the app are installers. */
const PRODUCT = JSON.parse(readFileSync(new URL('../apps/desktop/src-tauri/tauri.conf.json', import.meta.url), 'utf8')).productName
/** The updater's `<os>-<arch>` for each of the release's platforms. */
const TARGETS = { 'linux-x64': 'linux-x86_64', 'linux-arm64': 'linux-aarch64', 'windows-x64': 'windows-x86_64', 'windows-arm64': 'windows-aarch64', 'macos-arm64': 'darwin-aarch64', 'macos-x64': 'darwin-x86_64' }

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
  const target = TARGETS[platform] ?? stop(`unknown platform ${platform}`)
  mkdirSync(out, { recursive: true })
  const updater = {}
  let made = 0
  const taken = new Map()
  for (const path of files(bundle)) {
    const kind = KINDS.find((k) => k.match(basename(path)))
    if (!kind || !basename(path).startsWith(PRODUCT)) continue
    const name = `demido-studio-desktop-${version}-${platform}.${kind.ext}`
    // Two for one name: one would replace the other, unnoticed.
    if (taken.has(name)) stop(`both ${taken.get(name)} and ${path} would be ${name}`)
    taken.set(name, path)
    copyFileSync(path, join(out, name))
    made++
    console.log(`${basename(path)} -> ${name}`)
    if (kind.updater && existsSync(`${path}.sig`)) {
      copyFileSync(`${path}.sig`, join(out, `${name}.sig`))
      const entry = { signature: readFileSync(`${path}.sig`, 'utf8').trim(), file: name }
      updater[`${target}-${kind.updater}`] = entry
      if (kind.usual) updater[target] = entry
    }
  }
  if (!made) stop(`no installer in ${bundle}`)
  if (Object.keys(updater).length) writeFileSync(join(out, `updater-${platform}.json`), JSON.stringify(updater, null, 1))
  console.log(Object.keys(updater).length ? `signed for the updater: ${Object.keys(updater).join(', ')}` : 'not signed for the updater (no signing key was given)')
} else if (action === 'server') {
  const { archive, platform, out } = given
  if (!archive || !platform || !out) stop('server needs --archive, --platform and --out')
  const target = TARGETS[platform] ?? stop(`unknown platform ${platform}`)
  if (!existsSync(`${archive}.sig`)) stop(`${archive} is not signed (no ${basename(archive)}.sig beside it)`)
  mkdirSync(out, { recursive: true })
  const entry = { signature: readFileSync(`${archive}.sig`, 'utf8').trim(), file: basename(archive) }
  writeFileSync(join(out, `updater-server-${platform}.json`), JSON.stringify({ [`server-${target}`]: entry }, null, 1))
  console.log(`${basename(archive)}: signed for demido update, as server-${target}`)
} else if (action === 'manifest') {
  const { in: dir, version, tag, repo } = given
  if (!dir || !version || !tag || !repo) stop('manifest needs --in, --version, --tag and --repo')
  const pieces = readdirSync(dir).filter((n) => /^updater-.+\.json$/.test(n))
  const platforms = {}
  for (const piece of pieces) {
    for (const [target, entry] of Object.entries(JSON.parse(readFileSync(join(dir, piece), 'utf8')))) {
      platforms[target] = { signature: entry.signature, url: `https://github.com/${repo}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(entry.file)}` }
    }
    rmSync(join(dir, piece))
  }
  if (!Object.keys(platforms).length) {
    console.log('No installer was signed for the updater: no latest.json, and this release offers no update.')
    process.exit(0)
  }
  writeFileSync(join(dir, 'latest.json'), JSON.stringify({ version, notes: `Demido Studio ${version}`, pub_date: new Date().toISOString(), platforms }, null, 1))
  console.log(`latest.json: ${Object.keys(platforms).sort().join(', ')}`)
} else {
  stop('say collect, server or manifest')
}
