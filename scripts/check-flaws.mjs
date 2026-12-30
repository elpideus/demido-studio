#!/usr/bin/env node
/* Checks that no part Demido is built from has a known flaw.

   Every package in the lock files (the core's, the desktop shell's, WhatsApp's helper's and the web UI's) is looked up
   at osv.dev, which gathers what RustSec and GitHub publish. It is free, asks for no account, and is told only the
   names and versions of public packages; Demido's own are left out.

     node scripts/check-flaws.mjs

   Ends with 1 when there is a flaw, and with 2 when it could not be looked up: that is not the same as none.
   A package nobody looks after any more is named, and is no failure: there may be nothing to change it for. */
import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const ASK = 'https://api.osv.dev/v1'

const LOCKS = [
  { file: 'core/Cargo.lock', what: 'the core' },
  { file: 'core/helpers/whatsapp/Cargo.lock', what: 'WhatsApp’s helper' },
  { file: 'apps/desktop/src-tauri/Cargo.lock', what: 'the desktop shell' },
  { file: 'tools/word-count/Cargo.lock', what: 'the example tool' },
  { file: 'tools/never-ends/Cargo.lock', what: 'the tool of the tests' },
  { file: 'pnpm-lock.yaml', what: 'the window' },
]

/** Flaws that were read and do not reach Demido: why, and until when that holds. After that day the check fails
    again, so that each is looked at anew. By any of the names a flaw has. */
export const READ = {
  // 'RUSTSEC-0000-0000': { until: '2027-01-31', why: 'Only when … is used, and Demido does not.' },
}

/** The packages of a Cargo.lock that come from crates.io. */
export function crates(lock) {
  return lock.split(/^\[\[package\]\]$/m).slice(1).flatMap((part) => {
    const of = (key) => part.match(new RegExp(`^${key} = "(.*)"$`, 'm'))?.[1]
    return of('source')?.includes('crates.io-index') ? [{ ecosystem: 'crates.io', name: of('name'), version: of('version') }] : []
  })
}

/** The packages of a pnpm-lock.yaml that come from the registry: `'@scope/name@1.2.3':` under `packages:`. */
export function packages(lock) {
  // pnpm keeps itself in a document of its own, before the project's.
  return lock.split(/^---$/m).flatMap((doc) => {
    const lines = doc.split('\n')
    const from = lines.indexOf('packages:')
    if (from < 0) return []
    const till = lines.findIndex((l, i) => i > from && /^\S/.test(l))
    return lines.slice(from + 1, till < 0 ? undefined : till).flatMap((l) => {
      const m = l.match(/^ {2}'?((?:@[^/@\s]+\/)?[^@\s']+)@(\d[^'():\s]*)'?:$/)
      return m ? [{ ecosystem: 'npm', name: m[1], version: m[2] }] : []
    })
  })
}

/** What a flaw's record means here: `flaw`, or `left` for a package nobody looks after any more. */
export function kindOf(record, name) {
  const said = (record.affected ?? []).filter((a) => a.package?.name === name).map((a) => a.database_specific?.informational)
  return said.length > 0 && said.every((s) => s === 'unmaintained' || s === 'notice') ? 'left' : 'flaw'
}

/** The first version without it, where the record says one. The newest of several: each line of versions has its own. */
export function mendedIn(record, name) {
  return (record.affected ?? []).filter((a) => a.package?.name === name).flatMap((a) => a.ranges ?? []).flatMap((r) => r.events ?? []).flatMap((e) => e.fixed ?? []).filter((v, i, all) => all.indexOf(v) === i)
}

/** Whether it was read, and that still holds on `today` (2026-12-30). */
export function wasRead(names, today, read = READ) {
  return names.some((n) => read[n] && read[n].until >= today)
}

/** One flaw is often listed twice, by RustSec and by GitHub: each is told once, under all its names. */
export function once(records) {
  const groups = []
  for (const record of records) {
    const names = [record.id, ...(record.aliases ?? [])]
    const known = groups.find((g) => names.some((n) => g.names.includes(n)))
    if (known) {
      known.names.push(...names.filter((n) => !known.names.includes(n)))
      known.records.push(record)
    } else groups.push({ names, records: [record] })
  }
  return groups
}

