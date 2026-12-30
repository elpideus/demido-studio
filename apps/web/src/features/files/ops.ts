/* What is done with files: moved, copied, renamed, made, put there from the computer, packed, deleted and undone; one thing or
   many at a time, each said once, with the way back. What was done in a place is told to whatever shows it (`bump`). */
import { useEffect, useRef, useState, type DragEvent } from 'react'
import { create } from 'zustand'
import { CoreProblem } from '@/data/core'
import { areThere, bringThings, deleteThings, letGoForGood, openOutside, packedUrl, packThings, tellWork, unpackArchive, uploadFile, workId, type Failed, type Rule } from '@/data/files'
import { DRAGGED, moveTo, newFolder, type Dragged } from '@/data/places'
import { fileUrl, isUnder, newFile, type FolderEntry } from '@/data/session-files'
import { toast } from '@/data/toasts'
import { plural } from '@/ui/format'
import { entryAt, joined, nameOf, parentOf, seen, stemOf, told } from './kinds'
import { askForGood, askPassword, askTaken } from './questions'
import { atOf, bump, followers, letGoDrafts, moved, noteDone, undoOf, type Went } from './undo'

export { letGoDrafts }

/** What is carried by a drag: the thing that was taken hold of, and what was chosen with it. A place that takes one thing
    (a session's message box) reads the first. */
export type Carried = Dragged & { also?: Dragged[] }
export const thingOf = (where: string, e: FolderEntry): Dragged => ({ where, path: e.path, name: e.name, kind: e.kind, shown_as: e.shown_as })
const allOf = (c: Carried): Dragged[] => [c, ...(c.also ?? [])]
/** Things in a sentence: the one by its name, many by how many they are. */
export const what = (things: { name: string }[]) => (things.length === 1 ? told(things[0]!.name) : plural(things.length, 'thing'))
const why = (failed: Failed[]) => `${failed.slice(0, 3).map((f) => `${told(nameOf(f.path))}: ${f.why}`).join(' ')}${failed.length > 3 ? ` And ${failed.length - 3} more.` : ''}`
const said = (e: unknown) => (e as Error).message
const no = (text: string) => toast(text, undefined, 'task-failed')

/* ───────── what is being written while its file is moved or deleted ───────── */

/** What is written and saves itself (a note) ends its saving first: saved later, it would come back under its old name. */
const writers = new Set<() => Promise<unknown>>()
export const writing = (end: () => Promise<unknown>) => { writers.add(end); return () => { writers.delete(end) } }
export const atRest = () => Promise.race([Promise.allSettled([...writers].map((end) => end())), new Promise((r) => window.setTimeout(r, 3000))])

/** Whoever shows a thing hears that it was moved, and where to: what is open goes on being shown. */
export function useMoved(went: Went) {
  const now = useRef(went)
  now.current = went
  useEffect(() => { const f: Went = (...a) => now.current(...a); followers.add(f); return () => { followers.delete(f) } }, [])
}

/* ───────── moved, copied, renamed, made ───────── */

/** Inside a folder that is carried too, a thing goes with it. */
const outermost = <T extends { where: string; path: string }>(things: T[]) => things.filter((t) => !things.some((o) => o !== t && o.where === t.where && o.path !== t.path && isUnder(t.path, o.path)))

/** Moves or copies things into a folder of a place. A copy beside the thing itself gets a name of its own; where something else
    has a name already, the person says what becomes of it before anything is done. */
