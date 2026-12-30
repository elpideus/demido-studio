/* The places of Files and the vaults (DECISIONS I8 to I10, research note 46), through the core: the folders the person
   added (their home folder offered), Demido's own vault and the vaults made or imported, each session's folder; and a
   vault's notes, read as Obsidian's. What is in a place is read with `session-files.ts`, as `place:` and its id. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'
import { toast } from './toasts'
import { useFolderTicks, type FolderEntry } from './session-files'

export interface Place {
  id: string
  /** `folder`, `vault`, or `session` (a session's folder: `session:` and its id). */
  kind: 'folder' | 'vault' | 'session'
  name: string
  path: string
  own: boolean
  keep_in_step: string | null
  /** How keeping it in step stands. Null: it is not kept in step, or no pass was made yet. */
  in_step?: InStepNow | null
  obsidian: boolean
  missing: boolean
  created_at: number
}

/** What could not be kept in step (or copied, or have its links changed), and why. */
export interface Left { path: string; why: string }
/** Why a vault is not kept in step now: a folder is away (`missing`, `unreadable`: it goes on by itself), or more is
    gone than is deleted without asking (`empty`, `many`: `go_on` is what the person's yes is given with). */
export interface Held { why: string; side: 'here' | 'there'; message: string; deletes_here: number; deletes_there: number; some: string[]; go_on: string | null }
export interface InStepNow { held: Held | null; left: Left[]; left_in_all: number; at: number }

/** How Files names a place for what is in it: `place:` and its id; a session's folder by the session's id, so that
    it is the same folder as the session's own panel shows, with the same deleted files. */
export const whereOf = (p: Place) => (p.kind === 'session' ? p.id.slice('session:'.length) : `place:${p.id}`)

/** `here`: this window is on the computer Demido runs on, where another program can open a file. */
export const usePlaces = create<{ places: Place[] | null; home: string | null; here: boolean; problem: string | null }>(() => ({ places: null, home: null, here: false, problem: null }))

export async function readPlaces() {
  try {
    const got = await coreGet<{ places: Place[]; home: string | null; here?: boolean }>('/places')
    usePlaces.setState({ places: got.places, home: got.home, here: Boolean(got.here), problem: null })
  } catch (e) {
    usePlaces.setState({ problem: (e as Error).message })
  }
}

/** Why a vault is held, in the few words a notice or a narrow list has room for. */
export const HELD_SAID: Record<string, string> = {
  missing: 'one of its two folders is not there. It goes on by itself once it is back.',
  unreadable: 'one of its two folders cannot be read. It goes on by itself once it can.',
  empty: 'one of its two folders is suddenly empty. Nothing was deleted in the other.',
  many: 'many files are gone from one side. Nothing was deleted on the other.',
}

let heard = false
/** Hears what changes the places, and what changes in the folders Files is looking at. Once. */
export function watchPlaces() {
  if (heard) return
  heard = true
  for (const kind of ['place.added', 'place.forgotten', 'session.created', 'session.changed', 'session.deleted']) onCoreEvent(kind, () => void readPlaces())
  onMissed(() => void readPlaces())
  // A folder the core watches for the window changed: every place it is in looks again.
  onCoreEvent('folder.changed', (e) => {
    const folders = (e.data.folders as string[] | undefined) ?? []
    for (const p of usePlaces.getState().places ?? []) {
      if (folders.some((f) => f === p.path || f.startsWith(`${p.path}/`))) useFolderTicks.getState().bump(whereOf(p))
    }
  })
  onCoreEvent('vault.step', () => void readPlaces())
  onCoreEvent('vault.held', (e) => {
    const { vault, why } = e.data as { vault?: string; why?: string }
    toast(`${vault ?? 'A vault'} is not kept in step now: ${HELD_SAID[why ?? ''] ?? 'something is wrong with one of its folders.'}`, { label: 'Look at it', run: () => { window.location.hash = `#/vault/${encodeURIComponent(e.subject ?? 'vault')}` } }, 'task-failed')
  })
  onCoreEvent('vault.conflict', (e) => {
    const kept = (e.data.kept as string[] | undefined) ?? []
    toast(`${String(e.data.vault ?? 'A vault')}: ${kept.length === 1 ? 'a note was' : `${kept.length} notes were`} changed in both vaults. Both are kept: ${kept.join(', ')}.`, undefined, 'task-failed')
  })
}

