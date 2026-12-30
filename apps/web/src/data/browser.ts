/* One browser for every session (DECISIONS Z20, Z21; research note 47), through the core: the person's sets of
   sign-ins (profiles), every group of tabs open (each session's, and the person's own), and which set a session uses. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed, problemOf } from './core'

/** `alone`: the person's alone, which no session uses (DECISIONS Z34). */
export interface Profile { id: string; name: string; private: boolean; alone: boolean; size: number; created_at: number }
/** A page that did not open: where the tab was to go, and what the core says of it. */
export interface TabFailed { address: string; said: string }
/** `to`: where the person sent it, while it is on its way. `icon`: its site's picture, by its name. `waiting`: it loads once it
    is looked at. `asks`: its page has a box open that waits for an answer. `plays`: something in it can be heard, or could be
    if there were sound here. */
export interface TabFacts { id: string; address: string; title: string; loading: boolean; to: string | null; failed: TabFailed | null; icon: string | null; pinned: boolean; waiting: boolean; asks: boolean; plays: boolean; muted: boolean }
/** `owner`: a session's id, or `person:` and a profile for the person's own tabs. */
export interface Group { owner: string; profile: string; tabs: TabFacts[]; front: string | null }

export const PERSON = 'person:'
export const isPerson = (owner: string) => owner.startsWith(PERSON)

/** Chrome's nine colours for tab groups, a session's chosen from its id, so that it keeps its colour. */
const COLOURS = ['#8a8f98', '#4c8df6', '#e5534b', '#e3b341', '#3fb950', '#db61a2', '#a371f7', '#39c5cf', '#f0883e']
export function colourOf(owner: string): string {
  if (isPerson(owner)) return 'var(--d-color-text-secondary)'
  let h = 0
  for (const c of owner) h = (h * 31 + c.charCodeAt(0)) >>> 0
  return COLOURS[h % COLOURS.length]
}

export const useBrowser = create<{ profiles: Profile[] | null; byDefault: string; groups: Group[] | null }>(() => ({ profiles: null, byDefault: 'mine', groups: null }))

export async function readProfiles() {
  try {
    const got = await coreGet<{ profiles: Profile[]; default: string }>('/browser/profiles')
    useBrowser.setState({ profiles: got.profiles, byDefault: got.default })
  } catch {
    // What was read before stays: a core that is starting again has not lost them.
    useBrowser.setState((s) => ({ profiles: s.profiles ?? [] }))
  }
}

export async function readGroups() {
  try { useBrowser.setState({ groups: await coreGet<Group[]>('/browser/tabs') }) } catch { useBrowser.setState((s) => ({ groups: s.groups ?? [] })) }
}

let heard = false
let later: ReturnType<typeof setTimeout> | null = null
/** Hears what changes the tabs and the sets of sign-ins. Once. */
export function watchBrowser() {
  if (heard) return
  heard = true
  // Tabs change often while a page loads, and a page may change its title without end: read a few times a second at most.
  onCoreEvent('browser.tabs', () => { later ??= setTimeout(() => { later = null; void readGroups() }, 250) })
  for (const kind of ['browser.profile_added', 'browser.profile_removed', 'browser.profile', 'setting.changed']) onCoreEvent(kind, () => void readProfiles())
  onMissed(() => { void readGroups(); void readProfiles() })
}

export const addProfile = (name: string) => coreSend<Profile>('POST', '/browser/profiles', { name })
export const renameProfile = (id: string, name: string) => coreSend<Profile>('PATCH', `/browser/profiles/${encodeURIComponent(id)}`, { name })
/** Makes a set the person's alone, or lets sessions use it again. Its browser is opened anew for it. */
export const keepAlone = (id: string, alone: boolean) => coreSend<Profile>('PATCH', `/browser/profiles/${encodeURIComponent(id)}`, { alone })
export const removeProfile = (id: string) => coreSend<Profile>('DELETE', `/browser/profiles/${encodeURIComponent(id)}`)
export const sessionProfile = (session: string) => coreGet<{ profile: string }>(`/sessions/${encodeURIComponent(session)}/browser/profile`)
export const useProfileIn = (session: string, profile: string) => coreSend<{ profile: string }>('PUT', `/sessions/${encodeURIComponent(session)}/browser/profile`, { profile })
/** A site's own picture, as the browser found it and Demido keeps it. */
export const iconUrl = (icon: string) => `/api/v1/browser/icons/${encodeURIComponent(icon)}`
/** Puts a tab of a place in front. */
export const front = (owner: string, tab: string) => coreSend<boolean>('POST', `/browser/places/${encodeURIComponent(owner)}/front`, { tab })
/** The window's view of a place: a session's, or the person's own. */
export const liveOf = (owner: string) => `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/api/v1/browser/places/${encodeURIComponent(owner)}/live`

/** A file a page downloaded (DECISIONS Z23), kept by the core until the person saves or forgets it. */
export interface Download { id: string; owner: string; name: string; address: string; received: number; total: number; state: 'downloading' | 'done' | 'stopped'; why: string | null; at: number
  /** It was stopped because its page began many at once: the person may let it. */
  many?: boolean
  saved?: boolean }
