#!/usr/bin/env node
/* The release's signatures, by which the desktop app and `demido update` know that an update is the project's
   (DECISIONS F11, F21, R17 and R18):

     node scripts/signing.mjs check
     node scripts/signing.mjs sign --in release --version 0.1.0
     node scripts/signing.mjs sign --in release --version 0.1.0 --throw-away-key

   `check` stops with a sentence when a half of the key or its password is missing, and otherwise signs a small file
   and checks it with the public half: two halves that do not belong together would make a release that every
   installed Demido refuses. A release does this before anything is built.

   `sign` signs every file that an updater can install (scripts/release-files.mjs), as `<file>.sig`, with the version
   in the signature, and checks each one as the updaters do. With `--throw-away-key` it makes a key of its own first
   and forgets it afterwards: the rehearsal's way of trying all of it without the project's key.

   They read the environment: DEMIDO_UPDATE_KEY (the public half), TAURI_SIGNING_PRIVATE_KEY and
   TAURI_SIGNING_PRIVATE_KEY_PASSWORD.

   The signer is Tauri's own (`tauri signer sign`), so that what is written is what its updater reads. It is taken
   from npm as two archives, checked against pnpm-lock.yaml and only unpacked: no package manager, no install
   scripts, nothing else in the room with the key. */
import { spawnSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { check as checkSignature, publicKey } from './minisign.mjs'
import { download } from './pinned.mjs'
import { downloads, isVersion, readGiven, whenStarted } from './release-files.mjs'

// ───────── checking a signature, as the updaters do ─────────

/** The public half, as `tauri signer generate` writes it: base64 of minisign's two lines. */
export function publicHalf(text) {
  const half = publicKey(Buffer.from(text.trim(), 'base64').toString('utf8').split('\n')[1])
  if (!half) throw new Error('DEMIDO_UPDATE_KEY is not the public half of an update key. It is the one line in the .pub file that `tauri signer generate` wrote.')
  return half
}

/** Checks a file against its signature as Tauri writes it (base64 of minisign's text), and the version signed with it: the
    same things that Tauri's updater and `demido update` check. */
export function check(bytes, signature, half, version) {
  const comment = checkSignature(bytes, Buffer.from(signature.trim(), 'base64').toString('utf8'), half)
  const said = comment.split('\t').find((part) => part.startsWith('version:'))?.slice('version:'.length)
  if (said !== version) throw new Error(`it is for version ${said ?? '(none)'}, not ${version}`)
}

// ───────── the signer ─────────

/** What pnpm-lock.yaml says a package is: its version and its checksum. */
export function locked(lock, name) {
  const found = [...lock.matchAll(new RegExp(`^  '${name}@([^'()]+)':\\n    resolution: \\{integrity: sha512-([^}]+)\\}`, 'gm'))]
  if (found.length !== 1) throw new Error(`pnpm-lock.yaml holds ${found.length || 'no'} versions of ${name}: exactly one was expected`)
  return { version: found[0][1], sha512: found[0][2] }
}

const LOCK = new URL('../pnpm-lock.yaml', import.meta.url)

/** Tauri's signer for this computer, unpacked into a folder. */
export async function fetchSigner(folder, { lock = readFileSync(LOCK, 'utf8'), ...options } = {}) {
  if (process.platform !== 'linux' || process.arch !== 'x64') throw new Error('the signer is only fetched for Linux on x64, where the release signs')
  for (const name of ['@tauri-apps/cli', '@tauri-apps/cli-linux-x64-gnu']) {
    const { version, sha512 } = locked(lock, name)
    const bytes = await download(`https://registry.npmjs.org/${name}/-/${name.split('/')[1]}-${version}.tgz`, sha512, { algorithm: 'sha512', encoding: 'base64', ...options })
    const to = join(folder, 'node_modules', name)
    mkdirSync(to, { recursive: true })
    const run = spawnSync('tar', ['-xz', '--strip-components=1', '-C', to], { input: bytes, encoding: 'utf8' })
    if (run.error || run.status !== 0) throw new Error(`${name} could not be unpacked: ${run.error?.message ?? run.stderr.trim()}`)
    console.log(`the signer: ${name} ${version}, as pnpm-lock.yaml has it`)
  }
  return tauriSigner(join(folder, 'node_modules', '@tauri-apps', 'cli', 'tauri.js'))
}

/** `tauri signer`, which is given the key and nothing else of this run's environment. */
function tauriSigner(program) {
  const ask = (words, key = {}) => {
    const run = spawnSync(process.execPath, [program, 'signer', ...words], { encoding: 'utf8', env: { PATH: process.env.PATH, HOME: process.env.HOME, ...key } })
    // It says what went wrong twice; the first line is enough.
    if (run.error || run.status !== 0) throw new Error(`the signer said: ${run.error?.message ?? (`${run.stderr}\n${run.stdout}`.trim().split('\n')[0] || 'nothing')}`)
  }
  return {
    /** Writes `<file>.sig`. */
    sign: (file, version, key) => ask(['sign', '--app-version', version, file], { TAURI_SIGNING_PRIVATE_KEY: key.private, TAURI_SIGNING_PRIVATE_KEY_PASSWORD: key.password }),
    /** A key of this run's own, for a rehearsal. */
    newKey: (folder) => {
      const password = randomBytes(24).toString('hex')
      const at = join(folder, 'throw-away.key')
      ask(['generate', '--ci', '--password', password, '--write-keys', at])
      return { public: readFileSync(`${at}.pub`, 'utf8'), private: readFileSync(at, 'utf8'), password }
    },
  }
}

/** Signs one file and checks the signature with the public half. */
function signOne(signer, file, version, key, half) {
  rmSync(`${file}.sig`, { force: true })
  signer.sign(file, version, key)
  if (!existsSync(`${file}.sig`)) throw new Error('the signer ended well and wrote no signature')
  check(readFileSync(file), readFileSync(`${file}.sig`, 'utf8'), half, version)
}

// ───────── the two halves ─────────

/** What of the key is missing, each with where it is set. Empty when all of it is there. */
export function missing(env) {
  const has = (name) => Boolean(env[name]?.trim())
  return [
    !has('DEMIDO_UPDATE_KEY') && 'the public half: the repository variable DEMIDO_UPDATE_KEY (Settings, Secrets and variables, Actions, Variables, "New repository variable"; a variable of the environment is not enough, as the builds do not see it)',
    !has('TAURI_SIGNING_PRIVATE_KEY') && 'the private half: the secret TAURI_SIGNING_PRIVATE_KEY (Settings, Environments, release, "Add environment secret")',
    !has('TAURI_SIGNING_PRIVATE_KEY_PASSWORD') && 'its password: the secret TAURI_SIGNING_PRIVATE_KEY_PASSWORD (Settings, Environments, release, "Add environment secret")',
  ].filter(Boolean)
}

/** The key as the environment gives it. A line's end that a copy brought along is no part of it. */
const given = (env) => ({ public: env.DEMIDO_UPDATE_KEY, private: env.TAURI_SIGNING_PRIVATE_KEY.trim(), password: env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD.replace(/[\r\n]+$/, '') })

/** Whether the project's key is whole, and its halves one key. Throws with what to do when not. */
export async function checkKey(env, folder, getSigner = fetchSigner) {
  const lacks = missing(env)
  if (lacks.length) throw new Error(`This release was stopped before anything was built: the update key is not complete. Missing: ${lacks.join('; ')}. The README's "Releases" says how the key is made, once. To try the build without a key, start the workflow by hand: that is a rehearsal.`)
  const file = join(folder, 'small-file.txt')
  writeFileSync(file, `Demido Studio signs this to see that its key is whole. ${randomBytes(8).toString('hex')}\n`)
  try {
    const half = publicHalf(env.DEMIDO_UPDATE_KEY)
    signOne(await getSigner(folder), file, '0.0.0', given(env), half)
  } catch (e) {
    const why = /made with another key/.test(e.message)
      ? 'the two halves are not one key: DEMIDO_UPDATE_KEY belongs to another private half than TAURI_SIGNING_PRIVATE_KEY. Set both from the same `tauri signer generate`. If a release is out already, the right one is the pair whose public half that release has: with any other, no installed Demido takes the update'
      : /[Ww]rong password/.test(e.message)
        ? `TAURI_SIGNING_PRIVATE_KEY_PASSWORD does not open TAURI_SIGNING_PRIVATE_KEY (${e.message})`
        : `the key could not be tried on a small file: ${e.message}`
    throw new Error(`This release was stopped before anything was built: ${why.replace(/\.$/, '')}.`)
  }
}

/** Signs everything of a release that an updater can install. */
export function signRelease(dir, version, key, signer) {
  const half = publicHalf(key.public)
  const files = downloads(version).filter((f) => f.updater.length)
  const gone = files.filter((f) => !existsSync(join(dir, f.name)))
  if (gone.length) throw new Error(`not in ${dir}, so nothing was signed: ${gone.map((f) => f.name).join(', ')}`)
  for (const { name } of files) {
    try {
      signOne(signer, join(dir, name), version, key, half)
    } catch (e) {
      throw new Error(`${name}: ${e.message}`)
    }
    console.log(`signed and checked: ${name}`)
  }
  return files.length
}

async function main([action, ...rest]) {
  const words = readGiven(rest)
  // Everything of the signer, and the throw-away key, is in a folder of this run's, gone at the end.
  const folder = mkdtempSync(join(process.env.RUNNER_TEMP || tmpdir(), 'demido-signing-'))
  try {
    if (action === 'check') {
      await checkKey(process.env, folder)
      console.log('The update key is whole: a small file was signed with the private half and checked with the public one.')
    } else if (action === 'sign') {
      const { in: dir, version } = words
      if (typeof dir !== 'string' || !isVersion(version)) throw new Error('sign needs --in and --version')
      const lacks = missing(process.env)
      if (!words['throw-away-key'] && lacks.length) throw new Error(`nothing was signed. Missing: ${lacks.join('; ')}`)
      const signer = await fetchSigner(folder)
      const key = words['throw-away-key'] ? signer.newKey(folder) : given(process.env)
      const count = signRelease(dir, version, key, signer)
      console.log(words['throw-away-key'] ? `${count} files signed with a key made for this run and forgotten now: the signatures are worth nothing, and no Demido takes them.` : `${count} files signed with the project's key.`)
    } else {
      throw new Error('say check or sign')
    }
  } finally {
    rmSync(folder, { recursive: true, force: true })
  }
}

whenStarted(import.meta.url, 'signing', main)
