/* What is in a folder and in the folders opened inside it, kept as it is on disk: read when it is first shown, read again
   when the core says that something changed, and sorted as the person likes. And the search by name, through a folder and all
   the folders in it. */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { listNotes } from '@/data/places'
import { listFolder, useFolderTick, type FolderEntry, type Listing } from '@/data/session-files'
import { entryAt, kindOf, nameOf, parentOf } from './kinds'
import type { TreeRow } from './rows'

export type By = 'name' | 'changed' | 'size' | 'kind'
export interface Order { by: By; down: boolean }

const names = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' })
/** Folders first; then by what was asked for, and by name where that is the same. "Day 2" stands before "Day 10". */
export function sorted(entries: FolderEntry[], { by, down }: Order): FolderEntry[] {
  const way = down ? -1 : 1
  const kinds = by === 'kind' ? new Map(entries.map((e) => [e, kindOf(e)])) : null
  return [...entries].sort((a, b) => {
    if ((a.kind === 'folder') !== (b.kind === 'folder')) return a.kind === 'folder' ? -1 : 1
    const first = by === 'size' ? a.size - b.size : by === 'changed' ? (a.modified ?? 0) - (b.modified ?? 0) : by === 'kind' ? names.compare(kinds!.get(a)!, kinds!.get(b)!) : 0
    return (first || names.compare(a.name, b.name)) * way
  })
}

export interface FileRow extends TreeRow { entry: FolderEntry; /** The folder a found thing is in. */ inside?: string }

type Got = { listing: Listing | null; problem: string | null }

