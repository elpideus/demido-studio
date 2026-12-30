/* What is in a folder and in the folders opened inside it, as the core sorts it: all of it, however much that is. Its first part
   is drawn as soon as it is there; the rest follows. It is asked about again when the core says that something changed, and read
   again only if it did. And the search, through a folder and all the folders in it, by name and by what is written. */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { searchFiles, type FoundLine } from '@/data/files'
import { listFolder, useFolderTick, type By, type FolderEntry, type Listing, type Order } from '@/data/session-files'
import { parentOf } from './kinds'
import type { TreeRow } from './rows'

export type { By, Order }
/** `inside`: the folder a found thing is in. `said`: a line of it that has what was looked for; `n`: how many it has. */
export interface FileRow extends TreeRow { entry: FolderEntry; inside?: string; said?: FoundLine; n?: number }

/** So many are asked for after the first part: a folder of a hundred thousand comes in a few answers. */
const THEN = 20_000
/** The core lets go of a reading when others are kept: the folder is read again from the start, but not for ever. */
const TRIES = 3

/** Reads a folder whole, and tells each part of it as it comes. `null`: nothing changed since `was`. */
async function readWhole(where: string, path: string, hidden: boolean, order: Order, was: string | undefined, told: (l: Listing) => void, alive: () => boolean): Promise<Listing | null> {
  for (let tries = 1; ; tries++) {
    let all = await listFolder(where, path, hidden, { ...order, mark: tries === 1 ? was : undefined })
    if (all.same) return null
    if (all.more) told(all)
    while (all.more && alive()) {
      const next: Listing = await listFolder(where, path, hidden, { ...order, from: all.entries.length, most: THEN, mark: all.mark })
      if (next.mark !== all.mark && tries < TRIES) break
      all = { ...next, entries: [...all.entries, ...next.entries], more: next.entries.length ? next.more : 0 }
      if (!all.more) return all
      told(all)
    }
    if (!all.more || !alive()) return all
  }
}

interface Got { listing: Listing | null; problem: string | null; /** How it was asked for. */ how: string; /** All of it is here. */ whole: boolean }

