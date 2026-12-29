/* What is done with files: moved, copied, put there from the computer, deleted and put back; one thing or many at a time, each
   said once. What was done in a place is told to whatever shows it (`bump`). */
import { useEffect, useRef, useState, type DragEvent } from 'react'
import { create } from 'zustand'
import { CoreProblem } from '@/data/core'
import { DRAGGED, moveTo, upload, type Dragged } from '@/data/places'
import { deleteFile, draftKey, isUnder, listFolder, putBack, useDrafts, useFolderTicks, type FolderEntry } from '@/data/session-files'
import { toast } from '@/data/toasts'
import { plural } from '@/ui/format'
import { freeName, joined, parentOf } from './kinds'

/** What is carried by a drag: the thing that was taken hold of, and what was chosen with it. A place that takes one thing
    (a session's message box) reads the first. */
export type Carried = Dragged & { also?: Dragged[] }
export const thingOf = (where: string, e: FolderEntry): Dragged => ({ where, path: e.path, name: e.name, kind: e.kind, shown_as: e.shown_as })
const allOf = (c: Carried): Dragged[] => [c, ...(c.also ?? [])]

const bump = (...where: string[]) => { for (const w of new Set(where)) useFolderTicks.getState().bump(w) }
const statusOf = (e: unknown) => (e as { status?: number } | null)?.status
const said = (e: unknown) => (e as Error).message

/** An edit not saved goes where its file goes. */
function carryDrafts(from: Dragged, where: string, path: string) {
  const { drafts, put } = useDrafts.getState()
  const own = draftKey(from.where, from.path)
  for (const key of Object.keys(drafts)) {
    if (key !== own && !key.startsWith(`${own}/`)) continue
    put(draftKey(where, path) + key.slice(own.length), drafts[key]!)
    put(key, null)
  }
}

/* ───────── what is being written while its file is moved or deleted ───────── */

/** What is written and saves itself (a note) ends its saving first: saved later, it would come back under its old name. */
const writers = new Set<() => Promise<unknown>>()
export const writing = (end: () => Promise<unknown>) => { writers.add(end); return () => { writers.delete(end) } }
export const atRest = () => Promise.race([Promise.allSettled([...writers].map((end) => end())), new Promise((r) => window.setTimeout(r, 3000))])

/** Whoever shows a thing hears that it was moved, and where to: what is open goes on being shown. */
type Went = (from: Dragged, where: string, to: FolderEntry) => void
const followers = new Set<Went>()
export function useMoved(went: Went) {
  const told = useRef(went)
  told.current = went
  useEffect(() => { const f: Went = (...a) => told.current(...a); followers.add(f); return () => { followers.delete(f) } }, [])
}

/** Takes the edits not saved of a thing (and of what is in it) away with it, and gives the way to bring them back. */
export function letGoDrafts(where: string, path: string): () => void {
  const { drafts, put } = useDrafts.getState(), own = draftKey(where, path)
  const went = Object.entries(drafts).filter(([key]) => key === own || key.startsWith(`${own}/`))
  for (const [key] of went) put(key, null)
  return () => { for (const [key, d] of went) useDrafts.getState().put(key, d) }
}

/** Inside a folder that is carried too, a thing goes with it. */
const outermost = (things: Dragged[]) => things.filter((t) => !things.some((o) => o !== t && o.where === t.where && o.path !== t.path && isUnder(t.path, o.path)))

/** Moves or copies things into a folder of a place. A copy beside the thing itself gets a name of its own; anything else that
    is there already keeps its place, and the person is asked whether to keep both. */