/** A folder and the folders open in it. `null` rows: not read yet. */
export function useFolder(where: string, path: string, hidden: boolean, order: Order) {
  const tick = useFolderTick(where)
  const [got, setGot] = useState<{ of: string; all: Record<string, Got> }>({ of: '', all: {} })
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set())
  const of = `${where}\u0000${hidden}`
  // What was read of another place is not this one's.
  const all = got.of === of ? got.all : {}
  const wanted = useMemo(() => [path, ...[...open].filter((p) => p !== path && (!path || p.startsWith(`${path}/`)))], [path, open])
  // Each folder's newest question has the say: an older answer that comes late is let go.
  const asked = useRef<Record<string, number>>({})
  const ofNow = useRef(of)
  ofNow.current = of
  const read = useCallback((paths: string[]) => {
    for (const p of paths) {
      const mine = (asked.current[p] ?? 0) + 1
      asked.current[p] = mine
      listFolder(where, p, hidden).then((listing) => ({ listing, problem: null }), (e: Error) => ({ listing: null, problem: e.message })).then((g: Got) => {
        if (asked.current[p] === mine && ofNow.current === of) setGot((was) => ({ of, all: { ...(was.of === of ? was.all : {}), [p]: g } }))
      })
    }
  }, [where, hidden, of])
  const key = wanted.join('\u0000')
  useEffect(() => {
    if (!where) return
    read(wanted)
    // The core watches a folder for a minute after it is listed: listed again before that ends, so it stays watched.
    const keep = window.setInterval(() => read(wanted), 45_000)
    return () => window.clearInterval(keep)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [read, key, tick])
  const here = all[path]
  const rows = useMemo(() => {
    if (!here?.listing) return null
    const out: FileRow[] = []
    const add = (list: FolderEntry[], depth: number) => {
      for (const e of sorted(list, order)) {
        const isOpen = e.kind === 'folder' && open.has(e.path)
        out.push({ key: e.path, name: e.name, depth, folder: e.kind === 'folder', open: isOpen, entry: e })
        const inside = isOpen ? all[e.path]?.listing : null
        if (inside) add(inside.entries, depth + 1)
      }
    }
    add(here.listing.entries, 0)
    return out
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [here, got, open, order.by, order.down])
  const fold = useCallback((p: string, on: boolean) => setOpen((was) => { const next = new Set(was); if (on) next.add(p); else next.delete(p); return next }), [])
  return { rows, listing: here?.listing ?? null, problem: here?.problem ?? null, fold, open, again: () => read(wanted) }
}

/* ───────── the search by name ───────── */

const MOST_FOLDERS = 400, MOST_FOUND = 500, AT_ONCE = 6

/** Every word is in the name (or, with a "/" in it, in the path). */
function fits(e: FolderEntry, words: string[]): boolean {
  const name = e.name.toLocaleLowerCase(), path = e.path.toLocaleLowerCase()
  return words.every((w) => (w.includes('/') ? path : name).includes(w))
}
export const wordsOf = (q: string) => q.toLocaleLowerCase().split(/\s+/).filter(Boolean)

/** Things by their name, in a folder and all the folders in it: near ones first. What was read for one search serves the
    next letters of it. `more`: there are folders it has not looked in. */
export function useSearch(where: string, vault: string | null, path: string, q: string, hidden: boolean) {
  const [state, setState] = useState<{ of: string; seen: FolderEntry[]; busy: boolean; more: boolean }>({ of: '', seen: [], busy: false, more: false })
  const words = useMemo(() => wordsOf(q), [q])
  const on = words.length > 0
  const of = `${where}\u0000${path}\u0000${hidden}`
  useEffect(() => {
    if (!on) { setState({ of: '', seen: [], busy: false, more: false }); return }
    let alive = true
    const seen: FolderEntry[] = []
    const tell = (busy: boolean, more: boolean) => { if (alive) setState({ of, seen: [...seen], busy, more }) }
    tell(true, false)
    const walk = async () => {
      let line = [path], looked = 0
      while (line.length && alive && looked < MOST_FOLDERS) {
        const now = line.slice(0, AT_ONCE)
        line = line.slice(now.length)
        looked += now.length
        for (const l of await Promise.all(now.map((p) => listFolder(where, p, hidden).catch(() => null)))) {
          if (!l) continue
          seen.push(...l.entries)
          line.push(...l.entries.filter((e) => e.kind === 'folder').map((e) => e.path))
        }
        if (looked % (AT_ONCE * 4) === 0 || looked === 1) tell(true, false)
      }
      tell(false, line.length > 0)
    }
    // A vault knows all its files: nothing is walked through.
    const known = async () => {
      const got = await listNotes(vault!)
      const at = path && `${path}/`
      seen.push(...got.notes.filter((n) => n.path.startsWith(at)).map((n) => ({ ...entryAt(n.path), size: n.size, modified: n.modified })), ...got.files.filter((f) => f.startsWith(at)).map(entryAt))
      const folders = new Set<string>()
      for (const e of [...seen]) for (let p = parentOf(e.path); p && p !== path && !folders.has(p); p = parentOf(p)) folders.add(p)
      seen.push(...[...folders].map((p): FolderEntry => ({ name: nameOf(p), path: p, kind: 'folder', shown_as: null, size: 0, modified: null })))
      tell(false, false)
    }
    void (vault ? known().catch(walk) : walk())
    return () => { alive = false }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [on, of, vault])
  const rows = useMemo((): FileRow[] | null => {
    if (!on) return null
    if (state.of !== of) return []
    const first = words[0]!
    const rank = (e: FolderEntry) => (e.name.toLocaleLowerCase().startsWith(first) ? 0 : 1)
    return state.seen.filter((e) => fits(e, words))
      .sort((a, b) => rank(a) - rank(b) || a.path.split('/').length - b.path.split('/').length || names.compare(a.name, b.name))
      .slice(0, MOST_FOUND)
      .map((e) => ({ key: e.path, name: e.name, depth: 0, folder: e.kind === 'folder', entry: e, inside: parentOf(e.path).slice(path ? path.length + 1 : 0) }))
  }, [on, state, of, words, path])
  return { rows, words, busy: on && (state.busy || state.of !== of), more: state.more }
}