/** A folder and the folders open in it. `null` rows: not read yet. */
export function useFolder(where: string, path: string, hidden: boolean, order: Order) {
  const tick = useFolderTick(where)
  const [got, setGot] = useState<{ of: string; all: Record<string, Got> }>({ of: '', all: {} })
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set())
  const of = `${where}\u0000${hidden}`, how = `${order.by} ${order.down}`
  // What was read of another place is not this one's.
  const all = got.of === of ? got.all : {}
  const now = useRef({ of, how, all })
  now.current = { of, how, all }
  const wanted = useMemo(() => [path, ...[...open].filter((p) => p !== path && (!path || p.startsWith(`${path}/`)))], [path, open])
  // Each folder's newest question has the say: an older answer that comes late is let go.
  const asked = useRef<Record<string, number>>({})
  const read = useCallback((paths: string[]) => {
    for (const p of paths) {
      const mine = (asked.current[p] ?? 0) + 1
      asked.current[p] = mine
      const alive = () => asked.current[p] === mine && now.current.of === of
      const put = (g: Got) => { if (alive()) setGot((was) => ({ of, all: { ...(was.of === of ? was.all : {}), [p]: g } })) }
      const was = now.current.all[p], known = was?.whole && was.how === how ? was.listing?.mark : undefined
      // A folder that is shown whole stays so until all of it is here again; a new one is shown from its first part on.
      readWhole(where, p, hidden, { by: order.by, down: order.down }, known, (l) => { if (!now.current.all[p]?.listing || !now.current.all[p]?.whole) put({ listing: l, problem: null, how, whole: false }) }, alive)
        .then((l) => { if (l) put({ listing: l, problem: null, how, whole: true }) }, (e: Error) => put({ listing: null, problem: e.message, how, whole: false }))
    }
  }, [where, hidden, of, how, order.by, order.down])
  const key = wanted.join('\u0000')
  useEffect(() => {
    if (!where) return
    read(wanted)
    // The core watches a folder for a minute after it is listed: listed again before that ends, so it stays watched.
    const keep = window.setInterval(() => read(wanted), 45_000)
    return () => window.clearInterval(keep)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [read, key, tick])
  useEffect(() => () => { asked.current = {} }, [])
  const here = all[path]
  const rows = useMemo(() => {
    if (!here?.listing) return null
    const out: FileRow[] = []
    const add = (list: FolderEntry[], depth: number) => {
      for (const e of list) {
        const isOpen = e.kind === 'folder' ? open.has(e.path) : undefined
        out.push({ key: e.path, name: e.name, depth, folder: e.kind === 'folder', open: isOpen, entry: e })
        const inside = isOpen ? all[e.path]?.listing : null
        if (inside) add(inside.entries, depth + 1)
      }
    }
    add(here.listing.entries, 0)
    return out
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [here, got, open])
  const fold = useCallback((p: string, on: boolean) => setOpen((was) => { const next = new Set(was); if (on) next.add(p); else next.delete(p); return next }), [])
  return { rows, listing: here?.listing ?? null, problem: here?.problem ?? null, /** How many are still to come. */ coming: here?.listing && !here.whole ? here.listing.more : 0, fold, open, again: () => read(wanted) }
}

/* ───────── the search ───────── */

/** The words to mark in what was found: not those it must not have. A phrase in quotes is one. */
export const wordsOf = (q: string) => [...q.matchAll(/(-?)"([^"]*)"?|(\S+)/g)].filter((m) => !m[1] && !m[3]?.startsWith('-')).map((m) => (m[2] ?? m[3] ?? '').toLocaleLowerCase()).filter(Boolean)

/** A folder of thousands of hits is drawn as it comes, a few times a second. */
const DRAW_MS = 120
export interface Found { entry: FolderEntry; by_name: boolean; lines: FoundLine[]; matches: number }
export interface Searching {
  /** `null`: nothing is looked for. */
  rows: FileRow[] | null
  words: string[]
  busy: boolean
  /** How many files it looked at, and the folder it is in. */
  looked: number
  at: string
  /** Why it ended: everything was looked at, or it was not (`stopped`: the person's own word). */
  over: 'all' | 'many' | 'time' | 'files' | 'stopped' | null
  problem: string | null
  stop: () => void
  /** Goes on for as long as it takes. */
  longer: () => void
  /** Shows the lines of a found file, or puts them away. */
  fold: (path: string, open: boolean) => void
}

const fold = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').toLocaleLowerCase()
/** Things by their name, in a folder and all the folders in it, those whose name begins so and near ones first; and with
    `within`, the files that have it written in them, with where. */
export function useSearch(where: string, path: string, q: string, hidden: boolean, within: boolean): Searching {
  const [state, setState] = useState<{ of: string; found: Found[]; busy: boolean; looked: number; at: string; over: Searching['over']; problem: string | null }>({ of: '', found: [], busy: false, looked: 0, at: '', over: null, problem: null })
  const [far, setFar] = useState('')
  const [shut, setShut] = useState<ReadonlySet<string>>(new Set())
  const words = useMemo(() => wordsOf(q), [q])
  const on = q.trim().length > 0 && words.length > 0
  const of = `${where}\u0000${path}\u0000${hidden}\u0000${within}\u0000${q.trim()}`
  const longer = far === of
  const stop = useRef<(() => void) | null>(null)
  useEffect(() => {
    if (!on || !where) { setState((s) => (s.of ? { of: '', found: [], busy: false, looked: 0, at: '', over: null, problem: null } : s)); return }
    const ends = new AbortController()
    let found: Found[] = [], looked = 0, at = '', over: Searching['over'] = null, drawn: number | undefined
    const tell = (busy: boolean, problem: string | null = null) => { window.clearTimeout(drawn); drawn = undefined; setState({ of, found, busy, looked, at, over, problem }) }
    stop.current = () => { ends.abort(); over = 'stopped'; tell(false) }
    // A word that is still being typed is not looked for.
    const begin = window.setTimeout(() => {
      tell(true)
      searchFiles(where, path, q.trim(), { inside: within, hidden, longer }, (all) => {
        for (const s of all) {
          if ('found' in s) found = [...found, s.found]
          else if ('looked' in s) { looked = s.looked.files; at = s.looked.folder } else { looked = s.over.files; over = s.over.why }
        }
        drawn ??= window.setTimeout(() => tell(over === null), DRAW_MS)
      }, ends.signal).then(() => tell(false), (e: Error) => { if (!ends.signal.aborted) tell(false, e.message) })
    }, 180)
    return () => { window.clearTimeout(begin); window.clearTimeout(drawn); stop.current = null; ends.abort() }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [on, of, longer])
  const rows = useMemo((): FileRow[] | null => {
    if (!on) return null
    if (state.of !== of) return []
    const first = fold(words[0]!)
    const rank = (f: Found) => (!f.by_name ? 2 : fold(f.entry.name).startsWith(first) ? 0 : 1)
    const deep = (f: Found) => f.entry.path.split('/').length
    return [...state.found].sort((a, b) => rank(a) - rank(b) || (a.by_name ? deep(a) - deep(b) : 0)).flatMap(({ entry: e, lines, matches }): FileRow[] => {
      const open = lines.length > 0 && !shut.has(e.path)
      return [{ key: e.path, name: e.name, depth: 0, folder: e.kind === 'folder', open: lines.length ? open : undefined, entry: e, inside: parentOf(e.path).slice(path ? path.length + 1 : 0), n: matches || undefined },
        ...(open ? lines.map((said, i): FileRow => ({ key: `${e.path}\u0000${i}`, name: `${said.before}${said.hit}${said.after}`, depth: 1, folder: false, entry: e, said })) : [])]
    })
  }, [on, state, of, words, path, shut])
  return {
    rows, words, busy: on && (state.busy || state.of !== of), looked: state.of === of ? state.looked : 0, at: state.of === of ? state.at : '', over: state.of === of ? state.over : null, problem: state.of === of ? state.problem : null,
    stop: () => stop.current?.(), longer: () => setFar(of), fold: (key, open) => setShut((was) => { const next = new Set(was); if (open) next.delete(key); else next.add(key); return next }),
  }
}
