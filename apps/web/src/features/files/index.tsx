/* Files (DECISIONS I8, research note 46): a file manager over the places the person added, the vaults and each
   session's folder, and nothing else of the computer. Down the side the places; in the middle a folder, its path a
   row of places to go back to; a file opens beside it as Files opens any (`Viewer`). What is in a place is moved by
   dragging it: onto a folder, onto a part of the path, onto a place, into another Files window (out of Demido too),
   or into a session; Ctrl (or Alt) copies. Files dragged in from the computer are put where they are dropped. */
import { useEffect, useMemo, useRef, useState, type DragEvent, type ReactNode } from 'react'
import { useLocation, useNavigate } from 'react-router'
import { ArrowUp, BookOpen, ChevronRight, Copy, FilePlus, Folder, FolderInput, FolderPlus, Gift, HardDrive, Home, MessageSquare, MessagesSquare, Network, PenLine, RefreshCw, Upload, Wallpaper, X } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { useFilesFocus } from '@/data/artifacts'
import { CoreProblem } from '@/data/core'
import { isUnder, listFolder, newFile, useFolderTick, useFolderTicks, watchFolders, type FolderEntry, type Listing } from '@/data/session-files'
import { addPlace, DRAGGED, forgetPlace, importVault, keepInStep, moveTo, newFolder, newVault, readPlaces, renamePlace, stepNow, upload, usePlaces, watchPlaces, whereOf, type Dragged, type Place } from '@/data/places'
import { setSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { pictureFromPlace, readWallpapers, SETTING } from '@/data/wallpaper'
import { Button, ContextMenu, Dialog, Glyph, Icon, Signal, Tip, Toggle, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { AskBeside } from '@/features/sessions/ask-beside'
import { ArtifactList, ArtifactView, useArtifacts } from './artifact'
import { InStep } from './in-step'
import { DeletedFiles, ICON, NameIt, size, useEntryMenu, Viewer } from './folder'

type Open = { kind: 'file'; entry: FolderEntry } | { kind: 'artifact'; id: string; n?: number }
interface At { where: string; path: string; open: Open | null }

const LAST = 'demido.files.at'

/** How the window shows a file, by its name: for a file named in an address, before the core has listed it. */
function shownAsOf(name: string): FolderEntry['shown_as'] {
  const ext = name.slice(name.lastIndexOf('.') + 1).toLowerCase()
  if (ext === 'md' || ext === 'markdown') return 'markdown'
  if (ext === 'html' || ext === 'htm') return 'html'
  if (['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'avif'].includes(ext)) return 'image'
  if (ext === 'svg') return 'svg'
  if (ext === 'pdf') return 'pdf'
  if (['mp4', 'webm', 'mov', 'mkv', 'ogv'].includes(ext)) return 'video'
  if (['mp3', 'wav', 'm4a', 'ogg', 'flac'].includes(ext)) return 'audio'
  return 'text'
}
const parentOf = (path: string) => path.split('/').slice(0, -1).join('/')
const joined = (folder: string, name: string) => (folder ? `${folder}/${name}` : name)

/** What is dragged now, read from a drag: a file of a place, or files of the computer. */
function dragged(e: DragEvent): Dragged | 'files' | null {
  const types = [...e.dataTransfer.types]
  if (types.includes(DRAGGED)) {
    try { return JSON.parse(e.dataTransfer.getData(DRAGGED)) as Dragged } catch { return null }
  }
  return types.includes('Files') ? 'files' : null
}
const canTake = (e: DragEvent) => [...e.dataTransfer.types].some((t) => t === DRAGGED || t === 'Files')

/** Drops into a folder of a place: a file of a place moved (or, with Ctrl or Alt, copied) there, files of the
    computer put there. */
async function dropInto(e: DragEvent, where: string, folder: string, after: () => void) {
  e.preventDefault()
  const what = dragged(e)
  const copy = e.ctrlKey || e.altKey
  if (what === 'files') {
    const files = [...e.dataTransfer.files]
    let put = 0
    for (const f of files) {
      try {
        await upload(where, folder, f)
        put += 1
      } catch (err) {
        const there = (err as { status?: number }).status === 409
        toast(there ? `${f.name} is there already.` : `${f.name} was not put there. ${(err as Error).message}`, there ? { label: 'Replace it', run: () => void upload(where, folder, f, true).then(after) } : undefined, 'task-failed')
      }
    }
    if (put) toast(put === 1 ? `${files[0].name} put in ${folder || 'the place'}.` : `${put} files put in ${folder || 'the place'}.`, undefined, 'task-done')
    after()
    return
  }
  if (!what) return
  const to = joined(folder, what.name)
  if (what.where === where && (what.path === to || isUnder(folder, what.path))) return
  try {
    const moved = await moveTo(what, where, to, copy)
    const links = moved.links_updated ? ` ${moved.links_updated === 1 ? 'One link' : `${moved.links_updated} links`} to it ${moved.links_updated === 1 ? 'was' : 'were'} updated.` : ''
    toast(`${what.name} ${copy ? 'copied' : 'moved'} to ${folder || 'the top of the place'}.${links}`, undefined, 'task-done')
    if (moved.links_failed.length) toast(`The links in ${moved.links_failed.map((l) => `${l.path} (${l.why})`).join(', ')} still lead to its old place.`, undefined, 'task-failed')
  } catch (err) {
    toast(`${what.name} was not ${copy ? 'copied' : 'moved'}. ${(err as Error).message}`, undefined, 'task-failed')
  }
  after()
}

/** Where something can be dropped: marked while it is over it. */
function useDropMark() {
  const [over, setOver] = useState(false)
  return {
    over,
    props: (onDrop: (e: DragEvent) => void) => ({
      onDragOver: (e: DragEvent) => { if (canTake(e)) { e.preventDefault(); e.dataTransfer.dropEffect = e.ctrlKey || e.altKey || [...e.dataTransfer.types].includes('Files') ? 'copy' : 'move'; setOver(true) } },
      onDragLeave: () => setOver(false),
      onDrop: (e: DragEvent) => { setOver(false); onDrop(e) },
    }),
  }
}

/* ───────── the places ───────── */

const PLACE_ICON = { vault: BookOpen, folder: HardDrive, session: MessageSquare }

function PlaceRow({ place, current, onGo, onChanged }: { place: Place; current: boolean; onGo: () => void; onChanged: () => void }) {
  const drop = useDropMark()
  const navigate = useNavigate()
  const [asking, setAsking] = useState<'rename' | 'step' | 'forget' | null>(null)
  const where = whereOf(place)
  const menu: MenuEntry[] = [
    { label: 'Open', onSelect: onGo },
    ...(place.kind === 'vault' ? [{ label: 'Open in the Vault', lead: <Icon icon={Network} size="sm" />, onSelect: () => navigate(`/vault/${encodeURIComponent(place.id)}`) }] : []),
    { label: 'Copy its path', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(place.path) },
    ...(place.kind !== 'session' ? [{ label: 'Rename…', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => setAsking('rename') }] : []),
    ...(place.kind === 'vault' && place.own ? [{ label: place.keep_in_step ? 'Kept in step with…' : 'Keep in step with an Obsidian vault…', lead: <Icon icon={RefreshCw} size="sm" />, onSelect: () => setAsking('step') }] : []),
    ...(place.keep_in_step ? [{ label: 'Step now', onSelect: () => void stepNow(place.id).then((s) => toast(s.came.length + s.went.length + s.conflicts.length ? `${s.came.length} came, ${s.went.length} went${s.conflicts.length ? `, ${s.conflicts.length} kept as both` : ''}.` : 'They are in step.'), (e: Error) => toast(e.message, undefined, 'task-failed')).finally(() => void readPlaces()) }] : []),
    ...(place.kind !== 'session' && place.id !== 'vault' ? [{ kind: 'sep' as const }, { label: 'Forget it…', hint: 'touches nothing in it', danger: true, onSelect: () => setAsking('forget') }] : []),
  ]
  const Ic = PLACE_ICON[place.kind]
  return (
    <li>
      <ContextMenu items={menu}>
        <button type="button" className="d-row d-row--compact files__place" aria-current={current ? 'true' : undefined} data-over={drop.over ? '' : undefined} data-missing={place.missing ? '' : undefined} onClick={onGo} {...drop.props((e) => void dropInto(e, where, '', onChanged))}>
          <span className="d-row__lead"><Icon icon={Ic} size="sm" /></span>
          <span className="d-row__text">
            <span className="d-row__title">{place.name}</span>
            {place.missing && <span className="d-row__sub">Not there now</span>}
          </span>
          {place.keep_in_step && (place.in_step?.held
            ? <Tip label={`Not kept in step now. ${place.in_step.held.message}`}><span className="d-row__meta"><Glyph name="task-needs-input" label="Not kept in step now" /></span></Tip>
            : <Tip label={`Kept in step with ${place.keep_in_step}`}><span className="d-row__meta"><Icon icon={RefreshCw} size="sm" /></span></Tip>)}
          {place.obsidian && !place.keep_in_step && <span className="d-row__meta">Obsidian</span>}
        </button>
      </ContextMenu>
      {asking === 'rename' && <NameIt title={`Rename ${place.name}`} text="What Files calls it. The folder keeps its own name." initial={place.name} action="Rename" onClose={() => setAsking(null)}
        done={async (name) => { try { await renamePlace(place.id, name); onChanged(); return null } catch (e) { return (e as Error).message } }} />}
      {asking === 'step' && <KeepInStep place={place} onClose={() => setAsking(null)} onDone={onChanged} />}
      {asking === 'forget' && (
        <Dialog open onOpenChange={(o) => !o && setAsking(null)} title={`Forget ${place.name}?`} text={`Files no longer shows it. Nothing in ${place.path} is touched: add it again whenever you like.`}
          actions={<><Button onClick={() => setAsking(null)}>Cancel</Button><Button variant="danger" onClick={() => void forgetPlace(place.id).then(() => { setAsking(null); onChanged() }, (e: Error) => toast(e.message, undefined, 'task-failed'))}>Forget it</Button></>} />
      )}
    </li>
  )
}

/** Keeps a vault of Demido's in step with an Obsidian vault elsewhere, both ways, or stops. */
function KeepInStep({ place, onClose, onDone }: { place: Place; onClose: () => void; onDone: () => void }) {
  const [path, setPath] = useState(place.keep_in_step ?? '')
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const go = async (stop: boolean) => {
    setBusy(true)
    try { await keepInStep(place.id, stop ? '' : path.trim()); onDone(); onClose() } catch (e) { setProblem((e as Error).message) } finally { setBusy(false) }
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`Keep ${place.name} in step`}
      text="With an Obsidian vault on this computer, both ways: what changes on one side is copied to the other as it happens. A note changed on both sides is kept as both; one deleted on one side goes to the other's trash, never for good. Obsidian's own settings stay where they are."
      actions={<>
        {place.keep_in_step && <Button variant="ghost" disabled={busy} onClick={() => void go(true)}>Stop</Button>}
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="primary" disabled={busy || !path.trim()} onClick={() => void go(false)}>{busy ? 'Stepping…' : 'Keep in step'}</Button>
      </>}>
      <label className="d-field" style={{ marginBlockStart: 'var(--d-space-16)' }}><span className="d-field__label">The Obsidian vault's folder</span><input className="d-input d-input--mono" autoFocus value={path} placeholder="/home/you/Documents/My vault" onChange={(e) => { setPath(e.target.value); setProblem(null) }} /></label>
      {problem && <Signal level="caution">{problem}</Signal>}
    </Dialog>
  )
}

/** Adds a place, makes a vault, or imports an Obsidian vault. */
function AddPlace({ how, home, onClose, onAdded }: { how: 'place' | 'vault' | 'import'; home: string | null; onClose: () => void; onAdded: (p: Place) => void }) {
  const [path, setPath] = useState(how === 'place' ? (home ?? '') : '')
  const [name, setName] = useState('')
  const [obsidian, setObsidian] = useState(false)
  const [step, setStep] = useState(true)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const go = async () => {
    setBusy(true)
    setProblem(null)
    try {
      if (how === 'vault') onAdded(await newVault(name.trim()))
      else if (how === 'import') {
        const got = await importVault(path.trim(), name.trim(), step)
        toast(`${got.files.toLocaleString()} files imported into ${got.place.name}${step ? ', kept in step with the Obsidian vault from now on' : ''}.`, undefined, 'task-done')
        if (got.left.length) toast(`${got.left.length === 1 ? '1 file was' : `${got.left.length.toLocaleString()} files were`} not imported: ${got.left.slice(0, 3).map((l) => `${l.path} (${l.why})`).join(', ')}${got.left.length > 3 ? ' and others' : ''}.`, undefined, 'task-failed')
        onAdded(got.place)
      } else onAdded(await addPlace(path.trim(), obsidian ? 'vault' : 'folder', name.trim()))
      onClose()
    } catch (e) {
      setProblem((e as Error).message)
    } finally {
      setBusy(false)
    }
  }
  const title = how === 'vault' ? 'A new vault' : how === 'import' ? 'Import an Obsidian vault' : 'Add a place'
  const text = how === 'vault' ? "A vault of notes in Demido's folder: Markdown read as Obsidian reads it, with links, tags and a graph."
    : how === 'import' ? "Its notes and attachments are copied into a new vault in Demido's folder; Obsidian's own settings and trash stay behind. Kept in step, what changes in either is copied to the other from then on."
    : 'A folder on the computer Demido runs on, to see and move its files here. Only the places you add are reached, and Demido\'s own folder never is.'
  const ready = how === 'vault' ? Boolean(name.trim()) : Boolean(path.trim())
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title} text={text}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !ready} onClick={() => void go()}>{busy ? (how === 'import' ? 'Copying…' : 'Adding…') : how === 'vault' ? 'Make it' : how === 'import' ? 'Import it' : 'Add it'}</Button></>}>
      <form className="app-stack" style={{ marginBlockStart: 'var(--d-space-16)' }} onSubmit={(e) => { e.preventDefault(); if (ready) void go() }}>
        {how !== 'vault' && <label className="d-field"><span className="d-field__label">{how === 'import' ? "The Obsidian vault's folder" : "The folder's whole path"}</span><input className="d-input d-input--mono" autoFocus value={path} placeholder={home ?? '/home/you'} onChange={(e) => { setPath(e.target.value); setProblem(null) }} /></label>}
        <label className="d-field"><span className="d-field__label">{how === 'vault' ? "The vault's name" : 'What Files calls it (optional)'}</span><input className="d-input" autoFocus={how === 'vault'} value={name} onChange={(e) => setName(e.target.value)} /></label>
        {how === 'place' && <Toggle label="An Obsidian vault: read its notes, links and tags" checked={obsidian} onChange={setObsidian} />}
        {how === 'import' && <Toggle label="Keep it in step with the Obsidian vault, both ways" checked={step} onChange={setStep} />}
        {problem && <Signal level="caution">{problem}</Signal>}
      </form>
    </Dialog>
  )
}