export const readDownloads = (owner: string) => coreGet<Download[]>(`/browser/downloads?owner=${encodeURIComponent(owner)}`)
export const forgetDownload = (id: string) => coreSend<boolean>('DELETE', `/browser/downloads/${encodeURIComponent(id)}`)
/** Has a place's page begin again what it began at once and was stopped, or takes those off the list. */
export const letDownloads = (owner: string, yes: boolean) => coreSend<number>('POST', `/browser/places/${encodeURIComponent(owner)}/downloads`, { yes })
/** Hears of downloads: each as it goes on, in the place of one it was begun again for; and a place's list that is gone. */
export function onDownloads(change: (how: (all: Download[]) => Download[], subject: string | null) => void) {
  const offs = [
    onCoreEvent('browser.page_download', (e) => {
      const { download: d, instead_of } = e.data as unknown as { download: Download; instead_of?: string | null }
      change((all) => { const rest = instead_of ? all.filter((x) => x.id !== instead_of) : all; return rest.some((x) => x.id === d.id) ? rest.map((x) => (x.id === d.id ? d : x)) : [d, ...rest] }, e.subject ?? null)
    }),
    onCoreEvent('browser.downloads_gone', (e) => change((all) => all.filter((d) => d.owner !== e.subject), e.subject ?? null)),
  ]
  return () => offs.forEach((off) => off())
}
/** Where a finished download is saved from, under its name. */
export const downloadUrl = (id: string) => `/api/v1/browser/downloads/${encodeURIComponent(id)}/file`

/** Gives the core a file the person chose for a page of a place, to upload; what it is given with, over the live view. */
export async function keepUpload(owner: string, file: File): Promise<string> {
  const res = await fetch(`/api/v1/browser/places/${encodeURIComponent(owner)}/uploads?name=${encodeURIComponent(file.name)}`, { method: 'POST', headers: { accept: 'application/json', 'content-type': 'application/octet-stream' }, body: file })
  const answer = await res.json().catch(() => null)
  if (!res.ok) throw new Error(answer?.error?.message ?? `The core answered ${res.status}.`)
  return (answer as { id: string }).id
}

export const nameOf = (profiles: Profile[] | null, id: string) => profiles?.find((p) => p.id === id)?.name ?? (id === 'private' ? 'Private' : id === 'mine' ? 'Mine' : 'A set of sign-ins')

// ───────── the page in front of a place (Z32) ─────────

const ofPlace = (owner: string, what: string) => `/browser/places/${encodeURIComponent(owner)}/${what}`
/** What a site has kept in the sign-ins its tab is in. */
export interface Site { site: string; private: boolean; cookies: number; stored: number; visited: number }
export const readSite = (owner: string) => coreGet<Site>(ofPlace(owner, 'site'))
export const clearSite = (owner: string) => coreSend<Site>('DELETE', ofPlace(owner, 'site'))

export interface PageRequest { method: string; address: string; kind: string; status: number | null; mime: string; size: number; failed: string | null }
/** What a tab did: its requests, and what the browser and, once it is heard, its console said. The newest last. */
export interface PageLog { requests: PageRequest[]; lines: string[]; console: boolean }
export const readLog = (owner: string) => coreGet<PageLog>(ofPlace(owner, 'log'))
export const hearConsole = (owner: string) => coreSend<PageLog>('POST', ofPlace(owner, 'log'))

/** The page as a file: a PDF, or a picture of all of it. `cut`: it goes on below what is in the picture. */
export async function takePage(owner: string, as: 'pdf' | 'picture', letter = false): Promise<{ name: string; file: Blob; cut: boolean }> {
  const res = await fetch(`/api/v1${ofPlace(owner, as)}${as === 'pdf' && letter ? '?letter=true' : ''}`)
  if (!res.ok) throw await problemOf(res)
  const named = /filename\*=UTF-8''([^;]+)/.exec(res.headers.get('content-disposition') ?? '')?.[1]
  return { name: named ? decodeURIComponent(named) : as === 'pdf' ? 'Page.pdf' : 'Page.png', file: await res.blob(), cut: res.headers.get('x-demido-cut') === '1' }
}
/** Where the page as a PDF is shown from, to be printed. */
export const paperUrl = (owner: string, letter: boolean) => `/api/v1${ofPlace(owner, 'pdf')}?shown=true${letter ? '&letter=true' : ''}`

/** What new sessions can use. A set that is the person's alone is none of it, though it may still be the one chosen. */
export function newSessionsUse(profiles: Profile[] | null, chosen: string) {
  const options = (profiles ?? []).filter((p) => !p.alone).map((p) => ({ value: p.id, label: p.private ? 'Private: nothing of yours' : p.name }))
  if (options.some((o) => o.value === chosen)) return options
  const it = profiles?.find((p) => p.id === chosen), used = profiles?.some((p) => p.id === 'mine' && p.alone) ? 'Private' : nameOf(profiles, 'mine')
  return [{ value: chosen, label: !profiles ? 'Reading the sets…' : it ? `${it.name} is yours alone: ${used} is used` : `A set since deleted: ${used} is used` }, ...options]
}
