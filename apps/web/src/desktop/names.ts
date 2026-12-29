/* What is meant by a name, when a model asks for a window or a place of Demido (DECISIONS I42).

   Nothing the model writes is ever used as an address. A name is looked up among what this Demido has: the windows open
   (by their numbers), its apps, the person's sessions, the parts of Settings. What is found has its own address, and what
   is not found is not opened. */
import { allFeatures } from '@/app/registry'
import { answers, plain } from '@/data/find'
import { useReal } from '@/data/real-sessions'
import { useSettings } from '@/data/settings'
import { GROUPS } from '@/features/settings/plan'
import { entries, entryOf, type Entry } from './entries'
import { ALSO } from './launcher'
import { useDesk, type Win } from './store'

/** A window that is open, or a place to open one at. */
export type Meant = { win: Win } | { path: string } | 'several' | null

/* Windows have numbers for a model, each its own for as long as this page is open: one that is closed takes its number
   with it, so that an old number never means another window. */
const numbers = new Map<string, number>()
export function numberOf(win: string): number {
  if (!numbers.has(win)) numbers.set(win, numbers.size + 1)
  return numbers.get(win)!
}

/** Words round the one that is meant: "my mail app", "the settings window". */
const LITTLE = new Set('a an the this that my our your open please demido'.split(' '))
const KIND = new Set('app application window screen'.split(' '))
const one = (w: string) => (w.length > 3 && w.endsWith('s') ? w.slice(0, -1) : w)
const wordsOf = (s: string) => plain(s).split(/[^\p{L}\p{N}]+/u).filter(Boolean)
/** A name without what is round it, each word as one of its kind: "my charts" is "chart". */
function bare(s: string): string[] {
  const all = wordsOf(s).map(one), own = all.filter((w) => !LITTLE.has(w)), kept = own.filter((w) => !KIND.has(w))
  return kept.length ? kept : own.length ? own : all
}
const same = (a: string[], b: string[]) => a.length === b.length && a.every((w, i) => w === b[i])

/** The window a model means by an app: the one in front of those it has, one inside Demido before one taken out. */
export function windowOf(e: Entry, taken: ReadonlySet<string> = new Set()): Win | undefined {
  const all = entries()
  return [...useDesk.getState().wins]
    .filter((w) => !w.view && !taken.has(w.id) && entryOf(w, all)?.key === e.key)
    .sort((a, b) => Number(Boolean(a.out)) - Number(Boolean(b.out)) || b.z - a.z)[0]
}

/** One of several things, when it is the only one, or the only one with a window open. */
function only<T>(found: T[], open: (x: T) => boolean): T | 'several' | null {
  if (found.length < 2) return found[0] ?? null
  const up = found.filter(open)
  return up.length === 1 ? up[0] : 'several'
}

/** `taken`: windows already given a place in the same go ("two sessions side by side" are two windows). */
export function meant(name: string, taken: ReadonlySet<string> = new Set()): Meant {
  const wins = useDesk.getState().wins
  const number = /^(?:window |number |no\.? ?|#)?(\d+)$/i.exec(name.trim())?.[1]
  const byNumber = number && wins.find((w) => numbers.get(w.id) === Number(number))
  if (byNumber) return { win: byNumber }

  // An address is no name of anything, also not one of Demido's own.
  if (/^\s*[/\\#]|:\/\//.test(name)) return null
  const words = bare(name)
  if (!words.length) return null
  const all = entries()
  const at = (e: Entry | 'several' | null): Meant => {
    if (e === null || e === 'several') return e
    const win = windowOf(e, taken)
    return win ? { win } : { path: e.path }
  }
  const isOpen = (e: Entry) => Boolean(windowOf(e))
  const feature = (e: Entry) => allFeatures().find((f) => f.id === e.app)
  const titled = all.filter((e) => same(bare(e.title), words) || same(bare(e.key.split('/').at(-1)!), words) || (!feature(e)?.nav && !e.key.includes('/') && same(bare(e.app), words)))
  if (titled.length) return at(only(titled, isOpen))

  // What is a window without being an app, by the one word for it: "Demido", "the talk", "the call", "the picture".
  const shown = wins.filter((w) => w.view && !taken.has(w.id) && words.length === 1 && (w.view.kind === words[0] || (w.view.kind === 'demido' && words[0] === 'talk'))).sort((a, b) => b.z - a.z)[0]
  if (shown) return { win: shown }

  const sessions = useReal.getState().list ?? []
  const session = (found: typeof sessions): Meant => {
    const winOf = (id: string) => wins.find((w) => w.path.split(/[?#]/)[0] === `/sessions/${id}`)
    const s = only(found, (x) => Boolean(winOf(x.id)))
    if (s === null || s === 'several') return s
    const win = winOf(s.id)
    return win ? { win } : { path: `/sessions/${s.id}` }
  }
  const named = sessions.filter((s) => same(bare(s.title), words))
  if (named.length) return session(named)

  // "settings appearance", "the voice settings": a part of Settings.
  const part = words.filter((w) => w !== 'setting')
  const known = useSettings.getState().sections
  const category = part.length ? GROUPS.flatMap((g) => g.categories).find((c) => same(bare(c.id), part) || same(bare(c.title ?? known.find((s) => s.id === c.id)?.title ?? c.id), part)) : undefined
  const inIt = (path: string): Meant => { const win = wins.find((w) => !taken.has(w.id) && (w.path === path || w.path.startsWith(`${path}/`))); return win ? { win } : { path } }
  if (category && part.length < words.length) return inIt(`/settings/${category.id}`)

  // What else people call an app: "mail", "chart", "notes".
  const other = all.filter((e) => { const has = new Set([...bare(e.title), ...(ALSO[e.key] ?? '').split(' ').map(one)]); return words.every((w) => has.has(w)) })
  if (other.length) return at(only(other, isOpen))
  if (category) return inIt(`/settings/${category.id}`)

  return words.join('').length < 3 ? null : session(sessions.filter((s) => answers(name, s.title)))
}