export async function bring(things: Dragged[], where: string, folder: string, copy: boolean, into: string): Promise<void> {
  const list = outermost(things).filter((t) => copy || t.where !== where || (parentOf(t.path) !== folder && !isUnder(folder, t.path)))
  if (!list.length) return
  await atRest()
  try {
    let there: Record<string, Rule> = {}, rest: Rule = 'ask'
    for (;;) {
      const got = await bringThings(list.map(atOf), where, folder, copy, there, rest, workId())
      if (got.there.length) {
        const say = await askTaken(got.there, got.there_more, into, copy ? 'Copied there' : 'Moved there')
        if (!say) return
        there = { ...there, ...say.there }
        rest = say.rest
        continue
      }
      moved(got.moves ?? [], got.entries)
      bump(where, ...list.map((t) => t.where))
      const links = got.links_updated, one = got.entries.length === 1 ? got.entries[0]!.entry : null
      if (got.entries.length || got.undo) {
        const did = `${one ? told(one.name) : plural(got.entries.length || list.length, 'thing')} ${copy ? 'copied' : 'moved'} to ${into}`
        toast(`${got.stopped ? 'Stopped. ' : ''}${did}.${links ? ` ${plural(links, 'link')} ${links === 1 ? 'was' : 'were'} updated.` : ''}`, undoOf(noteDone({ what: did, ids: got.undo ? [got.undo] : [] })), 'task-done')
      } else if (got.stopped) toast(`Stopped. Nothing was ${copy ? 'copied' : 'moved'}.`)
      if (got.failed.length) no(`Not ${copy ? 'copied' : 'moved'}. ${why(got.failed)}`)
      if (got.links_failed?.length) no(`The links in ${got.links_failed.map((l) => `${told(l.path)} (${l.why})`).join(', ')} still lead to the old place.`)
      return
    }
  } catch (e) {
    bump(where, ...list.map((t) => t.where))
    no(`Not ${copy ? 'copied' : 'moved'}. ${said(e)}`)
  }
}

/** Gives a thing another path in its place: another name, or another folder. Throws with the core's words. */
export async function rename(where: string, from: string, to: string): Promise<FolderEntry> {
  await atRest()
  const got = await moveTo({ where, path: from, name: nameOf(from), kind: 'file', shown_as: null }, where, to)
  const at = atOf({ where, path: from })
  moved([{ from: at, to: { ...at, path: got.entry.path } }], [{ place: at.place, entry: got.entry }])
  noteDone({ what: parentOf(from) === parentOf(got.entry.path) ? `${told(nameOf(from))} named ${told(got.entry.name)}` : `${told(got.entry.name)} moved`, ids: got.undo ? [got.undo] : [] })
  bump(where)
  if (got.links_failed?.length) no(`The links in ${got.links_failed.map((l) => `${told(l.path)} (${l.why})`).join(', ')} still lead to the old name.`)
  return got.entry
}

/** The nth of many that are named alike: its own ending stays. */
export const numbered = (name: string, n: number, e: FolderEntry) => `${name} ${n}${e.kind === 'file' ? e.name.slice(stemOf(e.name).length) : ''}`
/** Names many things alike, with a number each: "Garden 1.jpg", "Garden 2.jpg". A name that is taken by something else is passed
    over. Undone together. */
export async function renameAll(where: string, all: FolderEntry[], name: string, onRenamed?: (from: string, to: FolderEntry) => void): Promise<void> {
  await atRest()
  const ids: string[] = [], failed: string[] = []
  let n = 0
  for (const e of all) {
    for (let tries = 0; tries < 500; tries++) {
      const next = numbered(name, ++n, e)
      if (next === e.name) break
      try {
        const got = await moveTo(thingOf(where, e), where, joined(parentOf(e.path), next)), at = atOf({ where, path: e.path })
        if (got.undo) ids.push(got.undo)
        moved([{ from: at, to: { ...at, path: got.entry.path } }], [{ place: at.place, entry: got.entry }])
        onRenamed?.(e.path, got.entry)
        break
      } catch (err) {
        if (err instanceof CoreProblem && err.status === 409) continue
        failed.push(`${told(e.name)}: ${said(err)}`)
        break
      }
    }
  }
  const did = `${plural(ids.length, 'thing')} renamed`
  if (ids.length) toast(`${did}.`, undoOf(noteDone({ what: did, ids })), 'task-done')
  if (failed.length) no(`Not renamed. ${failed.slice(0, 3).join(' ')}`)
  bump(where)
}