export async function bring(things: Dragged[], where: string, folder: string, copy: boolean, into: string): Promise<void> {
  const list = outermost(things).filter((t) => copy || t.where !== where || (parentOf(t.path) !== folder && !isUnder(folder, t.path)))
  if (!list.length) return
  await atRest()
  const taken = new Set((await listFolder(where, folder, true).catch(() => null))?.entries.map((e) => e.name) ?? [])
  let links = 0
  const done: Dragged[] = [], there: Dragged[] = [], failed: string[] = [], kept: string[] = []
  const one = async (t: Dragged, name: string) => {
    const moved = await moveTo(t, where, joined(folder, name), copy)
    if (!copy) { carryDrafts(t, where, moved.entry.path); followers.forEach((f) => f(t, where, moved.entry)) }
    links += moved.links_updated
    kept.push(...moved.links_failed.map((l) => `${l.path} (${l.why})`))
    taken.add(name)
    done.push(t)
  }
  for (const t of list) {
    const beside = copy && t.where === where && parentOf(t.path) === folder
    try {
      await one(t, beside ? freeName(t.name, taken) : t.name)
    } catch (e) {
      if (statusOf(e) === 409) there.push(t)
      else failed.push(`${t.name}: ${said(e)}`)
    }
  }
  bump(where, ...list.map((t) => t.where))
  if (done.length) {
    const what = done.length === 1 ? done[0]!.name : plural(done.length, 'thing')
    toast(`${what} ${copy ? 'copied' : 'moved'} to ${into}.${links ? ` ${plural(links, 'link')} ${links === 1 ? 'was' : 'were'} updated.` : ''}`, undefined, 'task-done')
  }
  if (there.length) {
    toast(there.length === 1 ? `${there[0]!.name} is in ${into} already.` : `${plural(there.length, 'thing')} are in ${into} already.`, {
      label: there.length === 1 ? 'Keep both' : 'Keep all',
      run: () => void (async () => {
        for (const t of there) await one(t, freeName(t.name, taken, '')).catch((e: unknown) => toast(`${t.name} was not ${copy ? 'copied' : 'moved'}. ${said(e)}`, undefined, 'task-failed'))
        bump(where, ...there.map((t) => t.where))
      })(),
    }, 'task-failed')
  }
  if (failed.length) toast(`Not ${copy ? 'copied' : 'moved'}. ${failed.slice(0, 3).join(' ')}${failed.length > 3 ? ` And ${failed.length - 3} more.` : ''}`, undefined, 'task-failed')
  if (kept.length) toast(`The links in ${kept.join(', ')} still lead to the old place.`, undefined, 'task-failed')
}

/** Puts files of this computer into a folder. One that is there is replaced only when the person says so. */
export async function putFiles(files: File[], where: string, folder: string, into: string): Promise<void> {
  const put: string[] = []
  for (const f of files) {
    try {
      await upload(where, folder, f)
      put.push(f.name)
    } catch (e) {
      if (statusOf(e) === 409) toast(`${f.name} is there already.`, { label: 'Replace it', run: () => void upload(where, folder, f, true).then(() => bump(where), (err: Error) => toast(`${f.name} was not replaced. ${err.message}`, undefined, 'task-failed')) }, 'task-failed')
      else toast(`${f.name} was not put there. ${said(e)}`, undefined, 'task-failed')
    }
  }
  if (put.length) toast(`${put.length === 1 ? put[0] : plural(put.length, 'file')} put in ${into}.`, undefined, 'task-done')
  bump(where)
}

/** Deletes things, each kept for 30 days: one word about it, with the way back. What is too big to be kept is given back, to be
    asked about. */
