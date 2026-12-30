// `node --test scripts/`: what the release workflow takes from Tauri's bundle folder, and what it announces.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { downloads } from './release-files.mjs'

const script = fileURLToPath(new URL('./desktop-installers.mjs', import.meta.url))

const made = []
after(() => made.forEach((dir) => rmSync(dir, { recursive: true, force: true })))
function bundle(files) {
  const dir = mkdtempSync(join(tmpdir(), 'demido-bundle-'))
  made.push(dir)
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(join(dir, path, '..'), { recursive: true })
    writeFileSync(join(dir, path), text)
  }
  return dir
}

test('only the app is collected, not the tools Tauri left beside it', () => {
  // The names a Linux build's bundle folder had in the third release rehearsal (2026-12-21).
  const dir = bundle({
    'appimage/Demido Studio_0.1.0_amd64.AppImage': 'the app',
    'appimage/linuxdeploy-07333c6-x86_64.AppImage': 'a tool',
    'appimage/linuxdeploy-plugin-appimage.AppImage': 'a tool',
    'appimage/Demido Studio.AppDir/usr/bin/inner.AppImage': 'part of the app',
    'deb/Demido Studio_0.1.0_amd64.deb': 'the deb',
    'rpm/Demido Studio-0.1.0-1.x86_64.rpm': 'the rpm',
  })
  const out = join(dir, 'out')
  execFileSync('node', [script, 'collect', '--bundle', dir, '--version', '0.1.0', '--platform', 'linux-x64', '--out', out], { stdio: 'pipe' })
  assert.deepEqual(readdirSync(out).sort(), ['demido-studio-desktop-0.1.0-linux-x64.AppImage', 'demido-studio-desktop-0.1.0-linux-x64.deb', 'demido-studio-desktop-0.1.0-linux-x64.rpm'])
  assert.equal(readFileSync(join(out, 'demido-studio-desktop-0.1.0-linux-x64.AppImage'), 'utf8'), 'the app')
})

test('two installers for one name stop the collect', () => {
  const dir = bundle({ 'dmg/Demido Studio_0.1.0_aarch64.dmg': 'one', 'macos/Demido Studio_0.1.0_aarch64.dmg': 'two' })
  const run = spawnSync('node', [script, 'collect', '--bundle', dir, '--version', '0.1.0', '--platform', 'macos-arm64', '--out', join(dir, 'out')], { encoding: 'utf8' })
  assert.notEqual(run.status, 0)
  assert.match(run.stderr, /would be demido-studio-desktop-0\.1\.0-macos-arm64\.dmg/)
})

test('an installer that Tauri did not make stops the collect', () => {
  const dir = bundle({ 'deb/Demido Studio_0.1.0_amd64.deb': 'the deb', 'rpm/Demido Studio-0.1.0-1.x86_64.rpm': 'the rpm' })
  const run = spawnSync('node', [script, 'collect', '--bundle', dir, '--version', '0.1.0', '--platform', 'linux-x64', '--out', join(dir, 'out')], { encoding: 'utf8' })
  assert.notEqual(run.status, 0)
  assert.match(run.stderr, /no AppImage/)
})

/** Every file of a release, signed. */
function release(version) {
  return bundle(Object.fromEntries(downloads(version).flatMap((f) => [[f.name, 'a file'], ...(f.updater.length ? [[`${f.name}.sig`, `signature of ${f.name}\n`]] : [])])))
}
const manifest = (dir, version) => spawnSync('node', [script, 'manifest', '--in', dir, '--version', version, '--tag', `v${version}`, '--repo', 'owner/name'], { encoding: 'utf8' })

test('latest.json names every file as the updaters ask for it', () => {
  const dir = release('0.1.0-beta.1')
  const run = manifest(dir, '0.1.0-beta.1')
  assert.equal(run.status, 0, run.stderr)
  const said = JSON.parse(readFileSync(join(dir, 'latest.json'), 'utf8'))
  assert.equal(said.version, '0.1.0-beta.1')
  assert.ok(!Number.isNaN(Date.parse(said.pub_date)))
  // tauri-plugin-updater 2.14.1 asks for `<os>-<arch>-<installer>`, then `<os>-<arch>`; the core for `server-<os>-<arch>`.
  const linux = ['x86_64', 'aarch64'].flatMap((a) => [`linux-${a}`, `linux-${a}-appimage`, `linux-${a}-deb`, `linux-${a}-rpm`, `server-linux-${a}`])
  const windows = ['x86_64', 'aarch64'].flatMap((a) => [`windows-${a}`, `windows-${a}-nsis`, `server-windows-${a}`])
  const macos = ['x86_64', 'aarch64'].flatMap((a) => [`darwin-${a}`, `darwin-${a}-app`, `server-darwin-${a}`])
  assert.deepEqual(Object.keys(said.platforms).sort(), [...linux, ...windows, ...macos].sort())
  const file = (name) => ({ signature: `signature of ${name}`, url: `https://github.com/owner/name/releases/download/v0.1.0-beta.1/${name}` })
  assert.deepEqual(said.platforms['linux-x86_64'], file('demido-studio-desktop-0.1.0-beta.1-linux-x64.AppImage'))
  assert.deepEqual(said.platforms['linux-aarch64-deb'], file('demido-studio-desktop-0.1.0-beta.1-linux-arm64.deb'))
  assert.deepEqual(said.platforms['darwin-aarch64'], file('demido-studio-desktop-0.1.0-beta.1-macos-arm64.app.tar.gz'))
  assert.deepEqual(said.platforms['server-windows-x86_64'], file('demido-studio-0.1.0-beta.1-windows-x64.zip'))
})

test('the machine that signs has the scripts and nothing else of the repository', () => {
  const dir = release('0.1.0')
  const alone = mkdtempSync(join(tmpdir(), 'demido-scripts-'))
  made.push(alone)
  cpSync(fileURLToPath(new URL('.', import.meta.url)), join(alone, 'scripts'), { recursive: true })
  const run = spawnSync('node', [join(alone, 'scripts/desktop-installers.mjs'), 'manifest', '--in', dir, '--version', '0.1.0', '--tag', 'v0.1.0', '--repo', 'owner/name'], { encoding: 'utf8' })
  assert.equal(run.status, 0, run.stderr)
  writeFileSync(join(dir, 'SHA256SUMS.txt'), '')
  const whole = spawnSync('node', [join(alone, 'scripts/release-page.mjs'), 'whole', '--in', dir, '--version', '0.1.0'], { encoding: 'utf8' })
  assert.doesNotMatch(whole.stderr, /ENOENT|MODULE_NOT_FOUND/)
})

test('half an announcement is none', () => {
  const dir = release('0.1.0')
  rmSync(join(dir, 'demido-studio-desktop-0.1.0-macos-x64.app.tar.gz.sig'))
  const run = manifest(dir, '0.1.0')
  assert.notEqual(run.status, 0)
  assert.match(run.stderr, /macos-x64\.app\.tar\.gz\.sig/)
  assert.ok(!readdirSync(dir).includes('latest.json'))
})

test("the trial of demido update still gets its piece (core/dev/server-update-trial.sh)", () => {
  const dir = bundle({ 'a.tar.gz': 'x', 'a.tar.gz.sig': 'signed\n' })
  execFileSync('node', [script, 'server', '--archive', join(dir, 'a.tar.gz'), '--platform', 'linux-x64', '--out', dir], { stdio: 'pipe' })
  assert.deepEqual(JSON.parse(readFileSync(join(dir, 'updater-server-linux-x64.json'), 'utf8')), { 'server-linux-x86_64': { signature: 'signed', file: 'a.tar.gz' } })
})