/** Makes an empty file, or a folder. Throws with the core's words. */
export async function make(where: string, path: string, kind: 'file' | 'folder'): Promise<FolderEntry> {
  const made = await (kind === 'folder' ? newFolder(where, path) : newFile(where, path)) as FolderEntry & { undo?: string | null }
  noteDone({ what: `${told(made.name)} made`, ids: made.undo ? [made.undo] : [] })
  bump(where)
  return made
}
/** Why something was not named so, in few words. */
export const taken = (e: unknown, name: string) => (e instanceof CoreProblem && e.status === 409 ? `${told(name)} is there already.` : said(e))

/* ───────── put there from this computer ───────── */

/** A file to be put somewhere, by its path from there on; or an empty folder. `shut`: the browser could not read it. */
export interface Put { path: string; file: File | null; shut?: boolean }

/** What was let go or pasted: also whole folders, with all that is in them. Asked for at once, and read then: the browser takes
    it back as soon as the event is over. */
export async function puttingOf(from: DataTransfer): Promise<Put[]> {
  const entries = [...from.items].filter((i) => i.kind === 'file').map((i) => ({ entry: i.webkitGetAsEntry?.() ?? null, file: i.getAsFile() }))
  if (!entries.length) return [...from.files].map((file) => ({ path: file.name, file }))
  const out: Put[] = []
  const walk = async (entry: FileSystemEntry, above: string) => {
    const path = joined(above, entry.name)
    if (entry.isFile) { out.push({ path, file: await new Promise<File>((ok, bad) => (entry as FileSystemFileEntry).file(ok, bad)) }); return }
    const reader = (entry as FileSystemDirectoryEntry).createReader()
    let some = 0
    // A browser gives a hundred at a time, and none when there are no more.
    for (;;) {
      const next = await new Promise<FileSystemEntry[]>((ok, bad) => reader.readEntries(ok, bad))
      if (!next.length) break
      some += next.length
      // One that cannot be read does not keep the others back.
      for (const e of next) await walk(e, path).catch(() => { out.push({ path: joined(path, e.name), file: null, shut: true }) })
    }
    if (!some) out.push({ path, file: null })
  }
  for (const { entry, file } of entries) {
    if (entry) await walk(entry, '').catch(() => { out.push(file && entry.isFile ? { path: file.name, file } : { path: entry.name, file: null, shut: true }) })
    else if (file) out.push({ path: file.name, file })
  }
  return out
}

/** So many go at once: many small files are quicker so, and large ones share the way. */
const AT_ONCE = 3
/** Puts files of this computer into a folder, and tells how far that is. Those that are there already are asked about before
    any is sent. */
