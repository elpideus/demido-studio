// `node --test scripts/`: the release's signatures. Keys and signatures are made here, as minisign and Tauri's signer
// make them; one sample was made by Tauri's own signer, once, with a key that was thrown away.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { check, checkKey, fetchSigner, locked, missing, publicHalf, signRelease } from './signing.mjs'
import { newKey } from './minisign.mjs'
import { downloads } from './release-files.mjs'

const made = []
after(() => made.forEach((dir) => rmSync(dir, { recursive: true, force: true })))
function folder() {
  made.push(mkdtempSync(join(tmpdir(), 'demido-signing-test-')))
  return made.at(-1)
}

const SAMPLE = {
  text: "Signed once by Tauri's own signer, for the tests of scripts/signing.mjs.\n",
  public: 'dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDI2NTkxRjE3MjI4QzFCNTAKUldSUUc0d2lGeDlaSmordHVGY1V6Tk9uOTBTUUk5Um92ZTYzNVBpL2Q0aFdBcU1vWGVMUVRkOWIK',
  other: 'dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDJGODI2QkI0NjAyMDUxQTAKUldTZ1VTQmd0R3VDTC9xRkJFczhBMDEweXZYaTRhRjcrQm9XRVF6ZGdMYnc1bi9lT09ZeTZkQTUK',
  signature: 'dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSUUc0d2lGeDlaSnBhR1FET0NpbSswaWowVGlvZmNlY1o3RDhPSGY4VjJVMGVmRlVTUk1mMHFFVnN2SmNQQ204KytWd3FYNUFvY3VuTEV4dDVwSVp5L2V2ajdpUUdEM3cwPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4NTg5ODI3CWZpbGU6c2FtcGxlLnR4dAl2ZXJzaW9uOjEuMi4zCk01WnZDWktzbStLYkFGZVY5RVBxMVFyY2hnQjNvQkFPQUMyTnlsU29tQmxhUW9qMWdUU3lPUThVQktiTWJGN0h0WnBnMnlvaTJVRDFVemJUU3A5d0JnPT0K',
}

/** A key of this test's, as Tauri's signer would write what it makes. */
function key() {
  const { public: line, sign } = newKey()
  const base64 = (text) => Buffer.from(text).toString('base64')
  return { public: base64(`untrusted comment: minisign public key\n${line}\n`), sign: (bytes, comment) => base64(sign(bytes, comment)) }
}

test("what Tauri's signer wrote is checked as its updater checks it", () => {
  const half = publicHalf(SAMPLE.public)
  check(Buffer.from(SAMPLE.text), SAMPLE.signature, half, '1.2.3')
  assert.throws(() => check(Buffer.from(`${SAMPLE.text}.`), SAMPLE.signature, half, '1.2.3'), /not the signature of this file/)
  assert.throws(() => check(Buffer.from(SAMPLE.text), SAMPLE.signature, half, '1.2.4'), /for version 1\.2\.3, not 1\.2\.4/)
  assert.throws(() => check(Buffer.from(SAMPLE.text), SAMPLE.signature, publicHalf(SAMPLE.other), '1.2.3'), /another key/)
  assert.throws(() => check(Buffer.from(SAMPLE.text), 'bm90IG9uZQ==', half, '1.2.3'), /not a signature/)
})

test('the version in a signature cannot be changed afterwards', () => {
  const k = key()
  const file = Buffer.from('an installer')
  const signature = k.sign(file, 'timestamp:1\tfile:a\tversion:1.0.0')
  check(file, signature, publicHalf(k.public), '1.0.0')
  const later = Buffer.from(Buffer.from(signature, 'base64').toString().replace('version:1.0.0', 'version:9.0.0')).toString('base64')
  assert.throws(() => check(file, later, publicHalf(k.public), '9.0.0'), /comment was changed/)
  assert.throws(() => check(file, k.sign(file, 'timestamp:1\tfile:a'), publicHalf(k.public), '1.0.0'), /version \(none\)/)
})

test('what is not a public half is said to be none', () => {
  for (const text of ['', 'RWSgUSBgtGuCL', Buffer.from(SAMPLE.public, 'base64').toString(), SAMPLE.signature]) assert.throws(() => publicHalf(text), /not the public half/)
})

