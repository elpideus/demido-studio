/* What was done with files, to be undone and done again: moved, copied, renamed, deleted, made, put there. The core keeps how
   (`folder/undo.rs`), by an id; here is what it was, in which order, and what is taken along that only this window knows: the
   words written in a file and not saved, and the file that is open. One line of it for the whole page: what was done in one
   window of Files can be undone in another. */
import { create } from 'zustand'
import { undoThings, whereOfId, workId, type At, type MovedOn } from '@/data/files'
import { CoreProblem } from '@/data/core'
import { placeIdOf, type Dragged } from '@/data/places'
import { draftKey, useDrafts, useFolderTicks, type FolderEntry } from '@/data/session-files'
import { dismissToast, toast, useToasts } from '@/data/toasts'
import { plural } from '@/ui/format'
import { entryAt, nameOf, told } from './kinds'

export interface Done {
  /** In words: "plan.md deleted", "3 things moved to Old". */
  what: string
  ids: string[]
  /** What was deleted by it, and gives back what was written there and not saved. */
  gone?: At[]
  back?: (() => void) | null
  /** What a press on its notice does. */
  press?: () => void
}
/** So far back it can be gone; the core keeps as many. */
const MOST = 100
export const useDone = create<{ done: Done[]; undone: Done[] }>(() => ({ done: [], undone: [] }))

/** Remembers what was done. What was undone before it can no longer be done again. */
export function noteDone(d: Done): Done {
  if (d.ids.length) useDone.getState().undone.forEach(quiet)
  if (d.ids.length) useDone.setState((s) => ({ done: [...s.done, d].slice(-MOST), undone: [] }))
  return d
}
export const undoOf = (d: Done) => way(d, 'Undo', false)
/** Its notice goes: what it offers was done from elsewhere, or can no longer be. */
const quiet = (d: Done) => { for (const t of useToasts.getState().toasts) if (d.press && t.action?.run === d.press) dismissToast(t.id) }
/** The press on a notice that takes it back, or does it again. The notice goes once that was done, from wherever it was. */
const way = (d: Done, label: string, again: boolean) => (d.ids.length ? { label, run: (d.press = () => void goBack(d, again)) } : undefined)

export const bump = (...where: string[]) => { for (const w of new Set(where)) useFolderTicks.getState().bump(w) }

/* ───────── what goes along ───────── */

/** Whoever shows a thing hears that it was moved, and where to: what is open goes on being shown. */
export type Went = (from: Dragged, where: string, to: FolderEntry) => void
export const followers = new Set<Went>()

/** An edit not saved goes where its file goes. */
export function carryDrafts(from: { where: string; path: string }, where: string, path: string) {
  const { drafts, put } = useDrafts.getState(), own = draftKey(from.where, from.path)
  for (const key of Object.keys(drafts)) {
    if (key !== own && !key.startsWith(`${own}/`)) continue
    put(draftKey(where, path) + key.slice(own.length), drafts[key]!)
    put(key, null)
  }
}
/** Takes the edits not saved of a thing (and of what is in it) away with it, and gives the way to bring them back. */
export function letGoDrafts(where: string, path: string): () => void {
  const { drafts, put } = useDrafts.getState(), own = draftKey(where, path)
  const went = Object.entries(drafts).filter(([key]) => key === own || key.startsWith(`${own}/`))
  for (const [key] of went) put(key, null)
  return () => { for (const [key, d] of went) useDrafts.getState().put(key, d) }
}
/** What moved is followed by its unsaved words, and by the windows that show it. */
export function moved(moves: MovedOn[], entries: { place: string; entry: FolderEntry }[] = []) {
  for (const { from, to } of moves) {
    const was = whereOfId(from.place), where = whereOfId(to.place)
    const entry = entries.find((e) => e.place === to.place && e.entry.path === to.path)?.entry ?? entryAt(to.path)
    carryDrafts({ where: was, path: from.path }, where, to.path)
    for (const f of followers) f({ where: was, path: from.path, name: nameOf(from.path), kind: entry.kind, shown_as: entry.shown_as }, where, entry)
  }
}

/* ───────── back, and forward again ───────── */

let busy = false
/** Undoes it; or, of what was undone, does it again. */
async function goBack(d: Done, again = false) {
  if (busy) return
  busy = true
  quiet(d)
  const out = (all: Done[]) => all.filter((x) => x !== d)
  try {
    const got = await undoThings(d.ids, workId())
    moved(got.moves ?? [], got.entries)
    // Deleted once more, the words go away once more.
    const back = d.back ? null : d.gone?.map((t) => letGoDrafts(whereOfId(t.place), t.path))
    d.back?.()
    bump(...[...got.entries.map((e) => e.place), ...(got.moves ?? []).map((m) => m.from.place), ...(d.gone ?? []).map((t) => t.place), ...got.failed.map((f) => f.place)].map(whereOfId))
    const other: Done = { what: d.what, ids: got.undo ? [got.undo] : [], gone: d.gone, back: back ? () => back.forEach((b) => b()) : null }
    // Stopped half way: the rest waits where the whole was.
    const rest: Done | null = got.left ? { what: d.what, ids: [got.left] } : null
    const onto = (all: Done[], ...more: (Done | null)[]) => [...out(all), ...more.filter((x) => x !== null)]
    useDone.setState((s) => ({ done: onto(s.done, again && got.undo ? other : null, again ? null : rest), undone: onto(s.undone, !again && got.undo ? other : null, again ? rest : null) }))
    const kept = got.links_failed?.length ? ` The links in ${plural(got.links_failed.length, 'note')} could not be changed.` : ''
    if (got.failed.length) toast(`Not all of it was ${again ? 'done again' : 'undone'} (${d.what}). ${got.failed.slice(0, 3).map((f) => `${told(nameOf(f.path))}: ${f.why}`).join(' ')}${kept}`, undefined, 'task-failed')
    else if (rest) toast(`Stopped before all of it was ${again ? 'done again' : 'undone'}: ${d.what}.${kept}`, way(rest, again ? 'Do the rest' : 'Undo the rest', again))
    else toast(`${again ? 'Done again' : 'Undone'}: ${d.what}.${kept}`, way(other, again ? 'Undo' : 'Do it again', !again), 'task-done')
  } catch (e) {
    // Not reached, or busy: it can be asked again. Only what the core no longer knows is forgotten.
    if (e instanceof CoreProblem && (e.status === 404 || e.status === 422)) useDone.setState((s) => ({ done: out(s.done), undone: out(s.undone) }))
    toast(`Not ${again ? 'done again' : 'undone'}: ${d.what}. ${(e as Error).message}`, undefined, 'task-failed')
  } finally { busy = false }
}
export const undoLast = () => { const d = useDone.getState().done.at(-1); if (d) void goBack(d); return Boolean(d) }
export const redoLast = () => { const d = useDone.getState().undone.at(-1); if (d) void goBack(d, true); return Boolean(d) }

export const atOf = (t: { where: string; path: string }): At => ({ place: placeIdOf(t.where), path: t.path })
