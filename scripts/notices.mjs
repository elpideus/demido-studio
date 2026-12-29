#!/usr/bin/env node
/* The notices of the parts Demido is made of (DECISIONS R16). Nearly every licence of those parts asks that its text goes
   with every copy. This gathers the texts from the packages themselves, as they lie on this computer: the crates that end up
   in the core, in WhatsApp's helper and in the desktop app, the packages in the window, and those no list knows of
   (scripts/notices.json: fonts, and the libraries inside the libraries).

     node scripts/notices.mjs [--out apps/web/dist]     --check: only whether every part has its text

   It writes `notices.json`, which the window shows under Updates and about, and `notices.txt`, the same to read without it.
   Whatever holds the window's files so holds the notices too: the archives and every installer. A part whose licence has to
   be passed on and whose text is nowhere is an error, not a gap. */
import { spawnSync } from 'node:child_process'
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
/** Files that hold a licence or a notice, by their names. */
const NAMED = /^(licen[cs]es?|copying|notices?|unlicense|copyright|patents|ofl|third.?party)([-_.].*)?$/i
const TEXT = /(^[^.]+|\.(txt|md|markdown|rst|html|apache|mit|bsd|chromium|0bsd|zlib|isc|boost|mpl|tls|third-party|spdx|[a-z]*-?\d[\w.]*))$/i
/** Where parts of others lie inside a package, and where nothing of it ends up in a build. */
const NOT_BUILT = /^(tests?|examples?|benches|benchmarks|fuzz(ing)?|docs?|target|\.git|\.github|node_modules|testdata)$/i

/** The licence files of a package: its own, and those of what it carries inside. */
export function textsIn(folder, deep = 5) {
  const found = []
  const look = (at, left) => {
    let names
    try { names = readdirSync(at, { withFileTypes: true }) } catch { return }
    for (const f of names.sort((a, b) => a.name.localeCompare(b.name))) {
      const path = join(at, f.name)
      if (f.isDirectory()) {
        if (/^licen[cs]es?$/i.test(f.name)) for (const one of readdirSync(path, { withFileTypes: true })) { if (one.isFile()) found.push(join(path, one.name)) }
        else if (left && !NOT_BUILT.test(f.name)) look(path, left - 1)
      } else if (f.isFile() && NAMED.test(f.name) && TEXT.test(f.name)) found.push(path)
    }
  }
  look(folder, deep)
  return found.map((path) => ({ path: relative(folder, path), text: tidy(readFileSync(path, 'utf8')) })).filter((f) => f.text)
}
export const tidy = (text) => text.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n').replace(/[ \t]+$/gm, '').replace(/\n{4,}/g, '\n\n\n').trim()

/** The crates that end up in the program: reached from ours by what is used when it runs, not only to build or to test. */
export function built(metadata) {
  const nodes = new Map(metadata.resolve.nodes.map((n) => [n.id, n]))
  const seen = new Set(metadata.workspace_members)
  const next = [...seen]
  while (next.length) {
    for (const dep of nodes.get(next.pop())?.deps ?? []) {
      if (seen.has(dep.pkg) || !dep.dep_kinds.some((k) => k.kind === null)) continue
      seen.add(dep.pkg)
      next.push(dep.pkg)
    }
  }
  const ours = new Set(metadata.workspace_members)
  return metadata.packages.filter((p) => seen.has(p.id) && !ours.has(p.id))
}

/** The words of the MIT licence, for a package that names it and its authors but forgot the text. */
const MIT = (who) => `Copyright (c) ${who}

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.`

/** Parts and their texts, each text kept once however many parts have it. */
export class Notices {
  parts = new Map()
  texts = []
  #at = new Map()
  #authors = new Map()
  without = []

