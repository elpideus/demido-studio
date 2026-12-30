/* The person's bookmarks at the left: in folders, in the order they want, moved with the mouse or from the menu, and taken
   over from another browser's file or written to one (DECISIONS Z29). */
import { useMemo, useRef, useState, type DragEvent, type ReactNode } from 'react'
import { ArrowDown, ArrowUp, Copy, ExternalLink, FileDown, FileUp, Folder, FolderInput, FolderOpen, FolderPlus, PenLine, Star, StarOff, Trash2 } from 'lucide-react'
import { toast } from '@/data/toasts'
import { Button, Dialog, Icon, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { count, plural } from '@/ui/format'
import { Group, Row, Some } from '@/ui/list'
import { SiteIcon } from './icon'
import { addFolder, bringIn, byFolder, change, FILE, foldersOf, isFolder, move, named, pagesIn, takeOff, useKept, type Bookmark } from './kept'
import type { Goes } from './places'

const OPEN = 'demido.browser.folders'
const wasOpen = (): string[] => { try { const got: unknown = JSON.parse(localStorage.getItem(OPEN) ?? '[]'); return Array.isArray(got) ? got.filter((x) => typeof x === 'string') : [] } catch { return [] } }

/** The most pages of a folder that are opened at once. */
const AT_ONCE = 30
const icon = (i: typeof Star) => <Icon icon={i} size="sm" />

type Asked = { kind: 'edit'; of: Bookmark } | { kind: 'folder'; in: string | null } | { kind: 'delete'; of: Bookmark; pages: number }

/** What can be done with a bookmark or a folder, and what it asks. */
export function useMarkMenu(goes: Goes) {
  const bookmarks = useKept((s) => s.bookmarks)
  const all = useMemo(() => byFolder(bookmarks), [bookmarks])
  const [asked, setAsked] = useState<Asked | null>(null)
  const of = (b: Bookmark): MenuEntry[] => {
    const beside = all.get(b.folder) ?? [], at = beside.indexOf(b)
    const to = foldersOf(all, b.id)
    const pages = isFolder(b) ? pagesIn(all, b.id) : []
    const moving: MenuEntry[] = [
      ...(to.length ? [{ kind: 'more' as const, label: 'Move to', lead: icon(FolderInput), items: [
        { label: 'No folder', checked: b.folder === null, onSelect: () => void move(b, { folder: '' }) },
        ...to.map((f) => ({ label: f.path, checked: b.folder === f.id, onSelect: () => void move(b, { folder: f.id }) })),
      ] }] : []),
      { label: 'Up', lead: icon(ArrowUp), disabled: at <= 0, onSelect: () => void move(b, { before: beside[at - 1].id }) },
      { label: 'Down', lead: icon(ArrowDown), disabled: at < 0 || at === beside.length - 1, onSelect: () => void move(b, beside[at + 2] ? { before: beside[at + 2].id } : { folder: b.folder ?? '' }) },
    ]
    if (b.address === null) return [
      { label: pages.length > AT_ONCE ? `Open the first ${AT_ONCE}` : `Open ${pages.length === 1 ? 'its page' : `its ${plural(pages.length, 'page')}`}`, lead: icon(ExternalLink), disabled: !pages.length, onSelect: () => { for (const p of pages.slice(0, AT_ONCE)) goes.open(p.address, true) } },
      { label: 'New folder in it…', lead: icon(FolderPlus), onSelect: () => setAsked({ kind: 'folder', in: b.id }) },
      { label: 'Rename…', lead: icon(PenLine), onSelect: () => setAsked({ kind: 'edit', of: b }) },
      ...moving,
      { kind: 'sep' },
      { label: (all.get(b.id) ?? []).length ? 'Delete the folder…' : 'Delete the folder', danger: true, lead: icon(Trash2), onSelect: () => ((all.get(b.id) ?? []).length ? setAsked({ kind: 'delete', of: b, pages: pages.length }) : void takeOff(b)) },
    ]
    const address = b.address
    return [
      { label: 'Open in a new tab', lead: icon(ExternalLink), onSelect: () => goes.open(address, true) },
      { label: 'Copy the address', lead: icon(Copy), onSelect: () => void copyText(address) },
      { label: 'Change…', lead: icon(PenLine), onSelect: () => setAsked({ kind: 'edit', of: b }) },
      ...moving,
      { kind: 'sep' },
      { label: 'Take the bookmark off', lead: icon(StarOff), onSelect: () => void takeOff(b) },
    ]
  }
  const shut = () => setAsked(null)
  const dialog: ReactNode = asked?.kind === 'delete'
    ? <Dialog open onOpenChange={(o) => !o && shut()} title={`Delete ${asked.of.title}?`} text={asked.pages ? `${asked.pages === 1 ? 'The bookmark' : `The ${plural(asked.pages, 'bookmark')}`} in it ${asked.pages === 1 ? 'goes' : 'go'} with it, for good.` : 'The folders in it go with it.'}
        actions={<><Button onClick={shut}>Cancel</Button><Button variant="danger" onClick={() => { void takeOff(asked.of); shut() }}>Delete the folder</Button></>} />
    : asked && <Edit key={asked.kind === 'edit' ? asked.of.id : 'new'} of={asked.kind === 'edit' ? asked.of : null} within={asked.kind === 'folder' ? asked.in : null} onClose={shut} />
  return { of, all, dialog, newFolder: () => setAsked({ kind: 'folder', in: null }) }
}

export function Bookmarks({ goes }: { goes: Goes }) {
  const menu = useMarkMenu(goes)
  const { all } = menu
  const [open, setOpen] = useState(() => new Set(wasOpen()))
  const file = useRef<HTMLInputElement>(null)
  const lifted = useRef<Bookmark | null>(null)
  const [drop, setDrop] = useState<{ id: string; at: 'before' | 'after' | 'into' } | null>(null)
  const toggle = (id: string) => {
    const now = new Set(open)
    if (!now.delete(id)) now.add(id)
    setOpen(now)
    try { localStorage.setItem(OPEN, JSON.stringify([...now].filter((f) => all.has(f)))) } catch { /* shut again the next time */ }
  }
  // What is seen of it, one after the other: a folder's own under it, once it is open.
  const seen = useMemo(() => {
    const list: { b: Bookmark; deep: number }[] = []
    const add = (folder: string | null, deep: number) => { for (const b of all.get(folder) ?? []) { list.push({ b, deep }); if (isFolder(b) && open.has(b.id)) add(b.id, deep + 1) } }
    add(null, 0)
    return list
  }, [all, open])

  const over = (e: DragEvent, b: Bookmark) => {
    const what = lifted.current
    if (!what || what.id === b.id) return setDrop(null)
    e.preventDefault()
    e.stopPropagation()
    e.dataTransfer.dropEffect = 'move'
    const r = e.currentTarget.getBoundingClientRect(), y = (e.clientY - r.top) / (r.height || 1)
    const at = isFolder(b) && y > 0.25 && y < 0.75 ? 'into' : y < 0.5 ? 'before' : 'after'
    if (drop?.id !== b.id || drop.at !== at) setDrop({ id: b.id, at })
  }
  const put = (e: DragEvent, b: Bookmark) => {
    const what = lifted.current
    lifted.current = null
    setDrop(null)
    if (!what || !drop) return
    e.preventDefault()
    if (drop.at === 'into') return void move(what, { folder: b.id })
    const beside = all.get(b.folder) ?? [], next = drop.at === 'before' ? b : beside[beside.indexOf(b) + 1]
    if (next?.id !== what.id) void move(what, next ? { before: next.id } : { folder: b.folder ?? '' })
  }
  const save = () => { const a = document.createElement('a'); a.href = FILE; a.download = ''; a.click() }
  const own: MenuEntry[] = [
    { label: 'New folder…', lead: icon(FolderPlus), onSelect: menu.newFolder },
    { kind: 'sep' },
    { label: 'Bring in from another browser…', lead: icon(FileUp), onSelect: () => file.current?.click() },
    { label: 'Save them as a file', lead: icon(FileDown), disabled: !seen.length, onSelect: save },
  ]
  return (
    <>
      <Group label="Bookmarks" fold="browser.bookmarks" menu={own}>
        {!seen.length && <p className="br-places__none">The star beside an address keeps its page here. Another browser’s bookmarks come in from the file it exports.</p>}
        <Some of={seen}>
          {({ b, deep }) => (
            <div key={b.id} className="br-mark" style={{ '--_deep': deep } as React.CSSProperties} data-drop={drop?.id === b.id ? drop.at : undefined} draggable
              onDragStart={(e) => { e.stopPropagation(); lifted.current = b; e.dataTransfer.effectAllowed = 'copyMove'; e.dataTransfer.setData('text/plain', b.address ?? b.title); if (b.address) e.dataTransfer.setData('text/uri-list', b.address) }}
              onDragOver={(e) => over(e, b)} onDragLeave={() => setDrop((d) => (d?.id === b.id ? null : d))} onDrop={(e) => put(e, b)} onDragEnd={() => { lifted.current = null; setDrop(null) }}>
              {b.address === null
                ? <Row lead={icon(open.has(b.id) ? FolderOpen : Folder)} title={b.title} end={count(pagesIn(all, b.id).length)} opens={false} onSelect={() => toggle(b.id)} menu={menu.of(b)} />
                : <Row lead={<SiteIcon icon={b.icon} or={Star} />} title={named(b)} name={named(b)} onSelect={() => goes.open(b.address!, false)} onAuxClick={(e) => { if (e.button === 1) goes.open(b.address!, true) }} menu={menu.of(b)} />}
            </div>
          )}
        </Some>
      </Group>
      <input ref={file} type="file" hidden accept=".html,.htm,text/html" aria-label="A file of bookmarks" onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ''; if (f) void bringIn(f) }} />
      {menu.dialog}
    </>
  )
}