export async function remove(where: string, entries: FolderEntry[]): Promise<{ entry: FolderEntry; why: string }[]> {
  const gone: string[] = [], failed: string[] = [], tooBig: { entry: FolderEntry; why: string }[] = []
  const list = entries.filter((e) => !entries.some((o) => o !== e && o.kind === 'folder' && isUnder(e.path, o.path)))
  let one = ''
  const edits: (() => void)[] = []
  await atRest()
  for (const e of list) {
    // Taken before: deleting lets them go for good.
    const back = letGoDrafts(where, e.path)
    try {
      gone.push((await deleteFile(where, e.path)).id)
      edits.push(back)
      one = e.name
    } catch (err) {
      back()
      if (err instanceof CoreProblem && err.status === 409) tooBig.push({ entry: e, why: err.message })
      else failed.push(`${e.name}: ${said(err)}`)
    }
  }
  bump(where)
  if (gone.length) {
    toast(gone.length === 1 ? `${one} deleted.` : `${plural(gone.length, 'thing')} deleted.`, {
      label: 'Put back',
      run: () => void Promise.allSettled(gone.map((id) => putBack(where, id))).then((all) => {
        all.forEach((r, i) => { if (r.status === 'fulfilled') edits[i]!() })
        bump(where)
        const no = all.filter((r) => r.status === 'rejected')
        if (no.length) toast(`${no.length === gone.length ? 'Not put back' : `${plural(no.length, 'thing')} not put back`}. ${said((no[0] as PromiseRejectedResult).reason)}`, undefined, 'task-failed')
      }),
    }, 'task-done')
  }
  if (failed.length) toast(`Not deleted. ${failed.slice(0, 3).join(' ')}`, undefined, 'task-failed')
  return tooBig
}

/* ───────── cut, copied, pasted ───────── */

/** What was cut or copied in Files, for every Files window. */
export const useHeld = create<{ things: Dragged[]; cut: boolean }>(() => ({ things: [], cut: false }))
export const hold = (things: Dragged[], cut: boolean) => useHeld.setState({ things, cut })
export async function paste(where: string, folder: string, into: string) {
  const { things, cut } = useHeld.getState()
  if (!things.length) return
  if (cut) useHeld.setState({ things: [], cut: false })
  await bring(things, where, folder, !cut, into)
}

/* ───────── dragged ───────── */

/** Takes hold of things: all that is chosen, when the one taken hold of is. */
export function carry(e: DragEvent, first: Dragged, rest: Dragged[]) {
  const also = rest.filter((t) => t.path !== first.path)
  e.dataTransfer.setData(DRAGGED, JSON.stringify(also.length ? { ...first, also } satisfies Carried : first))
  e.dataTransfer.setData('text/plain', [first, ...also].map((t) => t.path).join('\n'))
  e.dataTransfer.effectAllowed = 'copyMove'
}
const isCopy = (e: DragEvent) => e.ctrlKey || e.altKey
export function takesFiles(e: DragEvent): boolean {
  const types = [...e.dataTransfer.types]
  if (!types.includes(DRAGGED) && !types.includes('Files')) return false
  e.dataTransfer.dropEffect = isCopy(e) || types.includes('Files') ? 'copy' : 'move'
  return true
}
/** Lets go of what is dragged over a folder: a thing of a place is moved there (with Ctrl or Alt, copied), a file of the
    computer is put there. */
export async function letGoIn(e: DragEvent, where: string, folder: string, into: string) {
  e.preventDefault()
  if ([...e.dataTransfer.types].includes(DRAGGED)) {
    let what: Carried
    try { what = JSON.parse(e.dataTransfer.getData(DRAGGED)) as Carried } catch { return }
    await bring(allOf(what), where, folder, isCopy(e), into)
  } else if (e.dataTransfer.files.length) await putFiles([...e.dataTransfer.files], where, folder, into)
}

/** Somewhere things can be let go: marked while they are over it. */
export function useDropMark(onDrop: (e: DragEvent) => void) {
  const [over, setOver] = useState(false)
  return {
    'data-over': over ? '' : undefined,
    onDragOver: (e: DragEvent) => { if (takesFiles(e)) { e.preventDefault(); e.stopPropagation(); if (!over) setOver(true) } },
    onDragLeave: (e: DragEvent) => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setOver(false) },
    onDrop: (e: DragEvent) => { setOver(false); e.stopPropagation(); onDrop(e) },
  }
}
