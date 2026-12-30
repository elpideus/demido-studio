/* What can be done with the files of a list: the menu of one or of many, the keys every file manager has, a name changed where
   it stands, and what is asked before something goes for good. */
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import { useNavigate } from 'react-router'
import { AppWindow, ArrowLeftRight, ClipboardCopy, ClipboardPaste, Copy, CopyPlus, Download, FilePlus, FileUp, FolderInput, FolderOpen, FolderPlus, Network, PackageOpen, PackagePlus, PenLine, Scissors, FolderSearch, SquareArrowOutUpRight, Trash2, Wallpaper } from 'lucide-react'
import { usePlaces, type Place } from '@/data/places'
import type { FolderEntry } from '@/data/session-files'
import { setSetting, setting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { pictureFromPlace, readWallpapers, SETTING } from '@/data/wallpaper'
import { open as openWindow } from '@/desktop/store'
import { Icon, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { plural } from '@/ui/format'
import { useKeysHere } from '@/ui/keys'
import { NameIt } from './ask'
import { ARCHIVE, joined, parentOf, seen, signOf, stemOf, told, WALLPAPER } from './kinds'
import { bring, download, hold, make, numbered, outside, pack, paste, remove, rename, renameAll, replaceIt, taken, thingOf, unpack, useHeld, what } from './ops'
import { Questions } from './questions'
import { redoLast, undoLast } from './undo'
import { WhereTo } from './where-to'

/** Where a file, or a folder, is opened by an address: from the Vault, and in a window of its own. */
export const fileAddress = (placeId: string, e: Pick<FolderEntry, 'path' | 'kind'>) => `/files?place=${encodeURIComponent(placeId)}&${e.kind === 'folder' ? 'in' : 'open'}=${encodeURIComponent(e.path)}`
export const noteAddress = (placeId: string, path: string) => `/vault/${encodeURIComponent(placeId)}/${path.split('/').map(encodeURIComponent).join('/')}`
const wm = () => setting('appearance.desktop', true)

/** The name of a thing, changed where it stands. A note is named without its ending. */
export function Naming({ where, entry, note, onDone }: { where: string; entry: FolderEntry; note?: boolean; onDone: (to: FolderEntry | null) => void }) {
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
    // A space at the end of what is typed is a slip; one the name had is its own.
    const to = first === first.trim() ? name.trim() : name
    if (!to.trim() || to === first) { over.current = true; end(null, left); return }
    if (to.includes('/') || (to.includes('\\') && !first.includes('\\'))) { toast('A name has no “/” in it. “Move to…” puts it in another folder.', undefined, 'task-failed'); if (left) { over.current = true; onDone(null) } return }
    over.current = true
    try {
      end(await rename(where, entry.path, joined(parentOf(entry.path), note ? to + entry.name.slice(first.length) : to)), left)
    } catch (e) {
      const why = taken(e, to)
      toast(why.endsWith('already.') ? why : `Not renamed. ${why}`, undefined, 'task-failed')
      if (left) onDone(null)
      else { over.current = false; box.current?.select() }
    }
  }
  return <input ref={box} className="d-input files__naming" aria-label={`A new name for ${seen(entry.name)}`} value={name} spellCheck={false} autoComplete="off" onChange={(e) => setName(e.target.value)}
    onBlur={() => void go(true)} onKeyDown={(e) => { if (e.nativeEvent.isComposing) return; if (e.key === 'Enter') { e.preventDefault(); void go(false) } else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); over.current = true; end(null, false) } }} />
}

/** Another folder shown beside this one. */
export interface OtherSide { where: string; path: string; into: string }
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
  other?: OtherSide | null
  /** What else can be done with a thing here. */
  more?: (e: FolderEntry) => MenuEntry[]
  /** Shows what is known of what is chosen. */
  onAbout?: () => void
}
export interface VaultActs { onNew: (folder: string) => void; onNewFolder: (folder: string) => void; more?: (e: FolderEntry) => MenuEntry[] }