export async function putFiles(files: (File | Put)[], where: string, folder: string, into: string): Promise<void> {
  const all = files.map((f): Put => (f instanceof File ? { path: f.webkitRelativePath || f.name, file: f } : f)).map((p) => ({ ...p, path: joined(folder, p.path) }))
  const list = all.filter((p): p is { path: string; file: File } => p.file !== null)
  if (!all.length) return
  const id = workId(), ends = new AbortController(), failed: string[] = all.filter((p) => p.shut).map((p) => `${told(nameOf(p.path))}: this browser could not read it.`)
  const ids = new Set<string>(), put: FolderEntry[] = []
  try {
    const there = list.length ? await areThere(where, list.map((p) => p.path)) : []
    const of = new Map(list.map((p) => [p.path, p.file]))
    let rules: Record<string, Rule> = {}, rest: Rule = 'ask'
    if (there.length) {
      const say = await askTaken(there.map((old) => ({ path: old.path, old, new: { ...entryAt(old.path), size: of.get(old.path)?.size ?? 0, modified: of.get(old.path)?.lastModified ?? null } })), 0, into, 'From this computer')
      if (!say) return
      ;({ there: rules, rest } = say)
    }
    const line = list.filter((p) => (rules[p.path] ?? (rest === 'ask' ? undefined : rest)) !== 'skip')
    for (const p of all) if (!p.file && !p.shut) await make(where, p.path, 'folder').catch(() => {})
    const since = Date.now(), whole = line.reduce((n, p) => n + p.file.size, 0), sent = new Map<string, number>()
    // Several go at once: the one named is the first that still goes.
    const going = new Set<string>()
    let next = 0, over = 0
    const tell = () => tellWork({ id, what: 'upload', name: seen(nameOf([...going][0] ?? line.at(-1)!.path)), done: [...sent.values()].reduce((a, b) => a + b, 0), all: whole, things_done: over, things: line.length, since, stop: () => ends.abort() }, id)
    const one = async () => {
      while (next < line.length && !ends.signal.aborted) {
        const n = next++, p = line[n]!
        going.add(p.path)
        tell()
        try {
          const got = await uploadFile(where, p.path, p.file, rules[p.path] ?? rest, `${id}-${n}`, id, (bytes) => { sent.set(p.path, Math.min(bytes, p.file.size)); tell() }, ends.signal)
          if (got.undo) ids.add(got.undo)
          if (got.entry) put.push(got.entry)
        } catch (e) { if (!ends.signal.aborted) failed.push(`${told(nameOf(p.path))}: ${taken(e, nameOf(p.path))}`) }
        sent.set(p.path, p.file.size)
        going.delete(p.path)
        over++
        tell()
      }
    }
    await Promise.all(Array.from({ length: AT_ONCE }, one))
    if (put.length) {
      const did = `${put.length === 1 ? told(put[0]!.name) : plural(put.length, 'file')} put in ${into}`
      toast(ends.signal.aborted ? `Stopped. ${put.length} of ${plural(line.length, 'file')} ${put.length === 1 ? 'is' : 'are'} in ${into}.` : `${did}.`, undoOf(noteDone({ what: did, ids: [...ids] })), 'task-done')
    } else if (ends.signal.aborted) toast('Stopped. Nothing was put there.')
    if (failed.length) no(`Not put in ${into}. ${failed.slice(0, 3).join(' ')}${failed.length > 3 ? ` And ${failed.length - 3} more.` : ''}`)
  } catch (e) { no(`Nothing was put in ${into}. ${said(e)}`) } finally { tellWork(null, id); bump(where) }
}

/** Asks for files of this computer, or for a whole folder of it. */
export function pickFiles(then: (files: File[]) => void, how: { folder?: boolean; one?: boolean } = {}) {
  const box = document.createElement('input')
  box.type = 'file'
  box.multiple = !how.one
  if (how.folder) box.webkitdirectory = true
  box.onchange = () => { const files = [...(box.files ?? [])]; if (files.length) then(files) }
  box.click()
}

/** Another file of this computer in the place of this one, under its name. What it was goes into the bin. */
export function replaceIt(where: string, e: FolderEntry) {
  pickFiles(([file]) => void (async () => {
    await atRest()
    const id = workId(), ends = new AbortController(), since = Date.now()
    const tell = (done: number) => tellWork({ id, what: 'upload', name: seen(e.name), done, all: file!.size, things_done: 0, things: 1, since, stop: () => ends.abort() }, id)
    tell(0)
    try {
      const got = await uploadFile(where, e.path, file!, 'replace', `${id}-0`, id, tell, ends.signal)
      const did = `${told(e.name)} replaced`
      toast(`${did}. What it was is in the bin.`, undoOf(noteDone({ what: did, ids: got.undo ? [got.undo] : [] })), 'task-done')
    } catch (err) { if (ends.signal.aborted) toast(`Stopped. ${told(e.name)} is as it was.`); else no(`${told(e.name)} was not replaced. ${said(err)}`) } finally { tellWork(null, id); bump(where) }
  })(), { one: true })
}

/* ───────── deleted ───────── */

/** Deletes things, each kept for 30 days: one word about it, with the way back. With `forGood`, and for what is too large to be
    kept, the person is asked first. Gives those that are gone. */
