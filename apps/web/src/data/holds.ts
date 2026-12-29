/* What a window holds that would be lost, or left unsent, if something other than the person closed it (DECISIONS I44).

   A model may close windows of Demido when the person asks. It must never cost them anything, so each part of a window
   that keeps something says so here: a box with words in it, files that wait to be sent, a recording, a call. What nobody
   says is seen all the same: a field that was typed in and is not empty holds its words. A window with any of it stays. */
import { createContext, useContext, useEffect, useRef } from 'react'

/** `app`: one of the person's own apps, whose page Demido cannot look into. The core has a sentence for each. */
export type Held = 'typed' | 'files' | 'recording' | 'call' | 'talk' | 'app'

/** The window something is drawn in, by its id. `null`: it is in none (the desktop itself). */
export const HoldContext = createContext<string | null>(null)

const parts = new Map<string, Set<() => Held | null>>()
/** The fields typed in, by window. A field that is gone from the page took its words with it already. */
const fields = new Map<string, Set<Element>>()

/** A part of a window says what it holds, when it is asked. Gives back how it stops. */
export function holdsIn(win: string, says: () => Held | null): () => void {
  const all = parts.get(win) ?? new Set()
  parts.set(win, all.add(says))
  return () => { all.delete(says); if (!all.size && parts.get(win) === all) parts.delete(win) }
}

/** The same for a component: `says` is asked when it matters, and not before. */
export function useHolds(says: () => Held | null) {
  const win = useContext(HoldContext)
  const now = useRef(says)
  now.current = says
  useEffect(() => (win === null ? undefined : holdsIn(win, () => now.current())), [win])
}

/** What is typed only to look for something is nobody's loss. `data-holds`: an editor that says itself what is not saved. */
const NO_LOSS = '[type="search"], [role="searchbox"], [data-holds], [data-askbox]'
const TYPED = 'textarea, select, [contenteditable="true"], input:not([type="checkbox"], [type="radio"], [type="range"], [type="color"], [type="button"])'

/** Something was typed in a window. */
export function typedIn(win: string, at: EventTarget | null) {
  const field = (at as Element | null)?.closest?.(TYPED)
  if (!field || field.closest(NO_LOSS)) return
  const all = fields.get(win) ?? new Set()
  for (const f of all) if (!f.isConnected) all.delete(f)
  fields.set(win, all.add(field))
}
const wordsIn = (f: Element) => ('value' in f ? String(f.value) : (f.textContent ?? '')).trim()

/** What keeps a window open, or null when nothing would be lost. */
export function heldBy(win: string): Held | null {
  for (const says of parts.get(win) ?? []) { const held = says(); if (held) return held }
  return [...(fields.get(win) ?? [])].some((f) => f.isConnected && wordsIn(f)) ? 'typed' : null
}
