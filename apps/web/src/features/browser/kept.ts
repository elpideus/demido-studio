/* What is kept of the person's own browsing, as the core keeps it (DECISIONS Z29): their bookmarks, in folders, and the pages
   they were on. Only of their own tabs, and never of Private. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed, problemOf } from '@/data/core'
import type { TabFacts } from '@/data/browser'
import { answers, score } from '@/data/find'
import { toast } from '@/data/toasts'
import { host, readable } from './words'

export interface Visit { address: string; title: string; at: number; times: number; icon?: string | null }
/** A bookmark; without an address, a folder of them. They come in their order, a folder's own one after the other. */
export interface Bookmark { id: string; folder: string | null; address: string | null; title: string; icon: string | null; at: number }
export type Page = Bookmark & { address: string }
export const isFolder = (b: Bookmark) => b.address === null
export const pagesOf = (list: Bookmark[]) => list.filter((b): b is Page => b.address !== null)

/** How many of the pages they were on the window has at hand: the rest are read as they are scrolled to. */
export const AT_HAND = 1000
/** `read`: the core has answered. */
export const useKept = create<{ visits: Visit[]; bookmarks: Bookmark[]; read: boolean }>(() => ({ visits: [], bookmarks: [], read: false }))

const readBookmarks = () => coreGet<Bookmark[]>('/browser/bookmarks').then((bookmarks) => useKept.setState({ bookmarks }))
const readVisits = () => coreGet<Visit[]>(`/browser/history?most=${AT_HAND}`).then((visits) => useKept.setState({ visits }))
export const visitsBefore = (at: number) => coreGet<Visit[]>(`/browser/history?most=${AT_HAND}&before=${at}`)

const readAll = () => Promise.all([readBookmarks(), readVisits()]).then(() => useKept.setState({ read: true }), () => useKept.setState({ read: true }))

const OLD = { visits: 'demido.browser.visited', bookmarks: 'demido.browser.bookmarks' }
/** Hands over what this window kept by itself before the core did. It is let go of only once the core has it. */
async function handOver() {
  const old = (key: string): unknown[] => { try { const got: unknown = JSON.parse(localStorage.getItem(key) ?? '[]'); return Array.isArray(got) ? got.filter((x) => typeof x?.address === 'string') : [] } catch { return [] } }
  const visits = old(OLD.visits), bookmarks = old(OLD.bookmarks)
  if (visits.length || bookmarks.length) await coreSend('POST', '/browser/taken-over', { visits, bookmarks })
  for (const key of Object.values(OLD)) localStorage.removeItem(key)
}

let heard = false
/** Reads what is kept, and hears what changes in it. Once. */
export function watchKept() {
  if (heard) return
  heard = true
  const later = (read: () => Promise<unknown>) => { let wait: ReturnType<typeof setTimeout> | undefined; return () => { clearTimeout(wait); wait = setTimeout(() => void read().catch(() => {}), 200) } }
  onCoreEvent('browser.bookmarks', later(readBookmarks))
  onCoreEvent('browser.history', later(readVisits))
  onMissed(() => void readAll())
  void handOver().catch(() => { /* kept where it is, for the next time */ }).then(readAll)
}

const refused = (what: string) => (e: Error) => { toast(`${what} ${e.message}`, undefined, 'task-failed') }

// ───────── the pages they were on ─────────

/** Forgets pages, for good. Whether they are forgotten. */
export function forget(which: { since?: number; site?: string; address?: string } | 'all'): Promise<boolean> {
  const q = new URLSearchParams(which === 'all' ? { all: 'true' } : Object.entries(which).map(([k, v]) => [k, String(v)]))
  return coreSend('DELETE', `/browser/history?${q}`).then(readVisits).then(() => true, (e: Error) => { refused('Not forgotten.')(e); return false })
}

// ───────── bookmarks ─────────