/** F2, pressed anywhere in a window but in a field: the name of what is open there is written on. */
export const forItsName = (e: globalThis.KeyboardEvent) => e.key === 'F2' && !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey && !/^(INPUT|TEXTAREA)$/.test((e.target as Element | null)?.tagName ?? '')
/** The same, for what is drawn later than the window around it: it stands in it, and is not seen. */
export function RenameKey({ onPress }: { onPress: () => void }) {
  const at = useRef<HTMLSpanElement>(null)
  useKeysHere(at, true, (e) => { if (forItsName(e)) { e.preventDefault(); onPress() } })
  return <span ref={at} hidden />
}

export function useActs({ where, place, onOpen, onGo, onRenamed, onDeleted, vault, other, more, onAbout }: ActsOf) {
  const navigate = useNavigate()
  const held = useHeld()
  const here = usePlaces((s) => s.here)
  const [naming, setNaming] = useState<string | null>(null)
  const [asking, setAsking] = useState<{ what: 'move' | 'new' | 'many'; all: FolderEntry[] } | null>(null)

  /** The whole path where the place is known: what another program wants. */
  const wholePath = (e: FolderEntry) => (place ? joined(place.path.replace(/\/$/, ''), e.path) : e.path)
  const things = (all: FolderEntry[]) => all.map((e) => thingOf(where, e))
  const del = (all: FolderEntry[], forGood = false) => void remove(things(all), forGood).then((gone) => { for (const t of gone) onDeleted?.(t.path) })
  const renamed = (from: string, to: FolderEntry | null) => { setNaming(null); if (to) onRenamed?.(from, to) }
  const copyPaths = (all: FolderEntry[]) => void copyText(all.map(wholePath).join('\n'), all.length === 1 ? 'The path is copied.' : 'The paths are copied.')
  const wallpaper = (e: FolderEntry) => void pictureFromPlace(place!.id, e.path).then((p) => { setSetting(SETTING, `picture:${p.id}`); void readWallpapers(); toast(`${told(e.name)} is the wallpaper now.`, undefined, 'task-done') }, (err: Error) => toast(`Not the wallpaper. ${err.message}`, undefined, 'task-failed'))
  const packed = (all: FolderEntry[]) => void pack(things(all), where, parentOf(all[0]!.path))
  const across = (all: FolderEntry[]): MenuEntry[] => (other ? [{ kind: 'more', label: 'To the other side', lead: <Icon icon={ArrowLeftRight} size="sm" />, items: [
    { label: `Copy to ${seen(other.into)}`, lead: <Icon icon={Copy} size="sm" />, onSelect: () => void bring(things(all), other.where, other.path, true, other.into) },
    { label: `Move to ${seen(other.into)}`, lead: <Icon icon={FolderInput} size="sm" />, onSelect: () => void bring(things(all), other.where, other.path, false, other.into) },
  ] }] : [])

  /** What can be done with these: one, or all that are chosen. */
  const menu = (all: FolderEntry[], fold?: { open: boolean; toggle: () => void }): MenuEntry[] => {
    const e = all[0]
    if (!e) return []
    if (all.length > 1) return [
      { kind: 'label', label: plural(all.length, 'thing') },
      { label: 'Cut', hint: 'Ctrl+X', lead: <Icon icon={Scissors} size="sm" />, onSelect: () => hold(things(all), true) },
      { label: 'Copy', hint: 'Ctrl+C', lead: <Icon icon={Copy} size="sm" />, onSelect: () => hold(things(all), false) },
      { label: 'Rename them…', hint: 'F2', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => setAsking({ what: 'many', all }) },
      { label: 'Move or copy to…', lead: <Icon icon={FolderInput} size="sm" />, onSelect: () => setAsking({ what: 'move', all }) },
      ...across(all),
      { kind: 'sep' },
      { label: 'Download', hint: 'as one archive', lead: <Icon icon={Download} size="sm" />, onSelect: () => download(where, all) },
      { label: 'Pack into an archive', lead: <Icon icon={PackagePlus} size="sm" />, onSelect: () => packed(all) },
      { label: 'Copy the paths', hint: 'Ctrl+Shift+C', lead: <Icon icon={ClipboardCopy} size="sm" />, onSelect: () => copyPaths(all) },
      { kind: 'sep' },
      { label: `Delete ${plural(all.length, 'thing')}`, hint: 'can be put back', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => del(all) },
    ]
    const folder = e.kind === 'folder', note = place?.kind === 'vault' && !folder && e.name.toLowerCase().endsWith('.md')
    const list: (MenuEntry | false | undefined | null)[] = [
      folder && !onGo && fold ? { label: fold.open ? 'Fold' : 'Unfold', lead: <Icon icon={FolderOpen} size="sm" />, onSelect: fold.toggle } : { label: 'Open', lead: <Icon icon={folder ? FolderOpen : signOf(e)} size="sm" />, onSelect: () => (folder ? onGo?.(e.path) : onOpen(e)) },
      place && wm() && { label: 'Open in a new window', lead: <Icon icon={AppWindow} size="sm" />, onSelect: () => void openWindow(vault && note ? noteAddress(place.id, e.path) : fileAddress(place.id, e), { fresh: true }) },
      note && !vault && { label: 'Open in the Vault', lead: <Icon icon={Network} size="sm" />, onSelect: () => navigate(noteAddress(place!.id, e.path)) },
      // On that computer's own screen: only for who sits at it.
      here && !folder && { kind: 'more', label: 'Open with', lead: <Icon icon={SquareArrowOutUpRight} size="sm" />, items: [
        { label: 'Its usual program', onSelect: () => outside(where, e, 'open') },
        { label: 'Choose a program…', onSelect: () => outside(where, e, 'choose') },
      ] },
      here && { label: 'Show in the file manager', lead: <Icon icon={FolderSearch} size="sm" />, onSelect: () => outside(where, e, 'show') },
      !folder && ARCHIVE.test(e.name) && { label: 'Unpack', lead: <Icon icon={PackageOpen} size="sm" />, onSelect: () => void unpack(where, e) },
      // Copied, so that it stays when the file moves (DECISIONS I12).
      place && !folder && WALLPAPER.test(e.name) && { label: 'Use as the wallpaper', lead: <Icon icon={Wallpaper} size="sm" />, onSelect: () => wallpaper(e) },
      vault && place && { label: 'Show it in Files', lead: <Icon icon={FolderOpen} size="sm" />, onSelect: () => navigate(fileAddress(place.id, e)) },
      ...(vault?.more?.(e) ?? []),
      ...(more?.(e) ?? []),
      folder && vault && { label: 'New note here', lead: <Icon icon={FilePlus} size="sm" />, onSelect: () => vault.onNew(e.path) },
      folder && vault && { label: 'New folder in it…', lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => vault.onNewFolder(e.path) },
      folder && !vault && { label: 'New file here…', lead: <Icon icon={FilePlus} size="sm" />, onSelect: () => setAsking({ what: 'new', all: [e] }) },
      { kind: 'sep' },
      { label: 'Cut', hint: 'Ctrl+X', lead: <Icon icon={Scissors} size="sm" />, onSelect: () => hold(things(all), true) },
      { label: 'Copy', hint: 'Ctrl+C', lead: <Icon icon={Copy} size="sm" />, onSelect: () => hold(things(all), false) },
      folder && held.things.length > 0 && { label: 'Paste into it', lead: <Icon icon={ClipboardPaste} size="sm" />, onSelect: () => void paste(where, e.path, e.name) },
      { label: 'Make a copy', lead: <Icon icon={CopyPlus} size="sm" />, onSelect: () => void bring(things(all), where, parentOf(e.path), true, 'the same folder') },
      { label: 'Rename', hint: 'F2', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => setNaming(e.path) },
      { label: 'Move or copy to…', lead: <Icon icon={FolderInput} size="sm" />, onSelect: () => setAsking({ what: 'move', all }) },
      ...across(all),
      { kind: 'sep' },
      { label: 'Download', hint: folder ? 'as an archive' : undefined, lead: <Icon icon={Download} size="sm" />, onSelect: () => download(where, all) },
      !folder && { label: 'Replace with a file…', hint: 'of this computer', lead: <Icon icon={FileUp} size="sm" />, onSelect: () => replaceIt(where, e) },
      { label: 'Pack into an archive', lead: <Icon icon={PackagePlus} size="sm" />, onSelect: () => packed(all) },
      { label: 'Copy the path', hint: 'Ctrl+Shift+C', lead: <Icon icon={ClipboardCopy} size="sm" />, onSelect: () => copyPaths(all) },
      { kind: 'sep' },
      { label: 'Delete', hint: 'can be put back', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => del(all) },
    ]
    return list.filter((m): m is MenuEntry => Boolean(m))
  }

  /** The keys for what is chosen. True when it was one of them. */
  const keys = (e: KeyboardEvent, all: FolderEntry[], here: string, into: string): boolean => {
    const mod = (e.ctrlKey || e.metaKey) && !e.altKey, plain = mod && !e.shiftKey, k = e.key.toLowerCase()
    if (e.key === 'F2' && all.length) { if (all.length === 1) setNaming(all[0]!.path); else setAsking({ what: 'many', all }) }
    else if ((e.key === 'Delete' || (mod && e.key === 'Backspace')) && all.length) del(all, e.shiftKey)
    else if (plain && (k === 'c' || k === 'x') && all.length) { hold(things(all), k === 'x'); toast(`${what(all)} ${k === 'x' ? 'cut' : 'copied'}: Ctrl+V puts ${all.length === 1 ? 'it' : 'them'} in a folder.`) }
    else if (mod && e.shiftKey && k === 'c' && all.length) copyPaths(all)
    else if (plain && k === 'v' && held.things.length) void paste(where, here, into)
    else if (e.key === 'Enter' && e.altKey && onAbout && all.length) onAbout()
    else if (plain && k === 'z') { if (!undoLast()) toast('Nothing to undo.') }
    else if ((plain && k === 'y') || (mod && e.shiftKey && k === 'z')) { if (!redoLast()) toast('Nothing to do again.') }
    else return false
    e.preventDefault()
    return true
  }

  const first = asking?.all[0]
  const dialogs: ReactNode = <>
    {asking?.what === 'move' && <WhereTo things={things(asking.all)} from={{ where, path: parentOf(first!.path) }} onClose={() => setAsking(null)} />}
    {asking?.what === 'new' && <NameIt title="A new file" text={`In ${told(first!.name)}.`} label="Its name" initial={place?.kind === 'vault' ? 'Untitled.md' : 'notes.md'} action="Make it" onClose={() => setAsking(null)}
      done={async (name) => { try { onOpen(await make(where, joined(first!.path, name), 'file')); return null } catch (err) { return taken(err, name) } }} />}
    {asking?.what === 'many' && <NameIt title={`Rename ${plural(asking.all.length, 'thing')}`} text="They are numbered in the order they are listed, and keep their endings." label="A name for all of them" initial={stemOf(first!.name).replace(/\s*\d+$/, '') || stemOf(first!.name)} action="Rename them" sample={(name) => `${asking.all.slice(0, 2).map((e, i) => seen(numbered(name, i + 1, e))).join(', ')}${asking.all.length > 2 ? '…' : ''}`} onClose={() => setAsking(null)}
      done={async (name) => { if (/[\\/]/.test(name)) return 'A name has no “/” in it.'; await renameAll(where, asking.all, name, onRenamed); return null }} />}
    <Questions />
  </>
  return { menu, keys, naming, setNaming, renamed, dialogs, cut: held.cut ? held.things.filter((t) => t.where === where).map((t) => t.path) : [] }
}
