#!/usr/bin/env node
/* An update of the installed desktop app, tried in a rehearsal (DECISIONS R22). The programs of a rehearsal hold a key that was
   made on the machine that built them, and look for updates where they are told (DEMIDO_REHEARSAL at build time,
   apps/desktop/src-tauri/src/updates.rs). A release's hold the project's key and look at the project's releases only.

     node scripts/update-trial.mjs key --keep <folder>
     node scripts/update-trial.mjs sign --keep <folder> --version 0.1.0 --platform linux-x64 --in installers --packages <bundle folder> --out update-trial

   `key` makes the key before anything is built, keeps it in a folder of that machine's, and prints its public half.
   `sign` signs, for a version newer than any (99.0.0), every installer the app can put in its own place, as `<file>.sig`. A
   package manager takes no package twice: a .deb and a .rpm of that version are made for it (`tauri bundle`), and go along.

   scripts/try-download.mjs then installs the app, tells it of the update (`announce`), and sees that it was put in place. */
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { basename, join } from 'node:path'
import { newKey } from './minisign.mjs'
import { MANIFEST, PLATFORMS, installerName, readGiven, updaterNames, whenStarted } from './release-files.mjs'

export const NEXT = '99.0.0'
const KEPT = 'throw-away-key.json'
const base64 = (text) => Buffer.from(text).toString('base64')

/** Makes a key and keeps it. Its public half, in the one line that Tauri's signer would write. */
export function makeKey(folder) {
  const key = newKey()
  mkdirSync(folder, { recursive: true })
  writeFileSync(join(folder, KEPT), JSON.stringify(key.kept), { mode: 0o600 })
  return base64(`untrusted comment: minisign public key\n${key.public}\n`)
}

/** Signs what the app installs by itself on this platform. The names of what it signed. */
export function signAll({ keep, version, platform, installers, packages, out }) {
  const { sign } = newKey(JSON.parse(readFileSync(join(keep, KEPT), 'utf8')))
  mkdirSync(out, { recursive: true })
  const put = (name, bytes) => writeFileSync(join(out, `${name}.sig`), base64(sign(bytes, `timestamp:${Math.floor(Date.now() / 1000)}\tfile:${name}\tversion:${NEXT}`)))
  return PLATFORMS[platform].installers.filter((kind) => updaterNames(platform, kind).length).map((kind) => {
    if (kind !== 'deb' && kind !== 'rpm') {
      const name = installerName(version, platform, kind)
      put(name, readFileSync(join(installers, name)))
      return name
    }
    const name = installerName(NEXT, platform, kind)
    const made = readdirSync(join(packages, kind)).filter((f) => f.includes(NEXT) && f.endsWith(`.${kind}`))
    if (made.length !== 1) throw new Error(`${join(packages, kind)} holds ${made.length} packages of version ${NEXT}: exactly one was expected`)
    copyFileSync(join(packages, kind, made[0]), join(out, name))
    put(name, readFileSync(join(out, name)))
    return name
  })
}

/** Announces the update at this computer's own address, as `latest.json` does it, until it was fetched once: an app that is
    replaced by one of the same version would otherwise find the same update again, and again. */
export async function announce({ file, signature, platform, kind }) {
  let fetched = 0
  let asked = 0
  const server = createServer((request, answer) => {
    if (request.url === `/${MANIFEST}`) {
      asked++
      const entry = { signature: readFileSync(signature, 'utf8').trim(), url: `http://127.0.0.1:${server.address().port}/${encodeURIComponent(basename(file))}` }
      answer.setHeader('content-type', 'application/json')
      return answer.end(JSON.stringify({ version: fetched ? '0.0.1' : NEXT, notes: 'A trial.', pub_date: new Date().toISOString(), platforms: Object.fromEntries(updaterNames(platform, kind).map((name) => [name, entry])) }))
    }
    if (request.url !== `/${encodeURIComponent(basename(file))}`) return answer.writeHead(404).end()
    fetched++
    answer.end(readFileSync(file))
  })
  await new Promise((up, failed) => server.on('error', failed).listen(0, '127.0.0.1', up))
  return { at: `http://127.0.0.1:${server.address().port}/${MANIFEST}`, asked: () => asked, fetched: () => fetched, end: () => server.close() }
}

async function main([action, ...rest]) {
  const { keep, version, platform, in: installers, packages, out } = readGiven(rest)
  if (action === 'key' && typeof keep === 'string') return console.log(makeKey(keep))
  if (action === 'sign' && [keep, version, platform, installers, out].every((v) => typeof v === 'string')) {
    for (const name of signAll({ keep, version, platform, installers, packages, out })) console.log(`signed for the trial, as ${NEXT}: ${name}`)
    return
  }
  throw new Error('say key with --keep, or sign with --keep, --version, --platform, --in, --packages and --out')
}

whenStarted(import.meta.url, 'update-trial', main)