export async function remove(things: Dragged[], forGood = false): Promise<Dragged[]> {
  const list = outermost(things)
  if (!list.length || (forGood && !(await askForGood(what(list), '')))) return []
  await atRest()
  // Taken before: written later, a file would come back by itself.
  const edits = new Map(list.map((t) => [t, letGoDrafts(t.where, t.path)]))
  const find = (at: { place: string; path: string }) => list.find((t) => { const a = atOf(t); return a.place === at.place && a.path === at.path })
  const gone: Dragged[] = []
  try {
    const got = await deleteThings(list.map(atOf), forGood, workId())
    const went = got.gone.map(find).filter((t): t is Dragged => Boolean(t))
    gone.push(...went)
    const large = got.too_large.map(find).filter((t): t is Dragged => Boolean(t)), others = got.failed.filter((f) => !large.includes(find(f)!))
    if (went.length) {
      const did = `${what(went)} deleted${forGood ? ' for good' : ''}`
      toast(`${got.stopped ? 'Stopped. ' : ''}${did}.`, undoOf(noteDone({ what: did, ids: got.undo ? [got.undo] : [], gone: went.map(atOf), back: () => went.forEach((t) => edits.get(t)!()) })), 'task-done')
    }
    if (others.length) no(`Not deleted. ${why(others)}`)
    if (large.length && (await askForGood(what(large), large.length === 1 ? got.failed.find((f) => find(f) === large[0])!.why : 'They are too large to be kept for 30 days.'))) {
      const more = await deleteThings(large.map(atOf), true, workId())
      const really = more.gone.map(find).filter((t): t is Dragged => Boolean(t))
      gone.push(...really)
      if (really.length) toast(`${what(really)} deleted for good.`, undefined, 'task-done')
      if (more.failed.length) no(`Not deleted. ${why(more.failed)}`)
    }
  } catch (e) { no(`Not deleted. ${said(e)}`) }
  for (const [t, back] of edits) if (!gone.includes(t)) back()
  bump(...list.map((t) => t.where))
  return gone
}

/** Lets deleted things go for good: one, or all that these places keep. Asks first. */
export async function emptyBin(of: { where: string; id?: string }[], name: string): Promise<void> {
  if (!of.length || !(await askForGood(name, ''))) return
  const all = await Promise.allSettled(of.map((o) => letGoForGood(o.where, o.id)))
  const bad = all.find((r) => r.status === 'rejected')
  if (bad) no(`Not all of it was deleted. ${said(bad.reason)}`)
  else toast(`${name[0]!.toUpperCase()}${name.slice(1)} deleted for good.`, undefined, 'task-done')
  bump(...of.map((o) => o.where))
}

/* ───────── packed and unpacked ───────── */

/** Packs things into a new archive in a folder. */
export async function pack(things: Dragged[], where: string, folder: string): Promise<FolderEntry | null> {
  await atRest()
  try {
    const got = await packThings(things.map(atOf), where, folder, undefined, workId())
    const did = `${what(things)} packed into ${told(got.entry.name)}`
    toast(`${did}.${got.left_out.length ? ` Not in it: ${got.left_out.slice(0, 3).map(told).join(', ')}${got.left_out.length > 3 ? ` and ${got.left_out.length - 3} more` : ''}.` : ''}`, undoOf(noteDone({ what: did, ids: got.undo ? [got.undo] : [] })), 'task-done')
    return got.entry
  } catch (e) {
    if (e instanceof CoreProblem && e.code === 'stopped') toast('Stopped. No archive was made.')
    else no(`Not packed. ${said(e)}`)
    return null
  } finally { bump(where) }
}
/** Unpacks an archive beside itself. One with a password is asked for it. */
export async function unpack(where: string, e: Pick<FolderEntry, 'path' | 'name'>): Promise<FolderEntry | null> {
  try {
    let password: string | undefined
    for (;;) {
      const got = await unpackArchive(where, e.path, password, workId())
      if (got.password) {
        const said = await askPassword(e.name, got.password === 'wrong')
        if (!said) return null
        password = said
        continue
      }
      const did = `${told(e.name)} unpacked`, out = got.left_out
      toast(`${did}${got.entry ? ` into ${told(got.entry.name)}` : ''}.${out.length ? ` Left out: ${out.slice(0, 3).map(told).join(', ')}${out.length > 3 ? ` and ${out.length - 3} more` : ''}. Links, and names that lead out of an archive, are not made.` : ''}`, undoOf(noteDone({ what: did, ids: got.undo ? [got.undo] : [] })), 'task-done')
      return got.entry
    }
  } catch (err) {
    if (err instanceof CoreProblem && err.code === 'stopped') toast('Stopped. Nothing was unpacked.')
    else no(`${told(e.name)} was not unpacked. ${said(err)}`)
    return null
  } finally { bump(where) }
}