  text(t) {
    const key = t.replace(/\s+/g, ' ')
    if (!this.#at.has(key)) { this.#at.set(key, this.texts.length); this.texts.push(t) }
    return this.#at.get(key)
  }

  /** `where`: what of Demido it is in. A part in several is listed once, with all of them. */
  add({ name, version, licence, from, where, texts, authors }) {
    const key = `${name} ${version}`
    const had = this.parts.get(key)
    if (had) { if (!had.in.includes(where)) had.in.push(where); return }
    this.parts.set(key, { name, version, licence, from, in: [where], texts: [...new Set(texts.map((t) => this.text(t)))] })
    this.#authors.set(key, authors)
  }

  /** A part that has no text of its own gets that of another part of the same project under the same licence; else the MIT
      licence with its authors; else, where the licence names nobody and is the same for all, the text another part has. */
  finish(general) {
    const project = (p) => p.from?.replace(/\.git$/, '').replace(/\/(tree|blob)\/.*$/, '').replace(/\/$/, '').toLowerCase()
    for (const [key, p] of this.parts) {
      if (p.texts.length) continue
      const kin = [...this.parts.values()].find((o) => o.texts.length && project(p) && project(o) === project(p) && o.licence === p.licence)
      if (kin) { p.texts = [...kin.texts]; continue }
      if (/\bMIT\b/.test(p.licence)) { p.texts = [this.text(MIT(this.#authors.get(key) || `the authors of ${p.name}`))]; continue }
      const name = Object.keys(general).find((l) => p.licence.includes(l))
      const text = name && this.texts.findIndex((t) => t.replace(/\s+/g, ' ').includes(general[name]))
      if (name && text >= 0) p.texts = [text]
      else this.without.push(`${p.name} ${p.version} (${p.licence || 'no licence named'})`)
    }
    return { parts: [...this.parts.values()].sort((a, b) => a.name.localeCompare(b.name, 'en') || a.version.localeCompare(b.version, 'en')), texts: this.texts }
  }
}

/** The same to read without the window. */
export function asText({ parts, texts }, says) {
  const line = '='.repeat(100)
  const by = texts.map((_, i) => parts.filter((p) => p.texts.includes(i)))
  const list = parts.map((p) => [`${p.name} ${p.version}`, p.licence, p.in.join(', '), p.from].filter(Boolean).join(' · '))
  return [says, line, `THE PARTS (${parts.length})`, line, list.join('\n'), ...texts.map((t, i) => `${line}\n${by[i].map((p) => `${p.name} ${p.version}`).join(', ')}\n${line}\n\n${t}`)].join('\n\n') + '\n'
}

function run(program, args) {
  const r = spawnSync(program, args, { cwd: root, encoding: 'utf8', maxBuffer: 512 * 1024 * 1024 })
  if (r.status !== 0) throw new Error(`${program} ${args.join(' ')} failed:\n${r.stderr || r.error}`)
  return JSON.parse(r.stdout)
}

const ownVersion = () => /^version = "(.*)"$/m.exec(readFileSync(join(root, 'core/Cargo.toml'), 'utf8'))?.[1] ?? ''

function gather() {
  const all = new Notices()
  const byHand = JSON.parse(readFileSync(join(root, 'scripts/notices.json'), 'utf8'))
  for (const [where, manifest] of [['the core', 'core/Cargo.toml'], ['WhatsApp’s helper', 'core/helpers/whatsapp/Cargo.toml'], ['the desktop app', 'apps/desktop/src-tauri/Cargo.toml']]) {
    const crates = built(run('cargo', ['metadata', '--format-version', '1', '--locked', '--manifest-path', manifest]))
    if (crates.length < 50) throw new Error(`Only ${crates.length} parts were found in ${where}: that cannot be all of them.`)
    for (const p of crates) {
      const folder = dirname(p.manifest_path)
      const texts = textsIn(folder)
      if (p.license_file && !texts.some((t) => t.path === p.license_file) && existsSync(join(folder, p.license_file))) texts.push({ path: p.license_file, text: tidy(readFileSync(join(folder, p.license_file), 'utf8')) })
      all.add({ name: p.name, version: p.version, licence: (p.license ?? '').replace(/\//g, ' OR ').replace(/ +/g, ' '), from: p.repository ?? p.homepage ?? null, where, texts: texts.map((t) => t.text), authors: p.authors.map((a) => a.replace(/ *<.*>/, '')).join(', ') })
    }
  }
  const web = Object.entries(run('pnpm', ['--filter', '@demido/web', 'licenses', 'list', '--prod', '--json']))
  if (web.reduce((n, [, list]) => n + list.length, 0) < 30) throw new Error('Too few packages of the window were found: run pnpm install first.')
  for (const [licence, list] of web) for (const p of list) for (const [i, version] of (p.versions ?? [p.version]).entries()) {
    all.add({ name: p.name, version, licence, from: p.homepage ?? null, where: 'the window', texts: textsIn(p.paths[i] ?? p.paths[0], 2).map((t) => t.text), authors: p.author })
  }
  for (const p of byHand.parts) {
    const texts = p.files.map((f) => tidy(readFileSync(join(root, f), 'utf8')))
    all.add({ name: p.name, version: p.version, licence: p.licence, from: p.from, where: p.in, texts, authors: '' })
  }
  const notices = all.finish(byHand.general)
  // Demido's own licence, first: what a person who looks here asks for before the rest.
  const { name, version } = byHand.own
  notices.parts.unshift({ name, version: version ?? ownVersion(), licence: 'GPL-3.0-or-later', from: byHand.own.from, in: [], texts: [all.text(tidy(readFileSync(join(root, 'LICENSE'), 'utf8')))] })
  return { notices, without: all.without, says: byHand.says.join('\n') }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const at = process.argv.indexOf('--out'), check = process.argv.includes('--check')
  const out = resolve(root, at > 0 ? process.argv[at + 1] : 'apps/web/dist')
  if (!check && !existsSync(join(out, 'index.html'))) { console.error(`There is no built window in ${out}: build it first (pnpm app:build).`); process.exit(2) }
  const { notices, without, says } = gather()
  if (without.length) {
    console.error(`notices: no licence text was found for ${without.length} parts. Add each to scripts/notices.json, with its text:\n  ${without.join('\n  ')}`)
    process.exit(1)
  }
  if (!check) {
    writeFileSync(join(out, 'notices.json'), JSON.stringify(notices))
    writeFileSync(join(out, 'notices.txt'), asText(notices, says))
  }
  console.log(`notices: ${notices.parts.length} parts, ${notices.texts.length} texts.`)
}