async function asked(path, body) {
  let why
  for (const wait of [0, 2, 5, 15]) {
    await new Promise((done) => setTimeout(done, wait * 1000))
    try {
      const answer = await fetch(`${ASK}${path}`, { method: body ? 'POST' : 'GET', body: body && JSON.stringify(body), signal: AbortSignal.timeout(30_000) })
      if (answer.ok) return await answer.json()
      why = `it answered ${answer.status}`
      if (answer.status < 500 && answer.status !== 429) break
    } catch (e) {
      why = e.message
    }
  }
  throw new Error(`osv.dev could not be asked: ${why}`)
}

async function main() {
  const all = new Map()
  for (const { file, what } of LOCKS) {
    const lock = readFileSync(resolve(root, file), 'utf8')
    const here = file.endsWith('.yaml') ? packages(lock) : crates(lock)
    // A lock file this script can no longer read must not pass for one without flaws.
    if (here.length === 0) throw new Error(`No package was found in ${file}.`)
    for (const p of here) {
      const key = `${p.ecosystem} ${p.name} ${p.version}`
      if (!all.has(key)) all.set(key, { ...p, in: new Set() })
      all.get(key).in.add(what)
    }
  }
  const list = [...all.values()]
  const hits = []
  for (let i = 0; i < list.length; i += 500) {
    let left = list.slice(i, i + 500).map((p) => ({ p, page: undefined }))
    while (left.length) {
      const { results } = await asked('/querybatch', { queries: left.map(({ p, page }) => ({ package: { name: p.name, ecosystem: p.ecosystem }, version: p.version, page_token: page })) })
      if (results?.length !== left.length) throw new Error('osv.dev answered for another number of packages than it was asked about.')
      results.forEach((r, n) => { for (const v of r.vulns ?? []) hits.push({ p: left[n].p, id: v.id }) })
      left = results.flatMap((r, n) => (r.next_page_token ? [{ p: left[n].p, page: r.next_page_token }] : []))
    }
  }
  const records = new Map()
  const ids = [...new Set(hits.map((h) => h.id))]
  for (let i = 0; i < ids.length; i += 8) for (const r of await Promise.all(ids.slice(i, i + 8).map((id) => asked(`/vulns/${encodeURIComponent(id)}`)))) records.set(r.id, r)

  const today = new Date().toISOString().slice(0, 10)
  const flaws = [], left = [], read = []
  for (const p of list) {
    const mine = hits.filter((h) => h.p === p).map((h) => records.get(h.id)).filter((r) => r && !r.withdrawn)
    for (const { names, records: same } of once(mine)) {
      const r = same.find((x) => x.summary) ?? same[0]
      const mended = [...new Set(same.flatMap((x) => mendedIn(x, p.name)))]
      const line = `${p.name} ${p.version} (${[...p.in].join(', ')}): ${r.summary ?? r.details?.split('\n')[0] ?? 'no summary'}\n    ${names.join(', ')}${mended.length ? `; mended in ${mended.join(', ')}` : ''}\n    https://osv.dev/${r.id}`
      if (same.every((x) => kindOf(x, p.name) === 'left')) left.push(line)
      else if (wasRead(names, today)) read.push(`${line}\n    Read: ${READ[names.find((n) => READ[n])].why}`)
      else flaws.push(line)
    }
  }
  const tell = (title, lines) => lines.length && console.log(`${title}\n${lines.map((l) => `  ${l}`).join('\n')}\n`)
  tell('Looked after by nobody any more (no failure):', left)
  tell('Read, and not reaching Demido:', read)
  tell('KNOWN FLAWS:', flaws)
  console.log(`${list.length} packages looked up: ${flaws.length} known flaw${flaws.length === 1 ? '' : 's'}, ${read.length} read, ${left.length} looked after by nobody.`)
  process.exitCode = flaws.length ? 1 : 0
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((e) => { console.error(e.message); process.exitCode = 2 })
}
