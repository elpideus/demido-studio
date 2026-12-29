/* What this window keeps of the person's own browsing: the pages they were on, and their bookmarks. Only of their own tabs,
   and never of Private. */
import { create } from 'zustand'
import type { TabFacts } from '@/data/browser'
import { answers, score } from '@/data/find'
import { host, readable } from './words'

export interface Visit { address: string; title: string; at: number; times: number }
export interface Bookmark { address: string; title: string }

const VISITS = 'demido.browser.visited', MARKS = 'demido.browser.bookmarks', MOST = 1000
const read = <T extends { address: string }>(key: string): T[] => {
  try { const got: unknown = JSON.parse(localStorage.getItem(key) ?? '[]'); return Array.isArray(got) ? got.filter((x) => typeof x?.address === 'string') : [] } catch { return [] }
}
const write = (key: string, list: unknown[]) => { try { localStorage.setItem(key, JSON.stringify(list)) } catch { /* only for as long as the window is open, then */ } }

export const useKept = create<{ visits: Visit[]; bookmarks: Bookmark[] }>(() => ({ visits: read<Visit>(VISITS), bookmarks: read<Bookmark>(MARKS) }))
const visits = (list: Visit[]) => { useKept.setState({ visits: list }); write(VISITS, list) }
const bookmarks = (list: Bookmark[]) => { useKept.setState({ bookmarks: list }); write(MARKS, list) }

// Another window of Demido keeps the same lists.
if (typeof window !== 'undefined') window.addEventListener('storage', (e) => {
  if (e.key === VISITS) useKept.setState({ visits: read(VISITS) })
  if (e.key === MARKS) useKept.setState({ bookmarks: read(MARKS) })
})

/** A part of a page is the page. */
const whole = (address: string) => address.replace(/#.*$/, '')
const isPage = (address: string) => /^https?:/.test(address)

/** The person is on a page. `again`: they were on it already, and only its title is new. */
export function wasOn(page: TabFacts, again = false) {
  const address = whole(page.address)
  if (!isPage(address)) return
  const all = useKept.getState().visits
  const before = all.find((v) => v.address === address)
  visits([{ address, title: page.title || before?.title || '', at: Date.now(), times: (before?.times ?? 0) + (again && before ? 0 : 1) }, ...all.filter((v) => v !== before)].slice(0, MOST))
}
export const forgetVisit = (address: string) => visits(useKept.getState().visits.filter((v) => v.address !== address))
/** Forgets the pages they were on since a moment; without one, all of them. */
export const forgetVisits = (since = 0) => visits(useKept.getState().visits.filter((v) => v.at < since))

export const isMarked = (list: Bookmark[], address: string) => list.some((b) => b.address === whole(address))
/** Keeps a page as a bookmark, or takes it off. Whether it is one now. */
export function mark(page: Bookmark): boolean {
  const address = whole(page.address), all = useKept.getState().bookmarks
  const on = !isMarked(all, address)
  bookmarks(on ? [...all, { address, title: page.title }] : all.filter((b) => b.address !== address))
  return on
}
export const renameBookmark = (address: string, title: string) => bookmarks(useKept.getState().bookmarks.map((b) => (b.address === address ? { ...b, title } : b)))

/** The sites they are on most, each by the page of it they were on most: a search is not one. */
export function mostUsed(list: Visit[], most: number): Visit[] {
  const sites = new Map<string, { page: Visit; times: number }>()
  for (const v of list) {
    const site = host(v.address)
    if (site === 'duckduckgo.com') continue
    const at = sites.get(site)
    sites.set(site, { page: at && at.page.times >= v.times ? at.page : v, times: (at?.times ?? 0) + v.times })
  }
  return [...sites.values()].filter((s) => s.times > 1).sort((a, b) => b.times - a.times).slice(0, most).map((s) => s.page)
}

export const named = (of: { address: string; title: string }) => of.title || readable(of.address)
export const found = <T extends { address: string; title: string }>(list: T[], words: string) => list.filter((x) => answers(words, `${x.title} ${readable(x.address)}`))

export interface Offer { kind: 'tab' | 'bookmark' | 'visit'; address: string; title: string; id?: string }
/** What the address box offers for what is typed: a tab that is open, a bookmark, a page they were on. Each page once. */
export function offers(words: string, tabs: TabFacts[], most = 6): Offer[] {
  const { visits: were, bookmarks: marked } = useKept.getState()
  const typed = words.trim().toLowerCase()
  const good = (title: string, address: string) => Math.max(score(typed, title, address), readable(address).toLowerCase().startsWith(typed) ? 95 : 0)
  const all: (Offer & { n: number })[] = [
    ...tabs.filter((t) => isPage(t.address)).map((t) => ({ kind: 'tab' as const, id: t.id, address: whole(t.address), title: t.title, n: good(t.title, t.address) + 6 })),
    ...marked.map((b) => ({ kind: 'bookmark' as const, address: b.address, title: b.title, n: good(b.title, b.address) + 4 })),
    ...were.map((v) => ({ kind: 'visit' as const, address: v.address, title: v.title, n: good(v.title, v.address) + Math.min(5, Math.log2(v.times)) })),
  ]
  const seen = new Set<string>()
  return all.filter((o) => o.n >= 40).sort((a, b) => b.n - a.n).filter((o) => !seen.has(o.address) && seen.add(o.address)).slice(0, most).map(({ n: _, ...o }) => o)
}

/** The tabs closed here while the window is open, the last first, for "Reopen the closed tab". Private's are gone. */
export const useClosed = create<{ list: { owner: string; address: string; title: string }[] }>(() => ({ list: [] }))
export const wasClosed = (owner: string, t: TabFacts) => {
  if (owner !== 'person:private' && isPage(t.address)) useClosed.setState((s) => ({ list: [{ owner, address: t.address, title: t.title }, ...s.list].slice(0, 25) }))
}
/** The last tab closed in a place, taken off the list: it is opened again. */
export function lastClosed(owner: string): string | null {
  const { list } = useClosed.getState()
  const at = list.findIndex((c) => c.owner === owner)
  if (at < 0) return null
  useClosed.setState({ list: list.toSpliced(at, 1) })
  return list[at].address
}
