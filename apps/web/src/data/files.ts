/* What is done with files, through the core (DECISIONS I8, I53 to I60): listed in parts, brought from place to place, deleted
   and undone, looked for, packed, uploaded. Every path is one inside a place; the core checks each.

   A folder is named as Files names it (`where`: `place:` and an id, or a session's id), and the core by its place's id. */
import { create } from 'zustand'
import { CoreProblem, coreGet, coreSend, onCoreEvent, onMissed, PAGE, problemOf } from './core'
import { placeIdOf } from './places'
import type { Deleted, FolderEntry } from './session-files'

export interface At { place: string; path: string }
/** Why something was not done with one of many. */
export interface Failed extends At { why: string }
export interface InPlace { place: string; entry: FolderEntry }
export interface Links { links_updated: number; links_left: number; links_failed: { path: string; why: string }[] }

/** How Files names a place by the core's id of it. */
export const whereOfId = (id: string) => (id.startsWith('session:') ? id.slice('session:'.length) : `place:${id}`)

const of = (where: string) => `/places/${encodeURIComponent(placeIdOf(where))}/files`
const asked = (o: Record<string, string | number | boolean | undefined | null>) => {
  const q = new URLSearchParams()
  for (const [k, v] of Object.entries(o)) if (v !== undefined && v !== null && v !== false && v !== '') q.set(k, String(v))
  return q.size ? `?${q}` : ''
}

/* ───────── what is under way ───────── */

/** A piece of work with files, as far as it is. `what`: `copy`, `move`, `delete`, `upload`, `pack`, `unpack`, `undo`, `count`.
    Bytes; `all` is 0 while nobody knows how many. */
export interface Work { id: string; what: string; name: string; done: number; all: number; things_done: number; things: number; since: number; stop?: () => void }
export const useWork = create<{ list: Work[] }>(() => ({ list: [] }))

let made = 0
/** A name for a piece of work of this page: letters, digits and "-", as the core takes them. */
export const workId = () => `${PAGE.slice(0, 12)}-${++made}`
/** Those this page tells about itself (its uploads): the core's news of them is news of the same. */
const own = new Set<string>()
export function tellWork(w: Work | null, id: string) {
  if (w) own.add(id)
  useWork.setState((s) => ({ list: w ? (s.list.some((x) => x.id === id) ? s.list.map((x) => (x.id === id ? w : x)) : [...s.list, w]) : s.list.filter((x) => x.id !== id) }))
}
/** An upload of many has a piece for each file, named after it: "…-3-0". */
const ours = (id: string) => own.has(id) || own.has(id.slice(0, id.lastIndexOf('-')))
export function stopWork(id: string) {
  const own = useWork.getState().list.find((w) => w.id === id)?.stop
  if (own) own()
  else void coreSend('DELETE', `/files/work/${encodeURIComponent(id)}`).catch(() => {})
}

let heard = false
/** Hears how far the work with files is, also what another window asked for. Once. */
export function watchWork() {
  if (heard) return
  heard = true
  onCoreEvent('files.work', (e) => {
    const now = e.data as unknown as Work & { over?: boolean }
    if (!now.id || ours(now.id)) return
    useWork.setState((s) => ({ list: now.over ? s.list.filter((x) => x.id !== now.id) : s.list.some((x) => x.id === now.id) ? s.list.map((x) => (x.id === now.id ? now : x)) : [...s.list, now] }))
  })
  const all = () => void coreGet<Work[]>('/files/work').then((list) => { if (Array.isArray(list)) useWork.setState((s) => ({ list: [...s.list.filter((x) => ours(x.id)), ...list.filter((x) => !ours(x.id))] })) }, () => {})
  onMissed(all)
  all()
}

/* ───────── brought, deleted, undone ───────── */

export type Rule = 'ask' | 'replace' | 'both' | 'skip'
export interface Clash { path: string; from: At; new: FolderEntry; old: FolderEntry }
/** Something that has another path now. */
export interface MovedOn { from: At; to: At }
export interface Brought extends Links { entries: InPlace[]; moves: MovedOn[]; there: Clash[]; there_more: number; skipped: number; failed: Failed[]; stopped: boolean; undo: string | null }
export interface Gone { gone: (Deleted & { place: string })[]; failed: Failed[]; too_large: At[]; stopped: boolean; undo: string | null }
export interface Undone extends Links { entries: InPlace[]; moves: MovedOn[]; failed: Failed[]; stopped: boolean; undo: string | null; /** Stopped half way: the rest is undone by it. */ left?: string | null }

export const bringThings = (things: At[], where: string, folder: string, copy: boolean, there: Record<string, Rule>, rest: Rule, work: string) =>
  coreSend<Brought>('POST', '/files/bring', { things, to_place: placeIdOf(where), to_folder: folder, copy, there, rest, work })
export const deleteThings = (things: At[], forGood: boolean, work: string) => coreSend<Gone>('POST', '/files/delete', { things, for_good: forGood, work })
export const undoThings = (ids: string[], work: string) => coreSend<Undone>('POST', '/files/undo', { ids, work })

/** Which of these paths something has already. */
export const areThere = (where: string, paths: string[]) => coreSend<FolderEntry[]>('POST', `${of(where)}/there`, { paths })

