import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { crates, kindOf, mendedIn, once, packages, wasRead } from './check-flaws.mjs'

const read = (file) => readFileSync(new URL(`../${file}`, import.meta.url), 'utf8')

test('a Cargo.lock: what comes from crates.io, not what is our own', () => {
  const lock = '[[package]]\nname = "demido"\nversion = "0.1.0"\ndependencies = [\n "lettre",\n]\n\n[[package]]\nname = "lettre"\nversion = "0.11.25"\nsource = "registry+https://github.com/rust-lang/crates.io-index"\n'
  assert.deepEqual(crates(lock), [{ ecosystem: 'crates.io', name: 'lettre', version: '0.11.25' }])
})

test('a pnpm-lock.yaml: every document in it, names with and without a scope', () => {
  const lock = "packages:\n\n  '@pnpm/exe@12.28.0':\n    resolution: {}\n\nsnapshots:\n\n  '@pnpm/exe@12.28.0': {}\n---\nlockfileVersion: '9.0'\npackages:\n\n  '@base-ui/react@1.2.3':\n    resolution: {}\n  zustand@5.0.9:\n    resolution: {}\n\nsnapshots:\n\n  zustand@5.0.9(react@19.3.0): {}\n"
  assert.deepEqual(packages(lock).map((p) => `${p.name} ${p.version}`), ['@pnpm/exe 12.28.0', '@base-ui/react 1.2.3', 'zustand 5.0.9'])
})

test('the lock files as they are now can be read whole', () => {
  for (const file of ['core/Cargo.lock', 'core/helpers/whatsapp/Cargo.lock', 'apps/desktop/src-tauri/Cargo.lock']) {
    const lock = read(file)
    assert.equal(crates(lock).length, lock.match(/^source = "registry/gm).length, file)
  }
  const lock = read('pnpm-lock.yaml')
  assert.equal(packages(lock).length, lock.match(/^ {4}resolution: /gm).length)
})

const record = (id, name, { aliases, informational, fixed } = {}) => ({ id, aliases, affected: [{ package: { name }, ranges: [{ events: [{ introduced: '0' }, ...(fixed ? [{ fixed }] : [])] }], database_specific: { informational } }] })

test('a package nobody looks after is no flaw, and one that is unsound is', () => {
  assert.equal(kindOf(record('RUSTSEC-1', 'a', { informational: 'unmaintained' }), 'a'), 'left')
  assert.equal(kindOf(record('RUSTSEC-2', 'a', { informational: 'unsound' }), 'a'), 'flaw')
  assert.equal(kindOf(record('GHSA-1', 'a'), 'a'), 'flaw')
})

test('one flaw under two names is told once, with where it is mended', () => {
  const groups = once([record('GHSA-1', 'a', { aliases: ['CVE-1'] }), record('RUSTSEC-1', 'a', { aliases: ['CVE-1', 'GHSA-1'], fixed: '1.0.1' }), record('RUSTSEC-2', 'a')])
  assert.deepEqual(groups.map((g) => g.names), [['GHSA-1', 'CVE-1', 'RUSTSEC-1'], ['RUSTSEC-2']])
  assert.deepEqual(mendedIn(groups[0].records[1], 'a'), ['1.0.1'])
})

test('what was read holds until its day, by any of its names', () => {
  const list = { 'CVE-1': { until: '2027-01-31', why: 'because' } }
  assert.equal(wasRead(['GHSA-1', 'CVE-1'], '2027-01-31', list), true)
  assert.equal(wasRead(['GHSA-1', 'CVE-1'], '2027-02-01', list), false)
  assert.equal(wasRead(['GHSA-1'], '2027-01-01', list), false)
})
