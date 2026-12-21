// `node --test scripts/`: what the release workflow's collect step takes from Tauri's bundle folder.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const script = fileURLToPath(new URL('./desktop-installers.mjs', import.meta.url))

function bundle(files) {
  const dir = mkdtempSync(join(tmpdir(), 'demido-bundle-'))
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
