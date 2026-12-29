/* What can be done with the files of a list: the menu of one or of many, the keys every file manager has, a name changed where
   it stands, and what is asked before something goes for good. */
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import { useNavigate } from 'react-router'
import { AppWindow, ClipboardCopy, ClipboardPaste, Copy, CopyPlus, Download, FilePlus, FolderInput, FolderOpen, FolderPlus, Network, PenLine, Scissors, Trash2, Wallpaper } from 'lucide-react'
import { CoreProblem } from '@/data/core'
import type { Place } from '@/data/places'
import { fileUrl, newFile, renameFile, useFolderTicks, type FolderEntry } from '@/data/session-files'
import { setSetting, setting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { pictureFromPlace, readWallpapers, SETTING } from '@/data/wallpaper'
import { open as openWindow } from '@/desktop/store'
import { Icon, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { plural } from '@/ui/format'
import { ForGood, NameIt } from './ask'
import { joined, parentOf, signOf, stemOf, WALLPAPER } from './kinds'
import { atRest, bring, hold, letGoDrafts, paste, remove, thingOf, useHeld } from './ops'

/** Where a file, or a folder, is opened by an address: from the Vault, and in a window of its own. */
export const fileAddress = (placeId: string, e: Pick<FolderEntry, 'path' | 'kind'>) => `/files?place=${encodeURIComponent(placeId)}&${e.kind === 'folder' ? 'in' : 'open'}=${encodeURIComponent(e.path)}`
export const noteAddress = (placeId: string, path: string) => `/vault/${encodeURIComponent(placeId)}/${path.split('/').map(encodeURIComponent).join('/')}`
const wm = () => setting('appearance.desktop', true)

/** Saves a file to where the browser keeps what it is given. */
export function download(where: string, e: FolderEntry) {
  const a = document.createElement('a')
  a.href = fileUrl(where, e.path)
  a.download = e.name
  a.click()
}

/** A name being changed, in the row it is the name of: the ending stays unless the person means to change it. Enter or leaving
    it changes the name, Escape leaves it as it was. */
export function Naming({ where, entry, note, onDone }: { where: string; entry: FolderEntry; /** Without the ending a note has, which stays. */ note?: boolean; onDone: (to: FolderEntry | null) => void }) {
  const first = note ? stemOf(entry.name) : entry.name
  const [name, setName] = useState(first)
  const box = useRef<HTMLInputElement>(null)
  const over = useRef(false)
  /** The list it is in, which gets the keyboard back when a key ended it. */
  const list = useRef<HTMLElement | null>(null)
  useEffect(() => { const el = box.current; list.current = el?.closest<HTMLElement>('[role="tree"], [role="listbox"]') ?? null; el?.focus(); el?.setSelectionRange(0, entry.kind === 'folder' ? entry.name.length : stemOf(entry.name).length) }, [entry])
  const end = (to: FolderEntry | null, left: boolean) => { onDone(to); if (!left) window.requestAnimationFrame(() => list.current?.focus({ preventScroll: true })) }
  const go = async (left: boolean) => {
    if (over.current) return
    const to = name.trim()
    if (!to || to === first) { over.current = true; end(null, left); return }
    if (/[\\/]/.test(to)) { toast('A name has no “/” in it. “Move to…” puts it in another folder.', undefined, 'task-failed'); if (left) { over.current = true; onDone(null) } return }
    over.current = true
    try {
      await atRest()
      end(await renameFile(where, entry.path, joined(parentOf(entry.path), note ? to + entry.name.slice(first.length) : to)), left)
    } catch (e) {
      toast(e instanceof CoreProblem && e.status === 409 ? `${to} is there already.` : `Not renamed. ${(e as Error).message}`, undefined, 'task-failed')
      if (left) onDone(null)
      else { over.current = false; box.current?.select() }
    }
  }
  return <input ref={box} className="d-input files__naming" aria-label={`A new name for ${entry.name}`} value={name} spellCheck={false} autoComplete="off" onChange={(e) => setName(e.target.value)}
    onBlur={() => void go(true)} onKeyDown={(e) => { if (e.nativeEvent.isComposing) return; if (e.key === 'Enter') { e.preventDefault(); void go(false) } else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); over.current = true; end(null, false) } }} />
}