/* ───────── a folder ───────── */

function Crumbs({ place, where, path, onGo, onChanged }: { place: Place; where: string; path: string; onGo: (p: string) => void; onChanged: () => void }) {
  const parts = path ? path.split('/') : []
  return (
    <nav className="files__crumbs" aria-label="Where in the place">
      <Crumb label={place.name} where={where} path="" current={!parts.length} onGo={onGo} onChanged={onChanged} />
      {parts.map((p, i) => {
        const at = parts.slice(0, i + 1).join('/')
        return <span key={at} className="files__crumb-sep"><Icon icon={ChevronRight} size="sm" /><Crumb label={p} where={where} path={at} current={i === parts.length - 1} onGo={onGo} onChanged={onChanged} /></span>
      })}
    </nav>
  )
}
function Crumb({ label, where, path, current, onGo, onChanged }: { label: string; where: string; path: string; current: boolean; onGo: (p: string) => void; onChanged: () => void }) {
  const drop = useDropMark()
  return <button type="button" className="files__crumb" aria-current={current ? 'location' : undefined} data-over={drop.over ? '' : undefined} onClick={() => onGo(path)} {...drop.props((e) => void dropInto(e, where, path, onChanged))}>{label}</button>
}

function when(ms: number | null): string {
  if (!ms) return ''
  const d = new Date(ms)
  const today = new Date()
  return d.toDateString() === today.toDateString() ? d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }) : d.toLocaleDateString([], { day: 'numeric', month: 'short', year: d.getFullYear() === today.getFullYear() ? undefined : 'numeric' })
}

