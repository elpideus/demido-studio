/* What a person has typed and not sent or saved yet, kept until it is.

   A message box that keeps its words in its own state loses them when it is drawn for something else, when the page is
   read again, when a send fails after the person moved on. So the words live here, under the name of what they are for
   (a session, a chat of an account, a note, a mail), and are written to this browser's storage a moment after the last
   key: a box reads and writes its own name's words and no other's, wherever it is drawn. Never sent anywhere from
   here: what is typed in this browser stays in it. */
import { useCallback, useSyncExternalStore } from 'react'
import { useHolds } from './holds'

const PLACE = 'demido.draft.'
const WRITE_MS = 300

/** What is known of each name: read from storage once, then this is the truth. `undefined`: nothing is typed. */
const drafts = new Map<string, unknown>()
const listeners = new Map<string, Set<() => void>>()
const writing = new Map<string, ReturnType<typeof setTimeout>>()
let full = false

function read(name: string): unknown {
  if (drafts.has(name)) return drafts.get(name)
  let kept: unknown
  try {
    const text = localStorage.getItem(PLACE + name)
    kept = text === null ? undefined : JSON.parse(text)
  } catch { /* no storage, or not something this window wrote: nothing is typed */ }
  drafts.set(name, kept)
  return kept
}

/** Where that there is no room is said: given by the window as it starts, since the notices themselves read from here. */
let sayFull: (text: string) => void = () => {}
export const whenFull = (say: (text: string) => void) => { sayFull = say }

function write(name: string) {
  clearTimeout(writing.get(name))
  writing.delete(name)
  const now = drafts.get(name)
  try {
    if (now === undefined) localStorage.removeItem(PLACE + name)
    else localStorage.setItem(PLACE + name, JSON.stringify(now))
    full = false
  } catch {
    // Said once: the words are still in the box, and only a page read again would lose them.
    if (!full) sayFull('This browser has no room to keep what you type. It is lost if you close the page before you send it.')
    full = true
  }
}

function put(name: string, now: unknown) {
  drafts.set(name, now)
  clearTimeout(writing.get(name))
  writing.set(name, setTimeout(() => write(name), WRITE_MS))
  listeners.get(name)?.forEach((l) => l())
}

const writeAll = () => { for (const name of [...writing.keys()]) write(name) }
if (typeof window !== 'undefined') {
  // The page is about to go, or may be put away for good without another word (a phone does that).
  window.addEventListener('pagehide', writeAll)
  document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'hidden') writeAll() })
  // Typed or sent in another tab of this browser. Words being typed here are not taken away by it.
  window.addEventListener('storage', (e) => {
    const name = e.key?.startsWith(PLACE) ? e.key.slice(PLACE.length) : null
    if (name === null || writing.has(name)) return
    drafts.delete(name)
    listeners.get(name)?.forEach((l) => l())
  })
}

const same = (a: unknown, b: unknown) => a === b || JSON.stringify(a) === JSON.stringify(b)

/** The words kept under a name, or `none` when nothing is typed. `none` is what the box holds when it is empty. */
export function draftOf<T>(name: string, none: T): T {
  const kept = read(name)
  return kept === undefined ? none : (kept as T)
}

/** Keeps the words, or lets go of them when they are the same as `none`. */
export function setDraft<T>(name: string, none: T, next: T | ((was: T) => T)) {
  const was = draftOf(name, none)
  const now = typeof next === 'function' ? (next as (was: T) => T)(was) : next
  if (now === was) return
  put(name, same(now, none) ? undefined : now)
}

/** Lets go of what is kept under a name: it was sent, saved, or thrown away by the person. */
export function dropDraft(name: string) {
  if (read(name) !== undefined || writing.has(name)) put(name, undefined)
  // At once: a page read again right after a message was sent must not offer it a second time.
  write(name)
}

/** Every name that starts with this and has words kept, also from before this page was opened. */
export function draftNames(start: string): string[] {
  const names = new Set([...drafts].filter(([, v]) => v !== undefined).map(([n]) => n))
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const name = localStorage.key(i)
      if (name?.startsWith(PLACE) && !drafts.has(name.slice(PLACE.length))) names.add(name.slice(PLACE.length))
    }
  } catch { /* no storage: only what was typed in this page */ }
  return [...names].filter((n) => n.startsWith(start))
}

/** The words of one box: what is typed in it, and how it is changed. `none` must be the same value each time. */
export function useDraft<T>(name: string, none: T): [T, (next: T | ((was: T) => T)) => void] {
  const listen = useCallback((l: () => void) => {
    const all = listeners.get(name) ?? new Set()
    listeners.set(name, all.add(l))
    return () => { all.delete(l); if (!all.size && listeners.get(name) === all) listeners.delete(name) }
  }, [name])
  const words = useSyncExternalStore(listen, () => draftOf(name, none))
  // The window it is typed in is not closed over it by a model.
  useHolds(() => (read(name) === undefined ? null : 'typed'))
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const change = useCallback((next: T | ((was: T) => T)) => setDraft(name, none, next), [name])
  return [words, change]
}

/** Words put after others in a box, on a line of their own when there were some. */
export const under = (was: string, more: string) => (was.trim() ? `${was.trimEnd()}\n\n${more}` : more)
/** Words that could not be sent, back in their box: before what was typed since. */
export const back = (unsent: string, since: string) => (since.trim() ? `${unsent.trimEnd()}\n\n${since}` : unsent)
