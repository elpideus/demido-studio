// `node --test scripts/`: the release's page, against a stand-in of GitHub that keeps releases and files in memory.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'
import { pageText, publish, ready, whole } from './release-page.mjs'
import { MANIFEST, wholeRelease } from './release-files.mjs'

const V = '0.1.0'
const TAG = `v${V}`

const made = []
after(() => made.forEach((dir) => rmSync(dir, { recursive: true, force: true })))
function folder(version = V) {
  const dir = mkdtempSync(join(tmpdir(), 'demido-page-'))
  made.push(dir)
  for (const name of wholeRelease(version)) writeFileSync(join(dir, name), `the file ${name}`)
  return dir
}

/** GitHub, as far as the script asks it. `spoil` changes what it keeps of a file. */
function github({ releases = [], tags = [TAG], spoil = (n, bytes) => bytes } = {}) {
  let id = 100
  const log = []
  const keep = (release, name, bytes, state = 'uploaded') => release.assets.push({ id: id++, name, state, size: bytes.length, digest: `sha256:${createHash('sha256').update(bytes).digest('hex')}` })
  const gh = (words, input) => {
    const text = words.join(' ')
    log.push(text)
    const path = words.find((w) => w.startsWith('repos/')) ?? ''
    const method = words.includes('--method') ? words[words.indexOf('--method') + 1] : 'GET'
    const release = releases.find((r) => path.includes(`/releases/${r.id}`))
    if (path.includes('/git/ref/tags/')) {
      if (!tags.includes(path.split('/').pop())) throw new Error('HTTP 404')
      return '{}'
    }
    if (words[0] === 'release' && words[1] === 'upload') {
      const to = releases.find((r) => r.tag_name === words[2])
      for (const file of words.slice(3, words.indexOf('--repo'))) {
        assert.ok(!to.assets.some((a) => a.name === basename(file)), 'GitHub refuses a second file of one name')
        keep(to, basename(file), spoil(basename(file), readFileSync(file)))
      }
      return ''
    }
    if (method === 'POST') {
      const made = { id: id++, assets: [], html_url: 'https://github.com/o/n/releases/1', ...JSON.parse(input) }
      releases.push(made)
      return JSON.stringify(made)
    }
    if (method === 'DELETE') {
      for (const r of releases) r.assets = r.assets.filter((a) => a.id !== Number(path.split('/').pop()))
      return ''
    }
    if (method === 'PATCH') {
      for (const w of words.filter((x) => /^(draft|prerelease)=/.test(x))) release[w.split('=')[0]] = w.endsWith('=true')
      return JSON.stringify(release)
    }
    if (path.includes('/assets')) return JSON.stringify([release.assets.slice(0, 2), release.assets.slice(2)])
    return JSON.stringify([releases])
  }
  return { gh, releases, log, keep }
}
const draft = (more) => ({ id: 7, tag_name: TAG, name: 'mine', body: 'my words', draft: true, prerelease: false, html_url: 'u', assets: [], ...more })
const go = (g, dir, more = {}) => publish({ gh: g.gh, say: () => {}, repo: 'o/n', tag: TAG, version: V, dir, notes: 'notes', ...more })

test('a draft is made, filled, checked and only then published', () => {
  const g = github()
  go(g, folder())
  const [r] = g.releases
  assert.equal(r.draft, false)
  assert.equal(r.prerelease, false)
  assert.deepEqual(r.assets.map((a) => a.name).sort(), wholeRelease(V))
  assert.equal(wholeRelease(V).length, 36)
  const [made, sent, published] = ['--method POST', 'release upload', 'draft=false'].map((w) => g.log.findIndex((l) => l.includes(w)))
  assert.ok(made < sent && sent < published)
  assert.ok(g.log.findLastIndex((l) => l.includes('/assets')) < published, 'what GitHub has was read back before')
})

test('a half-filled draft is put right, and what is whole is not sent again', () => {
  const dir = folder()
  const g = github({ releases: [draft()] })
  const [a, b, c] = wholeRelease(V)
  g.keep(g.releases[0], a, readFileSync(join(dir, a)))
  g.keep(g.releases[0], b, Buffer.from('from the run before'))
  g.keep(g.releases[0], c, Buffer.from(''), 'starter')
  go(g, dir)
  const [r] = g.releases
  assert.equal(r.draft, false)
  assert.deepEqual([r.name, r.body], ['mine', 'my words'], "a person's title and text stay")
  assert.deepEqual(r.assets.map((x) => x.name).sort(), wholeRelease(V))
  assert.ok(!g.log.filter((l) => l.startsWith('release upload')).some((l) => l.includes(join(dir, a))))
})

test('nothing is published when GitHub has a file otherwise than it was sent', () => {
  const g = github({ spoil: (name, bytes) => (name.endsWith('.deb') ? bytes.subarray(1) : bytes) })
  assert.throws(() => go(g, folder()), /linux-arm64\.deb.*Nothing was published/)
  assert.equal(g.releases[0].draft, true)
})

