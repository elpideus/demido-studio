#!/usr/bin/env node
/* The release's page on GitHub (DECISIONS R20): nobody sees it before every file is there.

     node scripts/release-page.mjs ready --tag v0.1.0
     node scripts/release-page.mjs whole --in release --version 0.1.0
     node scripts/release-page.mjs publish --in release --version 0.1.0 --tag v0.1.0

   `ready` is asked before anything is built: it stops when the release is out already with its files. Files that
   people have are not replaced; what was wrong with them is put right in a new version.

   `whole` compares a folder with what a release holds (scripts/release-files.mjs) and stops when a file is missing
   or one is there that does not belong. A rehearsal ends with it.

   `publish` makes the page as a draft, or takes the draft that is there for the tag; adds the files; reads back what
   GitHub has (each name, size and checksum); and only then publishes. A draft that an earlier run left half filled
   is put right: what is whole stays, the rest is taken off and added again. A draft that a person wrote keeps its
   title and text. A release that a person published by hand gets its files too, the update's announcement
   (latest.json) last, so that no Demido is offered an update whose files are not there yet.

   It speaks to GitHub through `gh`, which reads GH_TOKEN and GH_REPO. */
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { appendFileSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { MANIFEST, isVersion, readGiven, wholeRelease, whenStarted } from './release-files.mjs'

/** `gh` with these words, and what it answered. */
function askGh(words, input) {
  const run = spawnSync('gh', words, { encoding: 'utf8', input, maxBuffer: 64 * 1024 * 1024 })
  if (run.error) throw new Error(`gh could not be started: ${run.error.message}`)
  if (run.status !== 0) throw new Error(`gh ${words.slice(0, 3).join(' ')}: ${run.stderr.trim() || run.stdout.trim()}`)
  return run.stdout
}

/** Every page of a list. */
const list = (gh, path) => JSON.parse(gh(['api', '--paginate', '--slurp', `${path}?per_page=100`])).flat()

/** The tag's release: the public one, or the one draft. */
function find(gh, repo, tag) {
  const all = list(gh, `repos/${repo}/releases`).filter((r) => r.tag_name === tag)
  const out = all.find((r) => !r.draft)
  if (out) return out
  if (all.length > 1) throw new Error(`there are ${all.length} drafts for ${tag}. Delete all but one on the releases page, and start this run again.`)
  return all[0]
}

const assetsOf = (gh, repo, release) => list(gh, `repos/${repo}/releases/${release.id}/assets`)

/** Stops when the tag's release cannot take files any more. */
export function ready({ gh = askGh, repo, tag }) {
  const release = find(gh, repo, tag)
  if (!release || release.draft) return 'nothing is out for this tag yet'
  if (assetsOf(gh, repo, release).some((a) => a.name === MANIFEST)) throw new Error(`${tag} is out already, with its files. What people have is not replaced: put the change in a new version, with a new tag.`)
  if (release.immutable) throw new Error(`${tag} was published by hand and cannot be changed any more ("immutable" in the repository's settings), so its files cannot be added. Delete it, save it again as a draft, and start this run again: the files are added and it is published.`)
  return `${tag} was published by hand and is on show without its files until this run ends. Next time, save it as a draft and push the tag: this workflow adds the files and publishes it.`
}

/** The folder's files, when they are exactly a release's. */
export function whole(dir, version) {
  const here = readdirSync(dir).sort()
  const wanted = wholeRelease(version)
  const lacks = wanted.filter((n) => !here.includes(n))
  const extra = here.filter((n) => !wanted.includes(n))
  if (lacks.length) throw new Error(`the release is not whole. Missing: ${lacks.join(', ')}`)
  if (extra.length) throw new Error(`these do not belong to the release: ${extra.join(', ')}`)
  return here.map((name) => {
    const path = join(dir, name)
    const size = statSync(path).size
    if (!size) throw new Error(`${name} is empty`)
    return { name, path, size, digest: `sha256:${createHash('sha256').update(readFileSync(path)).digest('hex')}` }
  })
}

/** Whether GitHub has this file whole. It gives the checksum of what it received. */
const same = (asset, file) => asset?.state === 'uploaded' && asset.size === file.size && asset.digest === file.digest

export function publish({ gh = askGh, say = console.log, repo, tag, version, dir, notes }) {
  const files = whole(dir, version)
  try {
    gh(['api', `repos/${repo}/git/ref/tags/${tag}`])
  } catch (e) {
    throw new Error(`the tag ${tag} could not be read, and a release is only made for a tag that is there (${e.message})`)
  }
  // A version with a hyphen is a pre-release, whatever a person's draft says: published as an ordinary one it would
  // be "the newest release", which everyone on the Stable channel is offered (DECISIONS F22).
  const early = version.includes('-')
  let release = find(gh, repo, tag)
  if (!release) {
    release = JSON.parse(gh(['api', '--method', 'POST', `repos/${repo}/releases`, '--input', '-'], JSON.stringify({ tag_name: tag, name: `Demido Studio ${version}`, body: notes, draft: true, prerelease: early, generate_release_notes: true })))
    say(`made a draft for ${tag}`)
  } else {
    say(release.draft ? `there is a draft for ${tag}: its title and text stay` : `${tag} is public already: its title and text stay`)
  }

  const there = assetsOf(gh, repo, release)
  const extra = there.filter((a) => !files.some((f) => f.name === a.name)).map((a) => a.name)
  if (extra.length && release.draft) throw new Error(`the draft for ${tag} holds files that are not this release's: ${extra.join(', ')}. Take them off the draft, and start this run again. Nothing was published.`)
  if (extra.length) say(`left alone, as they were put there by hand: ${extra.join(', ')}`)
  const todo = files.filter((f) => !same(there.find((a) => a.name === f.name), f))
  if (todo.length && !release.draft && there.some((a) => a.name === MANIFEST)) throw new Error(`${tag} is out already, with other files than these. What people have is not replaced: make a new version.`)
  say(`${files.length - todo.length} of ${files.length} files are there; adding ${todo.length}`)
  for (const file of todo) {
    const half = there.find((a) => a.name === file.name)
    if (half) gh(['api', '--method', 'DELETE', `repos/${repo}/releases/assets/${half.id}`])
  }
  if (early && !release.prerelease && !release.draft) gh(['api', '--method', 'PATCH', `repos/${repo}/releases/${release.id}`, '-F', 'prerelease=true'])
  const [last, first] = [todo.filter((f) => f.name === MANIFEST), todo.filter((f) => f.name !== MANIFEST)]
  for (const some of [first, last]) if (some.length) gh(['release', 'upload', tag, ...some.map((f) => f.path), '--repo', repo])

  const now = assetsOf(gh, repo, release)
  const wrong = files.filter((f) => !same(now.find((a) => a.name === f.name), f)).map((f) => f.name)
  if (wrong.length) throw new Error(`GitHub does not have these as they were sent: ${wrong.join(', ')}. ${release.draft ? 'Nothing was published; start the failed job again, and it puts the draft right.' : 'Start the failed job again.'}`)
  say(`GitHub has all ${files.length} files, each with the right size and checksum`)
  if (release.draft) {
    release = JSON.parse(gh(['api', '--method', 'PATCH', `repos/${repo}/releases/${release.id}`, '-F', 'draft=false', '-F', `prerelease=${early || release.prerelease}`]))
    if (release.draft) throw new Error(`GitHub did not publish the draft for ${tag}: it is whole, and can be published by hand on the releases page`)
    say(`published: ${release.html_url}`)
  }
  return release.html_url
}

function main([action, ...rest]) {
  const { in: dir, version, tag } = readGiven(rest)
  const repo = process.env.GH_REPO
  const summary = (text) => process.env.GITHUB_STEP_SUMMARY && appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${text}\n`)
  if (action === 'whole') {
    if (typeof dir !== 'string' || !isVersion(version)) throw new Error('whole needs --in and --version')
    const files = whole(dir, version)
    for (const f of files) console.log(`${f.digest.slice(7)}  ${String(f.size).padStart(10)}  ${f.name}`)
    summary(`A release would hold these ${files.length} files, and all are there.`)
    return
  }
  if (!repo || typeof tag !== 'string') throw new Error('GH_REPO and --tag are needed')
  if (action === 'ready') {
    const said = ready({ repo, tag })
    console.log(said)
    if (said.includes('by hand')) console.log(`::warning::${said}`)
  } else if (action === 'publish') {
    if (typeof dir !== 'string' || !isVersion(version)) throw new Error('publish needs --in, --version and --tag')
    const url = publish({ repo, tag, version, dir, notes: readFileSync(new URL('./release-status.txt', import.meta.url), 'utf8') })
    summary(`Published with all its files: ${url}`)
  } else {
    throw new Error('say ready, whole or publish')
  }
}

whenStarted(import.meta.url, 'release-page', main)