/** Saves files to where the browser keeps what it is given: a folder, and several at once, as one archive. */
export function download(where: string, all: FolderEntry[]) {
  const one = all.length === 1 && all[0]!.kind === 'file' ? all[0]! : null
  const a = document.createElement('a')
  a.href = one ? fileUrl(where, one.path) : packedUrl(all.map((e) => atOf({ where, path: e.path })))
  a.download = one?.name ?? ''
  a.click()
}

/** Another program of this computer, or its file manager. */
export const outside = (where: string, e: Pick<FolderEntry, 'path' | 'name'>, how: 'open' | 'choose' | 'show') => void atRest().then(() => openOutside(where, e.path, how)).catch((err: unknown) => no(`${told(e.name || 'The folder')} was not ${how === 'show' ? 'shown' : 'opened'}. ${said(err)}`))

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

/** Takes hold of things: all that is chosen, when the one taken hold of is. Let go on the desktop, or in another program, they
    are saved there, where the browser can do that. */
export function carry(e: DragEvent, first: Dragged, rest: Dragged[]) {
  const also = rest.filter((t) => t.path !== first.path), all = [first, ...also]
  e.dataTransfer.setData(DRAGGED, JSON.stringify(also.length ? { ...first, also } satisfies Carried : first))
  e.dataTransfer.setData('text/plain', all.map((t) => t.path).join('\n'))
  const one = !also.length && first.kind === 'file', url = one ? fileUrl(first.where, first.path) : packedUrl(all.map(atOf))
  // A colon ends the name there.
  e.dataTransfer.setData('DownloadURL', `application/octet-stream:${one ? first.name.replace(/[:\r\n]/g, '_') : `${also.length ? 'Files' : first.name.replace(/[:\r\n]/g, '_')}.zip`}:${new URL(url, location.href).href}`)
  e.dataTransfer.effectAllowed = 'copyMove'
}
const isCopy = (e: DragEvent) => e.ctrlKey || e.altKey
export function takesFiles(e: DragEvent): boolean {
  const types = [...e.dataTransfer.types]
  if (!types.includes(DRAGGED) && !types.includes('Files')) return false
  e.dataTransfer.dropEffect = isCopy(e) || !types.includes(DRAGGED) ? 'copy' : 'move'
  return true
}
/** What is let go: things of a place; none for what comes from elsewhere. */
export function carriedBy(e: DragEvent): Dragged[] {
  try { const c = JSON.parse(e.dataTransfer.getData(DRAGGED)) as Carried; return c?.path === undefined ? [] : allOf(c) } catch { return [] }
}
/** Lets go of what is dragged over a folder: a thing of a place is moved there (with Ctrl or Alt, copied), a file or a folder of
    the computer is put there. */
export async function letGoIn(e: DragEvent, where: string, folder: string, into: string) {
  e.preventDefault()
  if ([...e.dataTransfer.types].includes(DRAGGED)) {
    await bring(carriedBy(e), where, folder, isCopy(e), into)
  } else await putFiles(await puttingOf(e.dataTransfer), where, folder, into)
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