test('nothing is made when a file is missing, empty or too many', () => {
  for (const [spoil, says] of [
    [(d) => rmSync(join(d, MANIFEST)), /Missing: latest\.json/],
    [(d) => writeFileSync(join(d, 'notes.txt'), 'x'), /do not belong to the release: notes\.txt/],
    [(d) => writeFileSync(join(d, MANIFEST), ''), /latest\.json is empty/],
  ]) {
    const [dir, g] = [folder(), github()]
    spoil(dir)
    assert.throws(() => whole(dir, V), says)
    assert.throws(() => go(g, dir), says)
    assert.deepEqual(g.log, [])
  }
})

test('a tag that is not there, two drafts, and a stranger in the draft stop it', () => {
  assert.throws(() => go(github({ tags: [] }), folder()), /tag v0\.1\.0 could not be read/)
  assert.throws(() => go(github({ releases: [draft(), draft({ id: 8 })] }), folder()), /2 drafts/)
  const g = github({ releases: [draft()] })
  g.keep(g.releases[0], 'something.zip', Buffer.from('x'))
  assert.throws(() => go(g, folder()), /something\.zip.*Nothing was published/)
  assert.equal(g.releases[0].assets.length, 1)
})

test('a release published by hand gets its files, the announcement last, and keeps its text and its own files', () => {
  const g = github({ releases: [draft({ draft: false })] })
  g.keep(g.releases[0], 'picture.png', Buffer.from('x'))
  go(g, folder())
  const [r] = g.releases
  assert.equal(r.body, 'my words')
  assert.equal(r.assets[0].name, 'picture.png')
  assert.equal(r.assets.at(-1).name, MANIFEST)
  assert.ok(!g.log.some((l) => l.includes('draft=false')))
})

test('a version with a hyphen is a pre-release, whatever the draft or the page says', () => {
  const version = '0.1.0-beta.1'
  const tag = `v${version}`
  for (const isDraft of [true, false]) {
    const g = github({ tags: [tag], releases: [draft({ tag_name: tag, draft: isDraft })] })
    go(g, folder(version), { version, tag })
    assert.deepEqual([g.releases[0].draft, g.releases[0].prerelease], [false, true])
  }
})

test('files that people have are not replaced', () => {
  const out = () => {
    const g = github({ releases: [draft({ draft: false })] })
    g.keep(g.releases[0], MANIFEST, Buffer.from('an earlier build'))
    return g
  }
  const g = out()
  assert.throws(() => go(g, folder()), /out already/)
  assert.equal(g.releases[0].assets.length, 1)
  assert.throws(() => ready({ gh: out().gh, repo: 'o/n', tag: TAG }), /out already/)
  assert.match(ready({ gh: github().gh, repo: 'o/n', tag: TAG }), /nothing is out/)
  assert.match(ready({ gh: github({ releases: [draft({ draft: false })] }).gh, repo: 'o/n', tag: TAG }), /by hand/)
  assert.throws(() => ready({ gh: github({ releases: [draft({ draft: false, immutable: true })] }).gh, repo: 'o/n', tag: TAG }), /cannot be changed/)
})

test('the page says what is new, which file is for whom, and how finished it is', () => {
  const changelog = '# Changelog\n\n## 1.3.0\n\nNot yet.\n\n## 1.2.0 (30 December 2026)\n\nFaster,\nand quieter.\n\n- One\n  thing\n- Two\n\n[More](README.md#more), [the plan](https://x.example/a).\n\n## 1.1.0\n\nOlder.\n'
  const say = (version) => pageText({ repo: 'o/n', tag: `v${version}`, version, changelog, status: 'STATUS: PRE-ALPHA\nTried on two systems.\nSHA256SUMS.txt on the releases page lists the checksum of every file.\n' })
  const said = say('1.2.0')
  assert.ok(said.startsWith('Faster, and quieter.\n\n- One thing\n- Two\n\n[More](https://github.com/o/n/blob/v1.2.0/README.md#more), [the plan](https://x.example/a).\n'), said)
  assert.ok(!said.includes('Not yet.') && !said.includes('Older.'))
  assert.match(said, /\*\*PRE-ALPHA\.\*\* Tried on two systems\.\n$/)
  // Every file it links to is one the release holds, and every one a person takes by hand is linked to.
  const linked = [...said.matchAll(/releases\/download\/v1\.2\.0\/([^)]+)\)/g)].map((m) => m[1])
  const held = new Set(wholeRelease('1.2.0'))
  assert.deepEqual(linked.filter((name) => !held.has(name)), [])
  assert.deepEqual([...held].filter((name) => !/\.sig$|app\.tar\.gz$|latest\.json$/.test(name) && !linked.includes(name)), [])
  assert.throws(() => say('2.0.0'), /has no part for 2\.0\.0/)
})