function EntryRow({ entry, where, selected, onSelect, onOpen, menu, onChanged }: { entry: FolderEntry; where: string; selected: boolean; onSelect: () => void; onOpen: () => void; menu: MenuEntry[]; onChanged: () => void }) {
  const drop = useDropMark()
  const folder = entry.kind === 'folder'
  const Ic = folder ? Folder : ICON[entry.shown_as ?? 'other']
  const start = (e: DragEvent) => {
    const what: Dragged = { where, path: entry.path, name: entry.name, kind: entry.kind, shown_as: entry.shown_as }
    e.dataTransfer.setData(DRAGGED, JSON.stringify(what))
    e.dataTransfer.setData('text/plain', entry.path)
    e.dataTransfer.effectAllowed = 'copyMove'
  }
  return (
    <ContextMenu items={menu}>
      <button type="button" role="row" className="files__entry" aria-selected={selected} data-over={drop.over ? '' : undefined} draggable onDragStart={start}
        onClick={onSelect} onDoubleClick={onOpen} onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); onOpen() } }}
        {...(folder ? drop.props((e) => void dropInto(e, where, entry.path, onChanged)) : {})}>
        <span className="files__entry-name" role="gridcell"><Icon icon={Ic} size="sm" />{entry.name}</span>
        <span className="files__entry-size" role="gridcell">{folder ? '' : size(entry.size)}</span>
        <span className="files__entry-when" role="gridcell">{when(entry.modified)}</span>
      </button>
    </ContextMenu>
  )
}

