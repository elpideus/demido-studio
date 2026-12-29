/* One browser for every session (DECISIONS Z20, Z21; research note 47), through the core: the person's sets of
   sign-ins (profiles), every group of tabs open (each session's, and the person's own), and which set a session uses. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'

export interface Profile { id: string; name: string; private: boolean; size: number; created_at: number }
export interface TabFacts { id: string; address: string; title: string }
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
  // Tabs change often while a page loads: read again once they rest.
  onCoreEvent('browser.tabs', () => {
    if (later) clearTimeout(later)
    later = setTimeout(() => void readGroups(), 250)
  })
  for (const kind of ['browser.profile_added', 'browser.profile_removed', 'browser.profile', 'setting.changed']) onCoreEvent(kind, () => void readProfiles())
  onMissed(() => { void readGroups(); void readProfiles() })
}

export const addProfile = (name: string) => coreSend<Profile>('POST', '/browser/profiles', { name })
export const renameProfile = (id: string, name: string) => coreSend<Profile>('PATCH', `/browser/profiles/${encodeURIComponent(id)}`, { name })
export const removeProfile = (id: string) => coreSend<Profile>('DELETE', `/browser/profiles/${encodeURIComponent(id)}`)
export const sessionProfile = (session: string) => coreGet<{ profile: string }>(`/sessions/${encodeURIComponent(session)}/browser/profile`)
export const useProfileIn = (session: string, profile: string) => coreSend<{ profile: string }>('PUT', `/sessions/${encodeURIComponent(session)}/browser/profile`, { profile })
/** Puts a tab of a place in front. */
export const front = (owner: string, tab: string) => coreSend<boolean>('POST', `/browser/places/${encodeURIComponent(owner)}/front`, { tab })
/** The window's view of a place: a session's, or the person's own. */
export const liveOf = (owner: string) => `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/api/v1/browser/places/${encodeURIComponent(owner)}/live`

/** A file a page downloaded (DECISIONS Z23), kept by the core until the person saves or forgets it. */
export interface Download { id: string; owner: string; name: string; address: string; received: number; total: number; state: 'downloading' | 'done' | 'stopped'; why: string | null; at: number }
export const readDownloads = (owner: string) => coreGet<Download[]>(`/browser/downloads?owner=${encodeURIComponent(owner)}`)
export const forgetDownload = (id: string) => coreSend<boolean>('DELETE', `/browser/downloads/${encodeURIComponent(id)}`)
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
