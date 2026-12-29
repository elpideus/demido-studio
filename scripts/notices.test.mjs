import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { asText, built, Notices, textsIn } from './notices.mjs'

test('only what runs in the program is a part of it: not what builds or tests it', () => {
  const dep = (pkg, ...kinds) => ({ pkg, dep_kinds: kinds.map((kind) => ({ kind })) })
  const metadata = {
    workspace_members: ['ours'],
    packages: ['ours', 'used', 'deeper', 'builds', 'tests', 'both'].map((id) => ({ id, name: id })),
    resolve: { nodes: [{ id: 'ours', deps: [dep('used', null), dep('builds', 'build'), dep('tests', 'dev'), dep('both', 'build', null)] }, { id: 'used', deps: [dep('deeper', null)] }, { id: 'builds', deps: [] }, { id: 'tests', deps: [] }, { id: 'both', deps: [] }, { id: 'deeper', deps: [] }] },
  }
  assert.deepEqual(built(metadata).map((p) => p.name).sort(), ['both', 'deeper', 'used'])
})

test('the licence files of a package are found, its own and those of what it carries, and nothing else', () => {
  const at = mkdtempSync(join(tmpdir(), 'notices-'))
  try {
    for (const [path, text] of Object.entries({
      'LICENSE-MIT': 'mit\r\n', 'COPYING': 'copying', 'src/licence.rs': 'code', 'LICENSES/Zlib.txt': 'zlib', 'vendor/deep/NOTICE.md': 'notice', 'tests/data/LICENSE': 'of a test', 'license.js': 'code', 'README.md': 'read',
    })) { mkdirSync(dirname(join(at, path)), { recursive: true }); writeFileSync(join(at, path), text) }
    assert.deepEqual(textsIn(at).map((t) => `${t.path}: ${t.text}`).sort(), ['COPYING: copying', 'LICENSE-MIT: mit', 'LICENSES/Zlib.txt: zlib', 'vendor/deep/NOTICE.md: notice'])
  } finally { rmSync(at, { recursive: true }) }
})

test('a text is kept once, a part without one gets that of its project, and one that has none at all is named', () => {
  const all = new Notices(), part = (name, licence, texts = [], more = {}) => all.add({ name, version: '1.0.0', licence, from: null, where: 'the core', texts, authors: '', ...more })
  part('one', 'BSD-3-Clause', ['Copyright A.  Same words.'], { from: 'https://example.org/a/b.git' })
  part('two', 'BSD-3-Clause', ['Copyright A. Same\nwords.'])
  part('kin', 'BSD-3-Clause', [], { from: 'https://example.org/a/b/tree/main/kin' })
  part('mit', 'MIT', [], { authors: 'Ada' })
  part('apache', 'Apache-2.0', ['Apache License. TERMS AND CONDITIONS'])
  part('bare', 'Apache-2.0 OR Zlib')
  part('lost', 'ISC')
  part('one', 'BSD-3-Clause', [], { where: 'the window' })
  const { parts, texts } = all.finish({ 'Apache-2.0': 'TERMS AND CONDITIONS' })
  const of = (name) => parts.find((p) => p.name === name)
  assert.deepEqual([of('two').texts, of('kin').texts], [of('one').texts, of('one').texts])
  assert.deepEqual(of('one').in, ['the core', 'the window'])
  assert.match(texts[of('mit').texts[0]], /^Copyright \(c\) Ada\n\nPermission is hereby granted/)
  assert.deepEqual(of('bare').texts, of('apache').texts)
  assert.deepEqual(all.without, ['lost 1.0.0 (ISC)'])
  assert.match(asText({ parts, texts }, 'Says.'), /one 1\.0\.0 · BSD-3-Clause · the core, the window/)
})
