/* What a screen shows of the core's, read in one way.

   A screen that writes its own reading (an effect, a state, a list of events) forgets something sooner or later: an
   answer that comes late is shown under the wrong name, an error empties the screen, news missed while the network was
   away is never asked for again. So reading has one place, and these rules:

   - every thing read has a key that names all it depends on (the account, the chat, the topic), and an answer is kept
     under the key it was asked for, never under another;
   - one request for a key is under way at a time. Asked for again meanwhile, it is asked once more after, so a later
     answer is always the newer one;
   - an error keeps what was read before, and is told;
   - `refresh` reads again what is shown, by the start of its key, several calls joined into one;
   - when the core's news comes back after a break, everything shown is read again.

   Left out on purpose: the state of a screen (what is open, what is typed: data/drafts.ts), and an answer's text while
   it is written (data/live.ts). */
import { useEffect } from 'react'
import { create } from 'zustand'
import { coreGet, onMissed } from './core'

interface Flight { now: Promise<void>; next: Promise<void> | null; outdated: boolean }
const flights = new Map<string, Flight>()

/** Asks for something with at most one request under way per key; `land` gets each answer, in order. Asked for while
    one is under way, it is asked once more when that has landed. The promise ends when an answer that was asked for
    after this call has landed (or failed). */
export function inOrder<T>(key: string, ask: () => Promise<T>, land: (answer: T) => void, fail: (e: Error) => void): Promise<void> {
  const flying = flights.get(key)
  if (flying) return (flying.next ??= flying.now.then(() => inOrder(key, ask, land, fail)))
  const mine: Flight = { now: Promise.resolve(), next: null, outdated: false }
  flights.set(key, mine)
  const landed = (how: () => void) => {
    flights.delete(key)
    // Asked before a change made here: the answer may not have it. Asked again instead.
    if (mine.outdated) return mine.next ? undefined : inOrder(key, ask, land, fail)
    how()
  }
  mine.now = ask().then((a) => landed(() => land(a)), (e: Error) => landed(() => fail(e)))
  return mine.now
}

/** Says that something was changed here: an answer already on its way was asked for before that, and is not used. */
export function outdated(key: string) {
  const flying = flights.get(key)
  if (flying) flying.outdated = true
}

interface Kept { data?: unknown; error: string | null }
const useKept = create<Record<string, Kept>>(() => ({}))
const put = (key: string, kept: Kept) => useKept.setState({ [key]: kept })

/** What is shown somewhere right now: how to read it, and by how many. */
const shown = new Map<string, { by: number; ask: () => Promise<unknown> }>()
/** What nobody shows any more is kept this long, for a screen that is left and opened again. */
const KEEP_MS = 60_000
const leaving = new Map<string, ReturnType<typeof setTimeout>>()

function forget(key: string) {
  clearTimeout(leaving.get(key))
  leaving.delete(key)
  const { [key]: _, ...rest } = useKept.getState()
  useKept.setState(rest, true)
}

function show(key: string, ask: () => Promise<unknown>): () => void {
  clearTimeout(leaving.get(key))
  leaving.delete(key)
  const at = shown.get(key)
  shown.set(key, { by: (at?.by ?? 0) + 1, ask })
  return () => {
    const now = shown.get(key)!
    if (now.by > 1) { shown.set(key, { ...now, by: now.by - 1 }); return }
    shown.delete(key)
    leaving.set(key, setTimeout(() => forget(key), KEEP_MS))
  }
}

/** Reads one thing now, and ends when it is there. Nothing happens for a key nobody shows. */
export function readNow(key: string): Promise<void> {
  const at = shown.get(key)
  if (!at) return Promise.resolve()
  return inOrder(key, at.ask, (data) => put(key, { data, error: null }), (e) => put(key, { ...useKept.getState()[key], error: e.message }))
}

/** Reads again now everything shown whose key starts with this, and ends when all of it is there. */
export const readAll = (prefix: string): Promise<void> => Promise.all([...shown.keys()].filter((key) => key.startsWith(prefix)).map(readNow)).then(() => {})

/** The keys shown somewhere right now that start with this. */
export const shownKeys = (prefix: string): string[] => [...shown.keys()].filter((key) => key.startsWith(prefix))

/** Several pieces of news about one thing come together (a message, its receipt, its reaction): read once for all. */
const GATHER_MS = 50
const wanted = new Set<string>()
let gathering: ReturnType<typeof setTimeout> | null = null

/** Reads again, in a moment, everything shown whose key starts with this. What is kept but not shown is let go. */
export function refresh(prefix: string) {
  wanted.add(prefix)
  gathering ??= setTimeout(() => {
    gathering = null
    const starts = [...wanted]
    wanted.clear()
    for (const key of Object.keys(useKept.getState())) if (!shown.has(key) && starts.some((s) => key.startsWith(s))) forget(key)
    for (const key of [...shown.keys()]) if (starts.some((s) => key.startsWith(s))) void readNow(key)
  }, GATHER_MS)
}
onMissed(() => refresh(''))

/** What is known of a key now, outside of a component. */
export const known = <T,>(key: string) => useKept.getState()[key]?.data as T | undefined

/** Changes what is shown of a key here, before the core is asked again: a message just sent, one just deleted. */
export function change<T>(key: string, how: (was: T | undefined) => T | undefined) {
  outdated(key)
  const was = useKept.getState()[key]
  const data = how(was?.data as T | undefined)
  if (data !== was?.data) put(key, { data, error: was?.error ?? null })
}

/** One thing of the core's, kept right while it is shown. `key` names it (`null`: nothing yet), and is its path unless
    `ask` says how else it is read; `ask` may depend on nothing the key does not name. `data` is undefined until the
    first answer; with an `error`, it is what was read before. */
export function useRead<T>(key: string | null, ask?: () => Promise<T>): { data: T | undefined; error: string | null; again: () => Promise<void> } {
  const kept = useKept((s) => (key === null ? undefined : s[key]))
  useEffect(() => {
    if (key === null) return
    const stop = show(key, ask ?? (() => coreGet<T>(key)))
    void readNow(key)
    return stop
    // `ask` belongs to the key it came with: a new one for the same key asks the same.
  }, [key])
  return { data: kept?.data as T | undefined, error: kept?.error ?? null, again: () => (key === null ? Promise.resolve() : readNow(key)) }
}

/** One thing read from the core by its path, once the core is known to be there. */
export function useCoreData<T>(path: string, ready: boolean): { data: T | null; error: string | null; again: () => void } {
  const { data, error } = useRead<T>(ready ? path : null)
  // The core keeps some answers for a few seconds. "Again" is a person asking to look now, so it says so.
  const again = () => void inOrder(path, () => coreGet<T>(`${path}${path.includes('?') ? '&' : '?'}fresh=true`), (d) => put(path, { data: d, error: null }), (e) => put(path, { ...useKept.getState()[path], error: e.message }))
  return { data: data ?? null, error, again }
}