export interface ActsOf {
  where: string
  /** Known in Files; a session's own panel knows only its folder. */
  place?: Place | null
  onOpen: (e: FolderEntry) => void
  /** Goes into a folder; without it, a folder opens where it stands. */
  onGo?: (path: string) => void
  onRenamed?: (from: string, to: FolderEntry) => void
  onDeleted?: (path: string) => void
  /** In the Vault: a note opens there, also in a window of its own, a new one is made without asking, and there is more to do
      with one. */
  vault?: VaultActs
}
export interface VaultActs { onNew: (folder: string) => void; onNewFolder: (folder: string) => void; more?: (e: FolderEntry) => MenuEntry[] }

export function useActs({ where, place, onOpen, onGo, onRenamed, onDeleted, vault }: ActsOf) {
  const navigate = useNavigate()
  const held = useHeld()
  const bump = useFolderTicks((s) => s.bump)
  const [naming, setNaming] = useState<string | null>(null)
  const [asking, setAsking] = useState<{ what: 'move' | 'new'; entry: FolderEntry } | null>(null)
  const [tooBig, setTooBig] = useState<{ entry: FolderEntry; why: string }[]>([])

  /** The whole path where the place is known: what another program wants. */
  const wholePath = (e: FolderEntry) => (place ? joined(place.path.replace(/\/$/, ''), e.path) : e.path)
  const things = (all: FolderEntry[]) => all.map((e) => thingOf(where, e))
  const gone = (all: FolderEntry[], still: { entry: FolderEntry }[]) => { for (const e of all) if (!still.some((s) => s.entry === e)) onDeleted?.(e.path) }
  const del = (all: FolderEntry[]) => void remove(where, all).then((big) => { setTooBig(big); gone(all, big) })
  const renamed = (from: string, to: FolderEntry | null) => { setNaming(null); if (to) { bump(where); onRenamed?.(from, to) } }
  const wallpaper = (e: FolderEntry) => void pictureFromPlace(place!.id, e.path).then((p) => { setSetting(SETTING, `picture:${p.id}`); void readWallpapers(); toast(`${e.name} is the wallpaper now.`, undefined, 'task-done') }, (err: Error) => toast(`Not the wallpaper. ${err.message}`, undefined, 'task-failed'))

  /** What can be done with these: one, or all that are chosen. */
  const menu = (all: FolderEntry[], fold?: { open: boolean; toggle: () => void }): MenuEntry[] => {
    const e = all[0]
    if (!e) return []
    if (all.length > 1) return [
      { kind: 'label', label: plural(all.length, 'thing') },
      { label: 'Cut', hint: 'Ctrl+X', lead: <Icon icon={Scissors} size="sm" />, onSelect: () => hold(things(all), true) },
      { label: 'Copy', hint: 'Ctrl+C', lead: <Icon icon={Copy} size="sm" />, onSelect: () => hold(things(all), false) },
      { label: 'Copy the paths', lead: <Icon icon={ClipboardCopy} size="sm" />, onSelect: () => void copyText(all.map(wholePath).join('\n')) },
      { kind: 'sep' },
      { label: `Delete ${plural(all.length, 'thing')}`, hint: 'can be put back', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => del(all) },
    ]
    const folder = e.kind === 'folder', note = place?.kind === 'vault' && !folder && e.name.toLowerCase().endsWith('.md')
    const list: (MenuEntry | false | undefined | null)[] = [
      folder && !onGo && fold ? { label: fold.open ? 'Fold' : 'Unfold', lead: <Icon icon={FolderOpen} size="sm" />, onSelect: fold.toggle } : { label: 'Open', lead: <Icon icon={folder ? FolderOpen : signOf(e)} size="sm" />, onSelect: () => (folder ? onGo?.(e.path) : onOpen(e)) },
      place && wm() && { label: 'Open in a new window', lead: <Icon icon={AppWindow} size="sm" />, onSelect: () => void openWindow(vault && note ? noteAddress(place.id, e.path) : fileAddress(place.id, e), { fresh: true }) },
      note && !vault && { label: 'Open in the Vault', lead: <Icon icon={Network} size="sm" />, onSelect: () => navigate(noteAddress(place!.id, e.path)) },
      // Copied, so that it stays when the file moves (DECISIONS I12).
      place && !folder && WALLPAPER.test(e.name) && { label: 'Use as the wallpaper', lead: <Icon icon={Wallpaper} size="sm" />, onSelect: () => wallpaper(e) },
      vault && place && { label: 'Show it in Files', lead: <Icon icon={FolderOpen} size="sm" />, onSelect: () => navigate(fileAddress(place.id, e)) },
      ...(vault?.more?.(e) ?? []),
      folder && vault && { label: 'New note here', lead: <Icon icon={FilePlus} size="sm" />, onSelect: () => vault.onNew(e.path) },
      folder && vault && { label: 'New folder in it…', lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => vault.onNewFolder(e.path) },
      folder && !vault && { label: 'New file here…', lead: <Icon icon={FilePlus} size="sm" />, onSelect: () => setAsking({ what: 'new', entry: e }) },
      { kind: 'sep' },
      { label: 'Rename', hint: 'F2', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => setNaming(e.path) },
      { label: 'Move to…', lead: <Icon icon={FolderInput} size="sm" />, onSelect: () => setAsking({ what: 'move', entry: e }) },
      { label: 'Cut', hint: 'Ctrl+X', lead: <Icon icon={Scissors} size="sm" />, onSelect: () => hold(things(all), true) },
      { label: 'Copy', hint: 'Ctrl+C', lead: <Icon icon={Copy} size="sm" />, onSelect: () => hold(things(all), false) },
      folder && held.things.length > 0 && { label: 'Paste into it', lead: <Icon icon={ClipboardPaste} size="sm" />, onSelect: () => void paste(where, e.path, e.name) },
      { label: 'Make a copy', lead: <Icon icon={CopyPlus} size="sm" />, onSelect: () => void bring(things(all), where, parentOf(e.path), true, 'the same folder') },
      { kind: 'sep' },
      !folder && { label: 'Download', lead: <Icon icon={Download} size="sm" />, onSelect: () => download(where, e) },
      { label: 'Copy the path', lead: <Icon icon={ClipboardCopy} size="sm" />, onSelect: () => void copyText(wholePath(e)) },
      { kind: 'sep' },
      { label: 'Delete', hint: 'can be put back', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => del(all) },
    ]
    return list.filter((m): m is MenuEntry => Boolean(m))
  }

  /** The keys for what is chosen. True when it was one of them. */
  const keys = (e: KeyboardEvent, all: FolderEntry[], here: string, into: string): boolean => {
    const mod = e.ctrlKey || e.metaKey, k = e.key.toLowerCase()
    if (e.key === 'F2' && all.length === 1) setNaming(all[0]!.path)
    else if ((e.key === 'Delete' || (mod && e.key === 'Backspace')) && all.length) del(all)
    else if (mod && !e.shiftKey && !e.altKey && (k === 'c' || k === 'x') && all.length) { hold(things(all), k === 'x'); toast(`${all.length === 1 ? all[0]!.name : plural(all.length, 'thing')} ${k === 'x' ? 'cut' : 'copied'}: Ctrl+V puts ${all.length === 1 ? 'it' : 'them'} in a folder.`) }
    else if (mod && !e.shiftKey && !e.altKey && k === 'v' && held.things.length) void paste(where, here, into)
    else return false
    e.preventDefault()
    return true
  }

  const big = tooBig[0]
  const dialogs: ReactNode = <>
    {asking?.what === 'move' && <NameIt title={`Move ${asking.entry.name}`} text="Where it goes in this place, and what it is called there. In a vault, the links to it are kept leading to it." initial={asking.entry.path} action="Move it" onClose={() => setAsking(null)}
      done={async (to) => { try { await atRest(); const moved = await renameFile(where, asking.entry.path, to); bump(where); onRenamed?.(asking.entry.path, moved); if (parentOf(moved.path) !== parentOf(asking.entry.path)) toast(`${moved.name} moved to ${parentOf(moved.path).split('/').at(-1) || place?.name || 'the folder'}.`, undefined, 'task-done'); return null } catch (err) { return err instanceof CoreProblem && err.status === 409 ? `${to} is there already.` : (err as Error).message } }} />}
    {asking?.what === 'new' && <NameIt title="A new file" text={`In ${asking.entry.name}.`} label="Its name" initial={place?.kind === 'vault' ? 'Untitled.md' : 'notes.md'} action="Make it" onClose={() => setAsking(null)}
      done={async (name) => { try { const made = await newFile(where, joined(asking.entry.path, name)); bump(where); onOpen(made); return null } catch (err) { return err instanceof CoreProblem && err.status === 409 ? `${name} is there already.` : (err as Error).message } }} />}
    {big && <ForGood key={big.entry.path} session={where} entry={big.entry} why={big.why} onClose={() => setTooBig((t) => t.slice(1))}
      onDone={() => { setTooBig((t) => t.slice(1)); letGoDrafts(where, big.entry.path); bump(where); onDeleted?.(big.entry.path) }} />}
  </>
  return { menu, keys, naming, setNaming, renamed, dialogs, cut: held.cut ? held.things.filter((t) => t.where === where).map((t) => t.path) : [] }
}