function FolderView({ place, where, path, hidden, onGo, onOpen }: { place: Place; where: string; path: string; hidden: boolean; onGo: (p: string) => void; onOpen: (e: FolderEntry) => void }) {
  const tick = useFolderTick(where)
  const bump = useFolderTicks((s) => s.bump)
  const [listing, setListing] = useState<Listing | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [selected, setSelected] = useState<string | null>(null)
  const [making, setMaking] = useState<'file' | 'folder' | null>(null)
  const navigate = useNavigate()
  const pick = useRef<HTMLInputElement>(null)
  const drop = useDropMark()
  const again = () => bump(where)
  useEffect(() => {
    let alive = true
    listFolder(where, path, hidden).then((l) => { if (alive) { setListing(l); setProblem(null) } }, (e: Error) => { if (alive) setProblem(e.message) })
    // The core watches a folder for a minute after it is listed: listed again before that ends, so it stays watched.
    const keep = window.setInterval(() => { listFolder(where, path, hidden).then((l) => { if (alive) setListing(l) }, () => {}) }, 45_000)
    return () => { alive = false; window.clearInterval(keep) }
  }, [where, path, hidden, tick])
  const menu = useEntryMenu(where, onOpen, () => again(), () => again())
  const itemsOf = (e: FolderEntry): MenuEntry[] => {
    const base = menu.items(e, () => onGo(e.path), false).map((m, i) => (i === 0 && e.kind === 'folder' && m.kind !== 'sep' && m.kind !== 'label' ? { ...m, label: 'Open' } : m))
    const note = place.kind === 'vault' && e.kind === 'file' && e.name.toLowerCase().endsWith('.md')
    // A picture can be the wallpaper (DECISIONS I12): copied, so that it stays when the file moves.
    if (e.kind === 'file' && /\.(jpe?g|png|webp|avif|gif|bmp)$/i.test(e.name)) {
      base.splice(1, 0, { label: 'Use as the wallpaper', lead: <Icon icon={Wallpaper} size="sm" />, onSelect: () => void pictureFromPlace(place.id, e.path).then((p) => { setSetting(SETTING, `picture:${p.id}`); void readWallpapers(); toast(`${e.name} is the wallpaper now.`, undefined, 'task-done') }, (err: Error) => toast(`Not the wallpaper. ${err.message}`, undefined, 'task-failed')) })
    }
    return note ? [{ label: 'Open in the Vault', lead: <Icon icon={Network} size="sm" />, onSelect: () => navigate(`/vault/${encodeURIComponent(place.id)}/${e.path.split('/').map(encodeURIComponent).join('/')}`) }, ...base] : base
  }
  const entries = listing?.entries ?? []
  const keys = (e: React.KeyboardEvent) => {
    if (!entries.length || (e.target as HTMLElement).closest('input')) return
    const at = entries.findIndex((x) => x.path === selected)
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      const next = entries[Math.max(0, Math.min(entries.length - 1, at + (e.key === 'ArrowDown' ? 1 : -1)))]
      setSelected(next.path)
      ;(e.currentTarget.querySelector(`[data-path="${CSS.escape(next.path)}"] button`) as HTMLElement | null)?.focus()
    } else if (e.key === 'Backspace' && path) {
      e.preventDefault()
      onGo(parentOf(path))
    }
  }
  return (
    <section className="files__folder" aria-label={path || place.name}>
      <header className="files__bar">
        <Tip label="Up a folder"><Button size="sm" variant="ghost" iconOnly aria-label="Up a folder" disabled={!path} onClick={() => onGo(parentOf(path))}><Icon icon={ArrowUp} size="sm" /></Button></Tip>
        <Crumbs place={place} where={where} path={path} onGo={onGo} onChanged={again} />
        <span className="app-spacer" />
        <Tip label="A new folder here"><Button size="sm" variant="ghost" iconOnly aria-label="New folder" onClick={() => setMaking('folder')}><Icon icon={FolderPlus} size="sm" /></Button></Tip>
        <Tip label="A new file here"><Button size="sm" variant="ghost" iconOnly aria-label="New file" onClick={() => setMaking('file')}><Icon icon={FilePlus} size="sm" /></Button></Tip>
        <Tip label="Put files from this computer here (or drop them in)"><Button size="sm" variant="ghost" iconOnly aria-label="Put files here" onClick={() => pick.current?.click()}><Icon icon={Upload} size="sm" /></Button></Tip>
        <input ref={pick} type="file" multiple hidden onChange={(e) => {
          const files = [...(e.target.files ?? [])]
          e.target.value = ''
          void Promise.all(files.map((f) => upload(where, path, f).catch((err: Error) => toast(`${f.name}: ${err.message}`, undefined, 'task-failed')))).then(() => again())
        }} />
      </header>
      {!path && <InStep place={place} />}
      <div className="files__list" role="grid" aria-label="What is in the folder" data-over={drop.over ? '' : undefined} onKeyDown={keys}
        {...drop.props((e) => { if (!(e.target as HTMLElement).closest('.files__entry[data-over]')) void dropInto(e, where, path, again) })}>
        <div className="files__entry files__entry--head" role="row"><span role="columnheader">Name</span><span role="columnheader">Size</span><span role="columnheader">Changed</span></div>
        {problem ? <p className="app-empty">{problem}</p>
          : !listing ? <p className="app-empty"><Glyph name="task-running" busy /> Reading…</p>
          : !entries.length ? <p className="app-empty">Nothing here yet. Drop files in, or make one.</p>
          : entries.map((e) => (
            <div key={e.path} data-path={e.path} role="presentation">
              <EntryRow entry={e} where={where} selected={selected === e.path} menu={itemsOf(e)} onChanged={again}
                onSelect={() => setSelected(e.path)} onOpen={() => (e.kind === 'folder' ? onGo(e.path) : onOpen(e))} />
            </div>
          ))}
        {listing && listing.more > 0 && <p className="app-empty">{listing.more.toLocaleString()} more not listed.</p>}
      </div>
      <div className="files__deleted-list"><DeletedFiles session={where} onBack={(e) => { again(); if (e.kind === 'file') onOpen(e) }} /></div>
      {menu.dialog}
      {making && <NameIt title={making === 'folder' ? 'A new folder' : 'A new file'} text={`In ${path || place.name}.`} initial={joined(path, making === 'folder' ? 'New folder' : place.kind === 'vault' ? 'Untitled.md' : 'notes.md')} action="Make it" onClose={() => setMaking(null)}
        done={async (p) => {
          try {
            if (making === 'folder') { await newFolder(where, p); again(); onGo(p) } else { const made = await newFile(where, p); again(); onOpen(made) }
            return null
          } catch (e) {
            return e instanceof CoreProblem && e.status === 409 ? `${p} is there already.` : (e as Error).message
          }
        }} />}
    </section>
  )
}