/** A part of a page is the page. */
const whole = (address: string) => address.replace(/#.*$/, '')
const isPage = (address: string) => /^https?:/.test(address)

export const markOf = (list: Bookmark[], address: string) => pagesOf(list).find((b) => b.address === whole(address))
/** Keeps a page as a bookmark, or takes it off. */
export async function mark(page: { address: string; title: string }): Promise<void> {
  const there = markOf(useKept.getState().bookmarks, page.address)
  if (there) return takeOff(there)
  try { await coreSend('POST', '/browser/bookmarks', { address: page.address, title: page.title }); await readBookmarks(); toast('Bookmarked.') } catch (e) { refused('Not bookmarked.')(e as Error) }
}
export async function takeOff(b: Bookmark): Promise<void> {
  try { await coreSend('DELETE', `/browser/bookmarks/${b.id}`); await readBookmarks(); toast(isFolder(b) ? 'The folder is gone.' : 'No longer a bookmark.') } catch (e) { refused('Not taken off.')(e as Error) }
}
export const addFolder = (title: string, folder: string | null) => coreSend<Bookmark>('POST', '/browser/bookmarks', { title, folder }).then(async (b) => { await readBookmarks(); return b })
/** `folder`: into it, as its last; empty for none. `before`: in front of another one, where that is. */
export const change = (b: Bookmark, to: { title?: string; address?: string; folder?: string; before?: string }) => coreSend<Bookmark>('PATCH', `/browser/bookmarks/${b.id}`, to).then(readBookmarks)
export const move = (b: Bookmark, to: { folder?: string; before?: string }) => change(b, to).catch(refused('Not moved.'))

/** Takes in the file another browser wrote its bookmarks to. */
export async function bringIn(file: File): Promise<void> {
  try {
    const res = await fetch(`/api/v1/browser/bookmarks/file?name=${encodeURIComponent(file.name)}`, { method: 'POST', headers: { accept: 'application/json', 'content-type': 'application/octet-stream' }, body: file })
    if (!res.ok) throw await problemOf(res)
    const came = (await res.json()) as { bookmarks: number; left_out: number }
    await readBookmarks()
    const left = came.left_out ? ` ${came.left_out === 1 ? 'One was' : `${came.left_out} were`} left out: no page of the web.` : ''
    toast(`${came.bookmarks === 1 ? 'One bookmark' : `${came.bookmarks} bookmarks`} came, in a folder of their own.${left}`, undefined, 'task-done')
  } catch (e) { refused('No bookmarks came.')(e as Error) }
}
export const FILE = '/api/v1/browser/bookmarks/file'

/** What lies in each folder, and under `null` at the top, in its order. */
export type Folders = Map<string | null, Bookmark[]>
export function byFolder(list: Bookmark[]): Folders {
  const all: Folders = new Map()
  for (const b of list) { const there = all.get(b.folder); if (there) there.push(b); else all.set(b.folder, [b]) }
  return all
}
/** The pages in a folder, those of its folders too. */
export const pagesIn = (all: Folders, folder: string): Page[] => (all.get(folder) ?? []).flatMap((b) => (b.address === null ? pagesIn(all, b.id) : [b as Page]))
/** Every folder by where it is, for a menu: `Travel / Boats`. None that is `without`, or in it. */
export function foldersOf(all: Folders, without?: string, at: string | null = null, path = ''): { id: string; path: string }[] {
  return (all.get(at) ?? []).filter((b) => isFolder(b) && b.id !== without).flatMap((b) => { const here = path ? `${path} / ${b.title}` : b.title; return [{ id: b.id, path: here }, ...foldersOf(all, without, b.id, here)] })
}

// ───────── what is offered ─────────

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

export const named = (of: { address: string | null; title: string }) => of.title || readable(of.address ?? '')
export const found = <T extends { address: string; title: string }>(list: T[], words: string) => list.filter((x) => answers(words, `${x.title} ${readable(x.address)}`))

export interface Offer { kind: 'tab' | 'bookmark' | 'visit'; address: string; title: string; icon: string | null; id?: string }
/** What the address box offers for what is typed: a tab that is open, a bookmark, a page they were on. Each page once. */
export function offers(words: string, tabs: TabFacts[], most = 6): Offer[] {
  const { visits: were, bookmarks: marked } = useKept.getState()
  const typed = words.trim().toLowerCase()
  const good = (title: string, address: string) => Math.max(score(typed, title, address), readable(address).toLowerCase().startsWith(typed) ? 95 : 0)
  const all: (Offer & { n: number })[] = [
    ...tabs.filter((t) => isPage(t.address)).map((t) => ({ kind: 'tab' as const, id: t.id, address: whole(t.address), title: t.title, icon: t.icon, n: good(t.title, t.address) + 6 })),
    ...pagesOf(marked).map((b) => ({ kind: 'bookmark' as const, address: b.address, title: b.title, icon: b.icon, n: good(b.title, b.address) + 4 })),
    ...were.map((v) => ({ kind: 'visit' as const, address: v.address, title: v.title, icon: v.icon ?? null, n: good(v.title, v.address) + Math.min(5, Math.log2(v.times)) })),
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
