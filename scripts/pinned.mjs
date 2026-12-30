#!/usr/bin/env node
/* What a release's build would download by itself and use unchecked, fetched here first and checked against the
   checksum written below (DECISIONS R19):

     node scripts/pinned.mjs core --platform linux-x64 --to <an empty folder>
     node scripts/pinned.mjs desktop --platform linux-x64 --to <an empty folder>

   `core` is for `cargo build` of the core: speech's ready-made library, which sherpa-onnx-sys's build script takes
   from its project's release page without a checksum. `desktop` is for `tauri build`: the tools Tauri fetches to
   make an AppImage or a Windows setup, put where Tauri looks before it fetches (its tools folder; `NSIS_PATH`).

   What the next step must know is written to $GITHUB_ENV, or shown when there is none:

   - SHERPA_ONNX_ARCHIVE_DIR: the build script takes its archive from there, and stops when it is not there.
   - LDAI_RUNTIME_FILE: the first piece of every AppImage, the program that opens it. The tool that puts an AppImage
     together otherwise fetches the newest one on the day, which Tauri does not mention.
   - NSIS_PATH: the NSIS that Tauri uses, before one the computer has.
   - TAURI_BUNDLER_TOOLS_GITHUB_MIRROR_TEMPLATE: an address where nothing answers. Tauri asks there for every tool
     it does not find in place, so one that a later Tauri wants and that is not below stops the build, instead of
     coming in unchecked. When that happens: read `crates/tauri-bundler` at the new version, and add the tool.

   The checksums are the ones GitHub gives for each file (`gh api repos/<owner>/<repo>/releases/tags/<tag>`), read on
   2026-12-30; those of linuxdeploy-plugin-appimage, for which GitHub has none, were made from the files that day. */
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { appendFileSync, chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { basename, dirname, join, resolve } from 'node:path'
import { PLATFORMS, readGiven, whenStarted } from './release-files.mjs'

const GITHUB = 'https://github.com'

/** Speech's library, at the version of `sherpa-onnx-sys` in core/Cargo.lock (a test compares them). */
export const SHERPA = {
  version: '2.0.3',
  archives: {
    'linux-x64': ['linux-x64-static-lib', 'f927e695d29b8c7ea3fda97eed215204b210fd57f9faf990a93377bac098ad57'],
    'linux-arm64': ['linux-aarch64-static-lib', '11f9860fd4dc18af397a493ee9bcb88d18c6ba1b235fb3041ec1a3ef6522364b'],
    'windows-x64': ['win-x64-static-MT-Release-lib', '2dfaeacf899e8d21584caab54a55933b481b5dccbb3615e92daecc6f0618e781'],
    'windows-arm64': ['win-arm64-static-MT-Release-lib', '5496543fcb89da9cfadb7115669d55677adc35e5e823e0858de2af826e74768c'],
    'macos-arm64': ['osx-arm64-static-lib', 'c86468ad8f79b679550f0865cc1a67747f58b8cc8780623ed7d8367fd4b541a3'],
    'macos-x64': ['osx-x64-static-lib', 'aa2669f175bc3b496788308e211e1bbb792ca7ba654f79db69bf20bef1d597a0'],
  },
}

/** Tauri's own names for the two processors, and each Linux tool's checksum for them. */
const LINUX_TOOLS = {
  x86_64: {
    apprun: 'f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f',
    linuxdeploy: '36a2d7e274d12e1050d0e9ecfe11d339ed54720b2bec464c286d53f8b07f5c62',
    plugin: '992d502a248e14ab185448ddf6f6e7d25558cb84d4623c354c3af350c25fccb3',
    runtime: '2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d',
    gstreamer: '7e94585bd146e20022df4fee574f10967840bae9ded3b5099a13b182cdb0d2f8',
  },
  aarch64: {
    apprun: '072f17c0895a85c490282fe5395c5007e5fc75da727e553b3b8fb680feb11578',
    linuxdeploy: '556ab80baa98e600aa80f0dcedfb70bca0e1ce7e9f147fb345be3fcc3e91b2b1',
    plugin: '83c292149274965a865dcd44c135cfca8ba28c6b7de3eb628d4b8b5f248af17c',
    runtime: '00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444',
    gstreamer: '7b80b57e5bcb8b806fd620ca879d52ccdd9a4d65a196918ad9b0ea8feffb8e5a',
  },
}
const NSIS = { version: '3.13', sha256: 'ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8' }
const NSIS_UTILS = { version: '0.6.1', sha256: '83aede92017ac290a7f2bd606b01950cab2c0e88093d5f2dc9d2ae83bd94db96' }

/** Where Tauri keeps its tools (`tools_directory` in tauri-bundler): the system's folder for caches, then `tauri`. */
export function tauriTools(env = process.env, system = process.platform) {
  if (system === 'win32') return join(env.LOCALAPPDATA, 'tauri')
  if (system === 'darwin') return join(homedir(), 'Library', 'Caches', 'tauri')
  return join(env.XDG_CACHE_HOME || join(homedir(), '.cache'), 'tauri')
}

/** What to fetch for one half of the build, and what the next step is told. Each file: `url`, `sha256`, and `at`
    (where it lies, `runs` when it is a program) or `unzip` (the folder its content goes to). */
export function pins(half, platform, to, tools) {
  if (!PLATFORMS[platform]) throw new Error(`unknown platform ${platform}`)
  if (half === 'core') {
    const [what, sha256] = SHERPA.archives[platform]
    const name = `sherpa-onnx-v${SHERPA.version}-${what}.tar.bz2`
    return { files: [{ url: `${GITHUB}/k2-fsa/sherpa-onnx/releases/download/v${SHERPA.version}/${name}`, sha256, at: join(to, name) }], env: { SHERPA_ONNX_ARCHIVE_DIR: to } }
  }
  if (half !== 'desktop') throw new Error('say core or desktop')
  const env = { TAURI_BUNDLER_TOOLS_GITHUB_MIRROR_TEMPLATE: 'http://127.0.0.1:9/not-pinned/<owner>/<repo>/<version>/<asset>' }
  if (platform.startsWith('linux')) {
    const arch = platform === 'linux-x64' ? 'x86_64' : 'aarch64'
    const sums = LINUX_TOOLS[arch]
    const runtime = join(to, `runtime-${arch}`)
    return {
      files: [
        { url: `${GITHUB}/tauri-apps/binary-releases/releases/download/apprun-old/AppRun-${arch}`, sha256: sums.apprun, at: join(tools, `AppRun-${arch}`), runs: true },
        { url: `${GITHUB}/tauri-apps/binary-releases/releases/download/linuxdeploy-07333c6/linuxdeploy-${arch}.AppImage`, sha256: sums.linuxdeploy, at: join(tools, `linuxdeploy-07333c6-${arch}`, `linuxdeploy-07333c6-${arch}.AppImage`), runs: true },
        // Tauri takes this one from a release that is replaced with every change ("continuous"), which no checksum
        // can hold. This is the project's newest release that stays as it is.
        { url: `${GITHUB}/linuxdeploy/linuxdeploy-plugin-appimage/releases/download/1-alpha-20250213-1/linuxdeploy-plugin-appimage-${arch}.AppImage`, sha256: sums.plugin, at: join(tools, `linuxdeploy-plugin-appimage-${arch}`, 'linuxdeploy-plugin-appimage.AppImage'), runs: true },
        { url: `${GITHUB}/tauri-apps/tauri-gstreamer-plugin/releases/download/gst-plugin-tauri-v0.0.2/libgsttauriasset-${arch}.so`, sha256: sums.gstreamer, at: join(tools, 'gstreamer-1.0', arch, 'libgsttauriasset.so') },
        { url: `${GITHUB}/AppImage/type2-runtime/releases/download/20251108/runtime-${arch}`, sha256: sums.runtime, at: runtime },
      ],
      env: { ...env, LDAI_RUNTIME_FILE: runtime },
    }
  }
  if (platform.startsWith('windows')) {
    return {
      files: [
        { url: `${GITHUB}/tauri-apps/binary-releases/releases/download/nsis-${NSIS.version}/nsis-${NSIS.version}.zip`, sha256: NSIS.sha256, unzip: to },
        { url: `${GITHUB}/tauri-apps/nsis-tauri-utils/releases/download/nsis_tauri_utils-v${NSIS_UTILS.version}/nsis_tauri_utils.zip`, sha256: NSIS_UTILS.sha256, unzip: join(tools, 'NSIS-plugins', `nsis_tauri_utils-${NSIS_UTILS.version}`) },
      ],
      env: { ...env, NSIS_PATH: join(to, `nsis-${NSIS.version}`) },
    }
  }
  // A .app and a .dmg are made with macOS's own tools: nothing to fetch, and the door stays shut all the same.
  return { files: [], env }
}

/** The content of a .zip. Windows's own tar reads one; the tar that comes with Git there, first in a workflow's
    path, does not. */
function unzip(file, to) {
  const [program, words] = process.platform === 'win32' ? [join(process.env.SystemRoot, 'System32', 'tar.exe'), ['-xf', file, '-C', to]] : ['unzip', ['-q', '-o', file, '-d', to]]
  const run = spawnSync(program, words, { encoding: 'utf8' })
  if (run.error || run.status !== 0) throw new Error(`${basename(file)} could not be unpacked: ${run.error?.message ?? run.stderr.trim()}`)
}

const wait = (ms) => new Promise((done) => setTimeout(done, ms))

/** One file, whole and with the right checksum, or an error that says which of the two it was. A connection that
    breaks is tried again; a wrong checksum is not: the same file would come. */
export async function download(url, sum, { algorithm = 'sha256', encoding = 'hex', get = fetch, pause = 3000 } = {}) {
  let bytes
  for (let attempt = 1; ; attempt++) {
    try {
      const answer = await get(url)
      if (!answer.ok) throw new Error(`the server answered ${answer.status}`)
      bytes = Buffer.from(await answer.arrayBuffer())
      break
    } catch (e) {
      if (attempt === 4) throw new Error(`${url} could not be fetched: ${e.cause?.message ?? e.message}`)
      await wait(pause * attempt)
    }
  }
  const is = createHash(algorithm).update(bytes).digest(encoding)
  if (is !== sum) throw new Error(`${url} is not the file it was: its ${algorithm} is ${is}, and ${sum} was expected. Nothing of it was used.`)
  return bytes
}

/** Fetches, checks and places. Nothing unchecked is ever in a place where the build would look. */
export async function place(files, options) {
  for (const { url, sha256, at, runs, unzip: folder } of files) {
    const bytes = await download(url, sha256, options)
    const parent = folder ?? dirname(at)
    mkdirSync(parent, { recursive: true })
    const half = mkdtempSync(join(parent, '.checked-'))
    try {
      const file = join(half, basename(at ?? new URL(url).pathname))
      writeFileSync(file, bytes)
      if (runs) chmodSync(file, 0o755)
      if (folder) unzip(file, folder)
      else renameSync(file, at)
    } finally {
      rmSync(half, { recursive: true, force: true })
    }
    console.log(`checked: ${url}`)
  }
}

async function main([half, ...rest]) {
  const { platform, to } = readGiven(rest)
  if (!half || typeof platform !== 'string' || typeof to !== 'string') throw new Error('say core or desktop, with --platform and --to')
  const folder = resolve(to)
  if (existsSync(folder) && readdirSync(folder).length) throw new Error(`${folder} is not empty: what is in it was not checked`)
  mkdirSync(folder, { recursive: true })
  const { files, env } = pins(half, platform, folder, tauriTools())
  await place(files)
  const lines = Object.entries(env).map(([name, value]) => `${name}=${value}\n`).join('')
  if (process.env.GITHUB_ENV) appendFileSync(process.env.GITHUB_ENV, lines)
  else process.stdout.write(lines)
}

whenStarted(import.meta.url, 'pinned', main)
