// `node --test scripts/`: what a rehearsal needs to try an update with (scripts/update-trial.mjs), made and read here.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { check, publicHalf } from './signing.mjs'
import { installerName } from './release-files.mjs'
import { NEXT, announce, makeKey, signAll } from './update-trial.mjs'

function folder(t) {
  const dir = mkdtempSync(join(tmpdir(), 'demido-update-trial-test-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  return dir
}

test('what an app installs by itself is signed with the key made before, for a version newer than any', (t) => {
  const dir = folder(t)
  const half = publicHalf(makeKey(join(dir, 'key')))
  const [installers, packages] = [join(dir, 'installers'), join(dir, 'bundle')]
  mkdirSync(installers)
  for (const kind of ['deb', 'rpm', 'AppImage']) writeFileSync(join(installers, installerName('0.1.0', 'linux-x64', kind)), `the ${kind}`)
  for (const kind of ['deb', 'rpm']) {
    mkdirSync(join(packages, kind), { recursive: true })
    for (const version of ['0.1.0', NEXT]) writeFileSync(join(packages, kind, `Demido Studio-${version}.${kind}`), `the ${kind} of ${version}`)
  }
  const given = { keep: join(dir, 'key'), version: '0.1.0', platform: 'linux-x64', installers, packages, out: join(dir, 'out') }
  const [deb, rpm, image] = signAll(given)
  assert.deepEqual([deb, rpm, image], [installerName(NEXT, 'linux-x64', 'deb'), installerName(NEXT, 'linux-x64', 'rpm'), installerName('0.1.0', 'linux-x64', 'AppImage')])
  const signature = (name) => readFileSync(join(dir, 'out', `${name}.sig`), 'utf8')
  // A package of the later version goes along; an AppImage is the one people get.
  assert.equal(readFileSync(join(dir, 'out', deb), 'utf8'), `the deb of ${NEXT}`)
  assert.ok(!existsSync(join(dir, 'out', image)))
  check(readFileSync(join(dir, 'out', rpm)), signature(rpm), half, NEXT)
  check(readFileSync(join(installers, image)), signature(image), half, NEXT)
  rmSync(join(packages, 'rpm', `Demido Studio-${NEXT}.rpm`))
  assert.throws(() => signAll(given), /0 packages of version 99/)
})

test('of a Mac only the app itself is signed, and of Windows the setup', (t) => {
  const dir = folder(t)
  makeKey(dir)
  for (const [platform, kind] of [['macos-arm64', 'app.tar.gz'], ['windows-x64', 'setup.exe']]) {
    writeFileSync(join(dir, installerName('0.1.0', platform, kind)), 'one')
    assert.deepEqual(signAll({ keep: dir, version: '0.1.0', platform, installers: dir, out: dir }), [installerName('0.1.0', platform, kind)])
  }
})

test('the update is announced until it was fetched, and then an older one', async (t) => {
  const dir = folder(t)
  const [file, signature] = [join(dir, 'Demido Studio.AppImage'), join(dir, 'its.sig')]
  writeFileSync(file, 'the app')
  writeFileSync(signature, 'signed\n')
  const from = await announce({ file, signature, platform: 'linux-x64', kind: 'AppImage' })
  t.after(() => from.end())
  const said = await (await fetch(from.at)).json()
  assert.equal(said.version, NEXT)
  assert.deepEqual(Object.keys(said.platforms), ['linux-x86_64-appimage', 'linux-x86_64'])
  assert.equal(said.platforms['linux-x86_64'].signature, 'signed')
  assert.equal((await fetch(new URL('/another', from.at))).status, 404)
  assert.deepEqual([from.asked(), from.fetched()], [1, 0])
  assert.equal(await (await fetch(said.platforms['linux-x86_64'].url)).text(), 'the app')
  assert.equal((await (await fetch(from.at)).json()).version, '0.0.1')
})