export const addPlace = (path: string, kind: 'folder' | 'vault', name?: string) => coreSend<Place>('POST', '/places', { path, kind, name: name || undefined })
export const newVault = (name: string) => coreSend<Place>('POST', '/places/vaults', { name })
export const importVault = (from: string, name: string | undefined, keepInStep: boolean) => coreSend<{ place: Place; files: number; left: Left[] }>('POST', '/places/import', { from, name: name || undefined, keep_in_step: keepInStep })
export const renamePlace = (id: string, name: string) => coreSend<Place>('PATCH', `/places/${encodeURIComponent(id)}`, { name })
/** Keeps a vault in step with an Obsidian vault elsewhere; an empty path stops. */
export const keepInStep = (id: string, with_: string) => coreSend<Place>('PATCH', `/places/${encodeURIComponent(id)}`, { keep_in_step: with_ })
export const forgetPlace = (id: string) => coreSend<Place>('DELETE', `/places/${encodeURIComponent(id)}`)
export interface Stepped { came: string[]; went: string[]; deleted_here: string[]; deleted_there: string[]; conflicts: string[]; left: Left[] }
/** Keeps a vault in step now. Throws when it is held, with why. `yes`: the person's, to what it is held for. */
export const stepNow = (id: string, yes?: string) => coreSend<Stepped>('POST', `/places/${encodeURIComponent(id)}/step${yes ? `?go_on=${encodeURIComponent(yes)}` : ''}`)

/* ───────── moving files between places ───────── */

/** A file or folder of a place, as it is dragged between windows (and out of Demido's windows into another). */
export interface Dragged { where: string; path: string; name: string; kind: 'file' | 'folder'; shown_as: string | null }
export const DRAGGED = 'application/x-demido-file'

/** The core's id of a place named as Files names it (`whereOf`). */
export const placeIdOf = (where: string) => (where.startsWith('place:') ? where.slice(6) : `session:${where}`)

export interface MovedTo { entry: FolderEntry; links_updated: number; links_left: number; links_failed: Left[]; /** What it is undone by. */ undo?: string | null }
/** Moves (or copies) a file or folder to a path in a place, this one or another. In a vault the links to it are kept
    leading to it. */
export function moveTo(from: Dragged, toWhere: string, toPath: string, copy = false): Promise<MovedTo> {
  return coreSend<MovedTo>('POST', `/places/${encodeURIComponent(placeIdOf(from.where))}/files/move`, { from: from.path, to_place: placeIdOf(toWhere), to: toPath, copy })
}

/** Puts a file into a folder of a place; never over one that is there unless `replace`. (Files itself tells how far its uploads
    are: `uploadFile` in files.ts.) */
export async function upload(where: string, folder: string, file: File, replace = false): Promise<FolderEntry> {
  const path = folder ? `${folder}/${file.name}` : file.name
  const res = await fetch(`/api/v1/places/${encodeURIComponent(placeIdOf(where))}/files/upload?path=${encodeURIComponent(path)}${replace ? '&replace=true' : ''}`, { method: 'PUT', headers: { accept: 'application/json', 'content-type': 'application/octet-stream' }, body: file })
  const answer = await res.json().catch(() => null)
  if (!res.ok) throw Object.assign(new Error(answer?.error?.message ?? `The core answered ${res.status}.`), { status: res.status })
  return (answer as { entry: FolderEntry }).entry
}

export const newFolder = (where: string, path: string) => coreSend<FolderEntry>('POST', `/places/${encodeURIComponent(placeIdOf(where))}/folders`, { path })

/* ───────── a vault's notes ───────── */

export interface NoteSummary { path: string; title: string; aliases: string[]; tags: string[]; links_out: number; links_in: number; words: number; size: number; modified: number | null }
export interface VaultSettings { new_notes: string; new_notes_folder: string; attachments: string; link_format: string; markdown_links: boolean; update_links: boolean }
export interface NoteLink { target: string; heading: string | null; block: string | null; shown: string | null; embed: boolean; form: 'wiki' | 'markdown' | 'property'; start: number; end: number; line: number; to: string | null; would_be: string | null }
export interface Mention { from: string; title: string; line: number; text: string; start: number; end: number }
export interface NoteShown extends NoteSummary {
  properties: Record<string, unknown>
  properties_problem: string | null
  headings: { level: number; text: string; line: number }[]
  blocks: string[]
  links: NoteLink[]
  backlinks: Mention[]
  unlinked: Mention[]
}
export interface GraphNode { id: string; title: string; kind: 'note' | 'file' | 'missing'; tags: string[]; degree: number }
export interface GraphEdge { source: string; target: string; count: number }
export interface Found { path: string; title: string; lines: { line: number; text: string }[] }

const notesOf = (id: string) => `/places/${encodeURIComponent(id)}/notes`
export const listNotes = (id: string) => coreGet<{ notes: NoteSummary[]; settings: VaultSettings; files: string[] }>(notesOf(id))
export const readNote = (id: string, path: string) => coreGet<NoteShown>(`${notesOf(id)}/note?path=${encodeURIComponent(path)}`)
export const vaultGraph = (id: string) => coreGet<{ nodes: GraphNode[]; links: GraphEdge[] }>(`${notesOf(id)}/graph`)
export const vaultTags = (id: string) => coreGet<{ tag: string; notes: number }[]>(`${notesOf(id)}/tags`)
export const searchNotes = (id: string, q: string) => coreGet<Found[]>(`${notesOf(id)}/search?q=${encodeURIComponent(q)}&most=100`)
export const resolveLink = (id: string, link: string, from: string) => coreGet<{ to: string | null; would_be: string }>(`${notesOf(id)}/resolve?link=${encodeURIComponent(link)}&from=${encodeURIComponent(from)}`)