/* ───────── Files ───────── */

function Group({ title, children, action }: { title: string; children: ReactNode; action?: ReactNode }) {
  return (
    <>
      <p className="d-list__label files__group">{title}{action}</p>
      <ul className="d-list">{children}</ul>
    </>
  )
}

export function Files() {
  const places = usePlaces((s) => s.places)
  const home = usePlaces((s) => s.home)
  const problem = usePlaces((s) => s.problem)
  const focus = useFilesFocus((s) => s.focus)
  const clearFocus = useFilesFocus((s) => s.clear)
  const [at, setAt] = useState<At | null>(() => { try { return JSON.parse(localStorage.getItem(LAST) ?? 'null') as At | null } catch { return null } })
  const [hidden, setHidden] = useState(false)
  // The one ask panel (I26), beside an open file of text or a PDF.
  const [askOpen, setAskOpen] = useState(false)
  const [adding, setAdding] = useState<'place' | 'vault' | 'import' | null>(null)
  const [homeDismissed, setHomeDismissed] = useState(() => localStorage.getItem('demido.files.home') === 'no')
  useEffect(() => { watchFolders(); watchPlaces(); void readPlaces() }, [])
  // A file named in the address (`?place=…&open=…`, from the Vault): its folder, and it, open.
  const location = useLocation()
  useEffect(() => {
    const q = new URLSearchParams(location.search)
    const id = q.get('place'), file = q.get('open')
    if (!id || !file) return
    const name = file.slice(file.lastIndexOf('/') + 1)
    const w = id.startsWith('session:') ? id.slice('session:'.length) : `place:${id}`
    setAt({ where: w, path: parentOf(file), open: { kind: 'file', entry: { name, path: file, kind: 'file', shown_as: shownAsOf(name), size: 0, modified: null } } })
  }, [location.search])
  useEffect(() => { if (at) localStorage.setItem(LAST, JSON.stringify({ ...at, open: at.open?.kind === 'file' ? at.open : null })) }, [at])
  // An artifact opened from a conversation: its session's folder, and the artifact.
  useEffect(() => {
    if (!focus) return
    setAt({ where: focus.session, path: '', open: { kind: 'artifact', id: focus.artifact, n: focus.n } })
    clearFocus()
  }, [focus, clearFocus])
  const all = places ?? []
  const place = all.find((p) => whereOf(p) === at?.where) ?? all[0]
  const where = place ? whereOf(place) : ''
  const path = place && at?.where === where ? at.path : ''
  const open = place && at?.where === where ? at.open : null
  const artifacts = useArtifacts(place?.kind === 'session' ? where : undefined)
  const groups = useMemo(() => ({
    vaults: all.filter((p) => p.kind === 'vault'),
    folders: all.filter((p) => p.kind === 'folder'),
    sessions: all.filter((p) => p.kind === 'session'),
  }), [all])
  const go = (p: Place, to = '') => setAt({ where: whereOf(p), path: to, open: null })
  const refresh = () => void readPlaces()
  const askable = open?.kind === 'file' && ['markdown', 'html', 'text', 'svg', 'pdf'].includes(open.entry.shown_as ?? '')
  return (
    <div className="app-split" data-ask={askOpen && askable ? '' : undefined}>
      <aside className="app-side files__side" aria-label="Places">
        <div className="app-side__head"><span className="d-type-headline">Files</span></div>
        <div className="app-side__scroll">
          {problem && !places && <Signal level="caution">{problem}</Signal>}
          {!places && !problem && <p className="app-empty"><Glyph name="task-running" busy /> Reading the places…</p>}
          {home && !homeDismissed && (
            <div className="files__offer">
              <span><Icon icon={Home} size="sm" /> Your home folder</span>
              <span className="d-mono d-text-tertiary">{home}</span>
              <span className="files__offer-acts">
                <Button size="sm" onClick={() => void addPlace(home, 'folder').then((p) => { refresh(); go(p) }, (e: Error) => toast(e.message, undefined, 'task-failed'))}>Add it</Button>
                <Button size="sm" variant="ghost" onClick={() => { localStorage.setItem('demido.files.home', 'no'); setHomeDismissed(true) }}>Not now</Button>
              </span>
            </div>
          )}
          {groups.vaults.length > 0 && <Group title="Vaults" action={<Tip label="A new vault"><Button size="sm" variant="ghost" iconOnly aria-label="New vault" onClick={() => setAdding('vault')}><Icon icon={FilePlus} size="sm" /></Button></Tip>}>
            {groups.vaults.map((p) => <PlaceRow key={p.id} place={p} current={p.id === place?.id} onGo={() => go(p)} onChanged={refresh} />)}
          </Group>}
          <Group title="Places" action={<Tip label="Add a place"><Button size="sm" variant="ghost" iconOnly aria-label="Add a place" onClick={() => setAdding('place')}><Icon icon={FolderPlus} size="sm" /></Button></Tip>}>
            {groups.folders.map((p) => <PlaceRow key={p.id} place={p} current={p.id === place?.id} onGo={() => go(p)} onChanged={refresh} />)}
            {!groups.folders.length && places && <li className="app-empty">Add a folder of this computer to see its files here.</li>}
          </Group>
          {groups.sessions.length > 0 && <Group title="Sessions' folders">
            {groups.sessions.map((p) => <PlaceRow key={p.id} place={p} current={p.id === place?.id} onGo={() => go(p)} onChanged={refresh} />)}
          </Group>}
        </div>
        <div className="app-side__foot files__side-foot">
          <Button size="sm" variant="ghost" onClick={() => setAdding('import')}><Icon icon={FolderInput} size="sm" />Import an Obsidian vault</Button>
          <Toggle label="Hidden files" checked={hidden} onChange={setHidden} />
        </div>
      </aside>
      {adding && <AddPlace how={adding} home={home} onClose={() => setAdding(null)} onAdded={(p) => { refresh(); go(p) }} />}
      {!place ? (
        <section className="chat" aria-label="Files"><div className="files__preview app-stack"><p className="app-empty">Add a place to see its files.</p></div></section>
      ) : open?.kind === 'file' ? (
        <section className="files__opened" aria-label={open.entry.name}>
          <header className="files__bar">
            <Tip label={`Back to ${parentOf(open.entry.path) || place.name}`}><Button size="sm" variant="ghost" iconOnly aria-label="Back to the folder" onClick={() => setAt({ where, path: parentOf(open.entry.path), open: null })}><Icon icon={X} size="sm" /></Button></Tip>
            <Crumbs place={place} where={where} path={parentOf(open.entry.path)} onGo={(p) => setAt({ where, path: p, open: null })} onChanged={() => {}} />
            <span className="files__crumb-sep"><Icon icon={ChevronRight} size="sm" /><span className="files__crumb" aria-current="page">{open.entry.name}</span></span>
            {askable && <><span className="app-spacer" /><Tip label="Ask about this file, beside it"><Button size="sm" variant="ghost" pressed={askOpen} onClick={() => setAskOpen(!askOpen)}><Icon icon={MessagesSquare} size="sm" />Ask Demido</Button></Tip></>}
          </header>
          <Viewer key={`${where}\u0000${open.entry.path}`} session={where} entry={open.entry} folder={place.path} bare
            onRenamed={(e) => setAt({ where, path: parentOf(e.path), open: { kind: 'file', entry: e } })} onDeleted={() => setAt({ where, path: parentOf(open.entry.path), open: null })} />
        </section>
      ) : open?.kind === 'artifact' ? (
        <ArtifactView key={`${open.id}:${open.n ?? 'last'}`} session={where} id={open.id} n={open.n} folder={place.path} onPut={(e) => setAt({ where, path: parentOf(e.path), open: { kind: 'file', entry: e } })} />
      ) : (
        <div className="files__main">
          {place.kind === 'session' && artifacts && artifacts.length > 0 && (
            <div className="files__given">
              <p className="d-list__label"><Icon icon={Gift} size="sm" /> Given to you in {place.name}</p>
              <ArtifactList artifacts={artifacts} open={null} onOpen={(x) => setAt({ where, path, open: { kind: 'artifact', id: x.id } })} />
            </div>
          )}
          {place.missing ? <section className="chat"><div className="files__preview app-stack"><Signal level="caution">{place.name} is not there now ({place.path}): a disk not attached, or the folder moved. Files shows it again when it is back.</Signal></div></section>
            : <FolderView place={place} where={where} path={path} hidden={hidden} onGo={(p) => setAt({ where, path: p, open: null })} onOpen={(e) => setAt({ where, path, open: { kind: 'file', entry: e } })} />}
        </div>
      )}
      {askOpen && askable && place && open?.kind === 'file' && <AskBeside about={{ kind: 'file', place: place.id, path: open.entry.path }} title={`About ${open.entry.name}`} onClose={() => setAskOpen(false)}
        suggestions={['What is this, in two lines?', 'What does it say about the dates and the people in it?', 'What should I do about it?']} />}
    </div>
  )
}

export const feature: Feature = { id: 'files', title: 'Files', icon: Folder, group: 'work', order: 2, path: 'files', Page: Files }
