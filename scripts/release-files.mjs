/* What a release holds: every file, for every platform, by name. The release's scripts all ask here
   (desktop-installers, signing, release-page, try-download), so that none of them can forget one.

   `updater` is how the programs that update themselves ask for a file in `latest.json`:
   - the desktop app's updater (tauri-plugin-updater) looks for `<os>-<arch>-<how it was installed>`, then for
     `<os>-<arch>`, which therefore names each system's usual installer;
   - `demido update` looks for `server-<os>-<arch>` (DECISIONS F21).
   A file with none (the .dmg, which a person opens by hand) is not signed: nothing would read its signature. */

import { realpathSync } from 'node:fs'
import { pathToFileURL } from 'node:url'

/** Each platform: what Tauri's updater calls it, and the installers of the desktop app made there. */
const LINUX = ['deb', 'rpm', 'AppImage']
export const PLATFORMS = {
  'linux-x64': { target: 'linux-x86_64', installers: LINUX },
  'linux-arm64': { target: 'linux-aarch64', installers: LINUX },
  'windows-x64': { target: 'windows-x86_64', installers: ['setup.exe'] },
  'windows-arm64': { target: 'windows-aarch64', installers: ['setup.exe'] },
  'macos-arm64': { target: 'darwin-aarch64', installers: ['dmg', 'app.tar.gz'] },
  'macos-x64': { target: 'darwin-x86_64', installers: ['dmg', 'app.tar.gz'] },
}

/** How the updater names each kind of installer; `usual` ones also stand for the whole system. */
const UPDATER = {
  deb: { name: 'deb' },
  rpm: { name: 'rpm' },
  AppImage: { name: 'appimage', usual: true },
  'setup.exe': { name: 'nsis', usual: true },
  'app.tar.gz': { name: 'app', usual: true },
}

/** The files made beside them, once all are there. */
export const MANIFEST = 'latest.json'
export const CHECKSUMS = 'SHA256SUMS.txt'

export const isVersion = (v) => /^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(v)

/** The server's archive for one platform. */
export const archiveName = (version, platform) => `demido-studio-${version}-${platform}.${platform.startsWith('windows') ? 'zip' : 'tar.gz'}`
/** The desktop app's installer of one kind for one platform. */
export const installerName = (version, platform, kind) => `demido-studio-desktop-${version}-${platform}.${kind}`

/** What the updater asks for an installer by, on one platform. */
export function updaterNames(platform, kind) {
  const { target } = PLATFORMS[platform]
  if (kind === 'archive') return [`server-${target}`]
  const asked = UPDATER[kind]
  if (!asked) return []
  return asked.usual ? [`${target}-${asked.name}`, target] : [`${target}-${asked.name}`]
}

/** Every file a person can download, as `{ name, platform, kind, updater }`; of one platform when it is given. */
export function downloads(version, only) {
  if (only && !PLATFORMS[only]) throw new Error(`unknown platform ${only}`)
  return Object.keys(PLATFORMS)
    .filter((p) => !only || p === only)
    .flatMap((platform) => [
      { name: archiveName(version, platform), platform, kind: 'archive', updater: updaterNames(platform, 'archive') },
      ...PLATFORMS[platform].installers.map((kind) => ({ name: installerName(version, platform, kind), platform, kind, updater: updaterNames(platform, kind) })),
    ])
}

/** Everything the release's page must hold, by name, once it is signed. */
export function wholeRelease(version) {
  const files = downloads(version)
  return [...files.map((f) => f.name), ...files.filter((f) => f.updater.length).map((f) => `${f.name}.sig`), CHECKSUMS, MANIFEST].sort()
}

/** The words after a script's action, as `{ name: value }`; a name without a value is `true`. */
export function readGiven(words) {
  const given = {}
  for (let i = 0; i < words.length; i++) {
    if (!words[i].startsWith('--')) throw new Error(`"${words[i]}" was not expected: every value comes after its --name`)
    const name = words[i].slice(2)
    const next = words[i + 1]
    if (next === undefined || next.startsWith('--')) given[name] = true
    else {
      given[name] = next
      i++
    }
  }
  return given
}

/** Runs a script's `main` when it was started by name, and not when a test or another script imports it. What goes
    wrong is said in one line, and the script ends as failed. */
export function whenStarted(url, name, main) {
  if (!process.argv[1] || pathToFileURL(realpathSync(process.argv[1])).href !== url) return
  Promise.resolve()
    .then(() => main(process.argv.slice(2)))
    .catch((e) => {
      // GitHub shows a line that starts with ::error:: at the top of the run, and wants its line breaks as %0A.
      console.error(process.env.GITHUB_ACTIONS ? `::error::${name}: ${e.message.replaceAll('%', '%25').replace(/\r?\n/g, '%0A')}` : `${name}: ${e.message}`)
      process.exit(1)
    })
}