/** Lets one deleted thing go for good, or all that a place still keeps. */
export const letGoForGood = (where: string, id?: string) => coreSend<null>('DELETE', `${of(where)}/deleted${id ? `/${encodeURIComponent(id)}` : ''}`)

/* ───────── about one, small pictures, other programs ───────── */

export interface Counted { files: number; folders: number; size: number; /** Not all of it. */ part: boolean }
export interface About { entry: FolderEntry; full: string; made: number | null; width: number | null; height: number | null; counted: Counted | null }
export const aboutFile = (where: string, path: string, whole?: string) => coreGet<About>(`${of(where)}/about${asked({ path, whole: Boolean(whole), work: whole })}`)

/** A picture made small in the core. `size`: its longer side, in points of the screen. */
export const smallPicture = (where: string, e: Pick<FolderEntry, 'path' | 'modified'>, size: number) => `/api/v1${of(where)}/small${asked({ path: e.path, size: Math.round(size), at: e.modified })}`

export const openOutside = (where: string, path: string, how: 'open' | 'choose' | 'show') => coreSend<null>('POST', `${of(where)}/open`, { path, how })

/* ───────── archives ───────── */

export interface Packed { entry: FolderEntry; left_out: string[]; undo: string | null }
export const packThings = (things: At[], where: string, folder: string, name: string | undefined, work: string) => coreSend<Packed>('POST', '/files/pack', { things, to_place: placeIdOf(where), to_folder: folder, name, work })
/** Where files and folders are fetched from as one archive. */
export const packedUrl = (things: At[]) => `/api/v1/files/packed${asked({ things: JSON.stringify(things) })}`
export interface Archive { entries: { path: string; folder: boolean; size: number; modified: number | null }[]; more: number; files: number; size: number; locked: boolean }
export const readArchive = (where: string, path: string) => coreGet<Archive>(`${of(where)}/archive${asked({ path })}`)
export interface Unpacked { entry: FolderEntry | null; left_out: string[]; password: 'needed' | 'wrong' | null; undo: string | null }
export const unpackArchive = (where: string, path: string, password: string | undefined, work: string) => coreSend<Unpacked>('POST', `${of(where)}/unpack`, { path, password, work })

/* ───────── looked for ───────── */

export interface FoundLine { line: number | null; before: string; hit: string; after: string }
export type SearchSays =
  | { found: { entry: FolderEntry; by_name: boolean; lines: FoundLine[]; matches: number } }
  | { looked: { files: number; folder: string } }
  | { over: { files: number; why: 'all' | 'many' | 'time' | 'files' } }

/** Looks for files, and tells what is found as it is found. Ends when the search does; `signal` stops it. */
export async function searchFiles(where: string, path: string, q: string, how: { inside: boolean; hidden: boolean; longer: boolean }, hear: (all: SearchSays[]) => void, signal: AbortSignal): Promise<void> {
  const res = await fetch(`/api/v1${of(where)}/search${asked({ path, q, ...how })}`, { headers: { accept: 'application/x-ndjson' }, signal })
  if (!res.ok || !res.body) throw await problemOf(res)
  const parts = res.body.getReader(), letters = new TextDecoder()
  let rest = ''
  for (;;) {
    const { done, value } = await parts.read()
    rest += done ? letters.decode() : letters.decode(value, { stream: true })
    const lines = rest.split('\n')
    rest = done ? '' : lines.pop()!
    const said = lines.filter(Boolean).map((l) => JSON.parse(l) as SearchSays)
    if (said.length && !signal.aborted) hear(said)
    if (done) return
  }
}

/* ───────── uploads ───────── */

export interface Uploaded { entry: FolderEntry | null; undo: string | null }
/** Puts a file of this computer where a path says, telling how much of it has gone. (Not `fetch`: only this tells.) `undo`: what is
    sent under the same one is undone together. */
export function uploadFile(where: string, path: string, file: Blob & { lastModified?: number }, there: Rule, work: string, undo: string, sent: (bytes: number) => void, signal: AbortSignal): Promise<Uploaded> {
  return new Promise((done, failed) => {
    if (signal.aborted) { failed(signal.reason); return }
    const x = new XMLHttpRequest()
    const stop = () => { x.abort(); failed(signal.reason) }
    x.open('PUT', `/api/v1${of(where)}/upload${asked({ path, there, changed: file.lastModified, work, undo })}`)
    x.setRequestHeader('accept', 'application/json')
    x.setRequestHeader('content-type', 'application/octet-stream')
    x.upload.onprogress = (e) => sent(e.loaded)
    x.onerror = () => failed(new CoreProblem('The upload broke off, so nothing of it was kept.', 'unreachable', 0))
    x.onload = () => {
      let said: unknown = null
      try { said = JSON.parse(x.responseText) } catch { /* no words of the core's */ }
      if (x.status >= 200 && x.status < 300) { done(said as Uploaded); return }
      const why = (said as { error?: { message?: string; code?: string } } | null)?.error
      failed(new CoreProblem(why?.message ?? `The core answered ${x.status}.`, why?.code ?? null, x.status))
    }
    x.onloadend = () => signal.removeEventListener('abort', stop)
    signal.addEventListener('abort', stop)
    x.send(file)
  })
}