test('what of the key is missing is said, each with where it is set', () => {
  assert.equal(missing({}).length, 3)
  assert.equal(missing({ DEMIDO_UPDATE_KEY: 'a', TAURI_SIGNING_PRIVATE_KEY: 'b', TAURI_SIGNING_PRIVATE_KEY_PASSWORD: 'c' }).length, 0)
  const [only, ...more] = missing({ DEMIDO_UPDATE_KEY: 'a', TAURI_SIGNING_PRIVATE_KEY: 'b', TAURI_SIGNING_PRIVATE_KEY_PASSWORD: ' ' })
  assert.match(only, /TAURI_SIGNING_PRIVATE_KEY_PASSWORD.*Environments, release/)
  assert.deepEqual(more, [])
})

/** A stand-in for Tauri's signer, which signs with this key. */
const signer = (k) => ({ sign: (file, version) => writeFileSync(`${file}.sig`, k.sign(readFileSync(file), `timestamp:1\tfile:x\tversion:${version}`)) })
const env = (k) => ({ DEMIDO_UPDATE_KEY: k.public, TAURI_SIGNING_PRIVATE_KEY: 'private', TAURI_SIGNING_PRIVATE_KEY_PASSWORD: 'word' })

test('a whole key passes, and each way of being broken is told apart, before anything is built', async () => {
  const [mine, other] = [key(), key()]
  await checkKey(env(mine), folder(), async () => signer(mine))
  await assert.rejects(checkKey(env(mine), folder(), async () => signer(other)), /before anything was built: the two halves are not one key/)
  // Pasted with the line's end, as an editor or a terminal gives it.
  const pasted = { DEMIDO_UPDATE_KEY: `${mine.public}\n`, TAURI_SIGNING_PRIVATE_KEY: 'private\n', TAURI_SIGNING_PRIVATE_KEY_PASSWORD: ' word \r\n' }
  await checkKey(pasted, folder(), async () => ({
    sign(file, version, k) {
      assert.deepEqual([k.private, k.password], ['private', ' word '], 'a space may be part of a password, a line end is not')
      signer(mine).sign(file, version)
    },
  }))
  const says = (text) => async () => ({ sign: () => { throw new Error(text) } })
  await assert.rejects(checkKey(env(mine), folder(), says('the signer said: Wrong password for that key')), /TAURI_SIGNING_PRIVATE_KEY_PASSWORD does not open/)
  await assert.rejects(checkKey(env(mine), folder(), async () => ({ sign() {} })), /wrote no signature/)
  await assert.rejects(checkKey({ ...env(mine), DEMIDO_UPDATE_KEY: 'mine' }, folder(), async () => signer(mine)), /not the public half/)
  const never = async () => assert.fail('the signer is not even fetched')
  await assert.rejects(checkKey({ ...env(mine), TAURI_SIGNING_PRIVATE_KEY: '' }, folder(), never), /Missing: the private half: the secret TAURI_SIGNING_PRIVATE_KEY /)
})

test('every file an updater can install is signed, and none when one is missing', () => {
  const [dir, k] = [folder(), key()]
  const files = downloads('0.1.0')
  for (const f of files.slice(1)) writeFileSync(join(dir, f.name), f.name)
  assert.throws(() => signRelease(dir, '0.1.0', { public: k.public }, signer(k)), /nothing was signed: demido-studio-0\.1\.0-linux-x64\.tar\.gz/)
  assert.ok(!files.some((f) => existsSync(join(dir, `${f.name}.sig`))))
  writeFileSync(join(dir, files[0].name), 'the server')
  assert.equal(signRelease(dir, '0.1.0', { public: k.public }, signer(k)), 16)
  assert.deepEqual(files.filter((f) => !existsSync(join(dir, `${f.name}.sig`))).map((f) => f.kind), ['dmg', 'dmg'])
  assert.throws(() => signRelease(dir, '0.1.0', { public: key().public }, signer(k)), /linux-x64\.tar\.gz: it was made with another key/)
})

test('the signer is the one in pnpm-lock.yaml, or none', async () => {
  const lock = readFileSync(new URL('../pnpm-lock.yaml', import.meta.url), 'utf8')
  const [cli, native] = ['@tauri-apps/cli', '@tauri-apps/cli-linux-x64-gnu'].map((name) => locked(lock, name))
  assert.equal(cli.version, native.version)
  for (const { sha512 } of [cli, native]) assert.equal(Buffer.from(sha512, 'base64').length, 64)
  assert.throws(() => locked(lock, '@tauri-apps/nothing'), /no versions/)
  if (process.platform !== 'linux' || process.arch !== 'x64') return
  const dir = folder()
  await assert.rejects(fetchSigner(dir, { get: async () => new Response('another archive') }), /is not the file it was/)
  assert.ok(!existsSync(join(dir, 'node_modules')))
})