/** A bookmark's name and address; a folder's name; or a new folder. */
function Edit({ of, within, onClose }: { of: Bookmark | null; within: string | null; onClose: () => void }) {
  const page = of !== null && of.address !== null
  const [name, setName] = useState(of ? named(of) : '')
  const [address, setAddress] = useState(of?.address ?? '')
  const [why, setWhy] = useState<string | null>(null)
  const ready = Boolean(name.trim()) && (!page || Boolean(address.trim()))
  const keep = async () => {
    if (!ready) return
    try {
      if (of) await change(of, { title: name.trim(), ...(page && address.trim() !== of.address ? { address: address.trim() } : {}) })
      else { await addFolder(name.trim(), within); toast('The folder is there.') }
      onClose()
    } catch (e) { setWhy((e as Error).message) }
  }
  const title = page ? 'Change the bookmark' : of ? 'Rename the folder' : 'New folder'
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title} actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!ready} onClick={() => void keep()}>{of ? 'Keep' : 'Make it'}</Button></>}>
      <form className="br-edit" onSubmit={(e) => { e.preventDefault(); void keep() }}>
        <input className="d-input br-wide" autoFocus aria-label="Its name" placeholder="Name" value={name} onChange={(e) => setName(e.target.value)} onFocus={(e) => e.currentTarget.select()} />
        {page && <input className="d-input br-wide" aria-label="Its address" inputMode="url" spellCheck={false} value={address} onChange={(e) => setAddress(e.target.value)} />}
        {why && <p className="br-edit__why" role="alert">{why}</p>}
        <button type="submit" hidden />
      </form>
    </Dialog>
  )
}
