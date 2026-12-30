// `node --test scripts/`: what the release's build is given instead of what it would download by itself.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { SHERPA, download, pins, place, tauriTools } from './pinned.mjs'
import { PLATFORMS } from './release-files.mjs'

const sha256 = (text) => createHash('sha256').update(text).digest('hex')
/** A stand-in for the internet: each address's text, or how it fails. */
const from = (pages) => async (url) => {
  const page = pages[url]
  if (page instanceof Error) throw page
  return page === undefined ? new Response('no', { status: 404 }) : new Response(page)
}

test("speech's library is pinned at the version the core is built with", () => {
  const lock = readFileSync(new URL('../core/Cargo.lock', import.meta.url), 'utf8')
  const version = /name = "sherpa-onnx-sys"\nversion = "([^"]+)"/.exec(lock)?.[1]
  assert.equal(version, SHERPA.version, 'core/Cargo.lock has another sherpa-onnx-sys: read its build.rs for the archives\' names, and put their new checksums in scripts/pinned.mjs (gh api repos/k2-fsa/sherpa-onnx/releases/tags/v<version>)')
})

test('every platform has its files, from fixed releases, each with a whole checksum', () => {
  for (const platform of Object.keys(PLATFORMS)) {
    for (const half of ['core', 'desktop']) {
      const { files, env } = pins(half, platform, '/to', '/tools')
      assert.ok(half === 'desktop' ? env.TAURI_BUNDLER_TOOLS_GITHUB_MIRROR_TEMPLATE.startsWith('http://127.0.0.1:9/') : env.SHERPA_ONNX_ARCHIVE_DIR === '/to')
      if (!platform.startsWith('macos')) assert.ok(files.length, `${half} of ${platform}`)
      for (const f of files) {
        assert.match(f.sha256, /^[0-9a-f]{64}$/)
        assert.match(f.url, /^https:\/\/github\.com\/[^/]+\/[^/]+\/releases\/download\/[^/]+\/[^/]+$/)
        assert.doesNotMatch(f.url, /\/(continuous|latest|nightly)\//, 'a release that is replaced cannot be pinned')
        assert.ok(f.at || f.unzip)
      }
    }
  }
  assert.equal(new Set(Object.values(SHERPA.archives).map(([, sum]) => sum)).size, 6)
  assert.throws(() => pins('core', 'plan9-x64', '/to', '/tools'), /unknown platform/)
})

test('the tools lie where Tauri looks for them', () => {
  const { files, env } = pins('desktop', 'linux-arm64', '/to', '/tools')
  assert.deepEqual(files.map((f) => f.at), [
    '/tools/AppRun-aarch64',
    '/tools/linuxdeploy-07333c6-aarch64/linuxdeploy-07333c6-aarch64.AppImage',
    '/tools/linuxdeploy-plugin-appimage-aarch64/linuxdeploy-plugin-appimage.AppImage',
    '/tools/gstreamer-1.0/aarch64/libgsttauriasset.so',
    '/to/runtime-aarch64',
  ])
  assert.equal(env.LDAI_RUNTIME_FILE, '/to/runtime-aarch64')
  assert.equal(tauriTools({ XDG_CACHE_HOME: '/cache' }, 'linux'), '/cache/tauri')
})

test('a file is placed only when its checksum is right', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'demido-pinned-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const url = 'https://example.org/tool'
  const at = join(dir, 'deep', 'tool')
  await assert.rejects(place([{ url, sha256: sha256('the tool'), at, runs: true }], { get: from({ [url]: 'something else' }) }), /is not the file it was/)
  assert.ok(!existsSync(at))
  await place([{ url, sha256: sha256('the tool'), at, runs: true }], { get: from({ [url]: 'the tool' }) })
  assert.equal(readFileSync(at, 'utf8'), 'the tool')
  assert.ok(statSync(at).mode & 0o100, 'it can be run')
  assert.deepEqual(readdirSync(join(dir, 'deep')), ['tool'], 'nothing half done is left')
})

test('a connection that breaks is tried again, a wrong checksum is not', async () => {
  let asked = 0
  const breaks = async () => {
    asked++
    if (asked < 3) throw new Error('reset')
    return new Response('whole')
  }
  assert.equal((await download('https://example.org/a', sha256('whole'), { get: breaks, pause: 0 })).toString(), 'whole')
  assert.equal(asked, 3)
  asked = 0
  const wrong = async () => (asked++, new Response('other'))
  await assert.rejects(download('https://example.org/a', sha256('whole'), { get: wrong, pause: 0 }), /was expected/)
  assert.equal(asked, 1)
  await assert.rejects(download('https://example.org/none', sha256('x'), { get: from({}), pause: 0 }), /answered 404/)
})
