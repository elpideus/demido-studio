/* Files (DECISIONS I8, research note 46): a file manager over the places the person added, the vaults and each session's
   folder, and nothing else of the computer. At the left the places, with what was opened lately, what models made and what was
   deleted; then a folder, as a list whose folders open where they stand, or as pictures. A file opens beside its folder, which
   grows narrow and stays; what is to be known of it is at the right.

   What is in a place is moved by dragging it: onto a folder, a part of the path, a place, into another Files window (out of
   Demido too), or into a session; Ctrl (or Alt) copies. Files dragged in from the computer are put where they are dropped. */
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { useLocation, useNavigate } from 'react-router'
import { ArrowUp, ArrowUpDown, ChevronLeft, ChevronRight, ClipboardPaste, Clock, Eye, FilePlus, Folder, FolderInput, FolderOpen, FolderPlus, Gift, HardDrive, LayoutGrid, List as ListSign, MessageSquareText, MessagesSquare, Plus, SearchX, Trash2, Undo2, Unplug, Upload, X } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { useFilesFocus, type Artifact } from '@/data/artifacts'
import { CoreProblem } from '@/data/core'
import { addPlace, newFolder, placeIdOf, readPlaces, usePlaces, watchPlaces, whereOf, type Place } from '@/data/places'
import type { CoreSession } from '@/data/real-sessions'
import { isUnder, listDeleted, newFile, useDrafts, useFolderTicks, watchFolders, type Deleted, type FolderEntry } from '@/data/session-files'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { Button, Empty, Icon, Menu, Segmented, Signal, Skeleton, Tip, type MenuEntry } from '@/ui'
import { count, longTime, plural, shortSize, shortTime } from '@/ui/format'
import { inField, useKeysHere } from '@/ui/keys'
import { Fact, FactList, Find, Fold, Group, List, Place as PlaceLine, Row, Some } from '@/ui/list'
import { Main, Mid, Screen, Side, useScreen } from '@/ui/screen'
import { useInFront } from '@/data/about'
import { AskBeside } from '@/features/sessions/ask-beside'
import { AboutEntry, AboutFolder, AboutMany, When } from './about'
import { Naming, useActs } from './acts'
import { ARTIFACT_SIGN, ArtifactView, take, useArtifacts } from './artifact'
import { NameIt } from './ask'
import { giveBack } from './folder'
import { InStep } from './in-step'
import { entryAt, joined, kindOf, nameOf, parentOf, signOf } from './kinds'
import { Columns, FileList } from './list'
import { useFolder, useSearch, type By, type Order } from './listing'
import { useMade, useMakers } from './made'
import { letGoIn, paste, putFiles, useDropMark, useHeld, useMoved } from './ops'
import { AddPlace, HomeOffer, PlaceItem, usePlaceActs } from './places'
import { emptyRecent, takeOff, useRecent, wasOpened } from './recent'
import { useChosen } from './rows'
import { DetailsSlot, InDetails } from './slot'
import { Viewer, type Parts } from './viewer'
import './files.css'

type Page = 'place' | 'recent' | 'made' | 'gone'
type Open = { kind: 'file'; entry: FolderEntry } | { kind: 'artifact'; session: string; id: string; n?: number } | null
/** Where the person is: a page of Files, the folder of a place it shows, and what is open. Kept, so that Files opens where it
    was left. */
interface At { page: Page; where: string; path: string; open: Open }
const LAST = 'demido.files.at'
const NOWHERE: At = { page: 'place', where: '', path: '', open: null }
function lastAt(): At {
  try {
    const got = JSON.parse(localStorage.getItem(LAST) ?? 'null') as Partial<At> | null
    return got?.where !== undefined ? { page: got.page ?? 'place', where: got.where, path: got.path ?? '', open: got.open?.kind === 'file' ? got.open : null } : NOWHERE
  } catch { return NOWHERE }
}

const BY: [By, string][] = [['name', 'Name'], ['changed', 'When it changed'], ['size', 'Size'], ['kind', 'Kind']]
const ASKABLE = new Set(['markdown', 'html', 'text', 'svg', 'pdf'])
const FIRST_ORDER: Order = { by: 'name', down: false }

/** A file just made is there to be written in: the keyboard goes into it as soon as its editor is up. */
function writeSoon(root: React.RefObject<HTMLElement | null>, tries = 30) {
  const at = root.current?.querySelector<HTMLElement>('.files__open .cm-content')
  if (at) at.focus()
  else if (tries) window.setTimeout(() => writeSoon(root, tries - 1), 60)
}

/* ───────── the way to a folder ───────── */

function Crumb({ label, where, path, onGo }: { label: string; where: string; path: string; onGo: (p: string) => void }) {
  const drop = useDropMark((e) => void letGoIn(e, where, path, label))
  return <><button type="button" className="files__crumb" onClick={() => onGo(path)} {...drop}>{label}</button><Icon icon={ChevronRight} size="sm" /></>
}
/** The folders above what the head names. With many, the middle ones are behind "…". */
function Way({ place, where, path, onGo }: { place: Place; where: string; path: string; onGo: (p: string) => void }) {
  const parts = path ? path.split('/') : [], all = parts.map((name, i) => ({ name, path: parts.slice(0, i + 1).join('/') }))
  const hidden = all.length > 2 ? all.slice(0, -1) : [], shown = all.length > 2 ? all.slice(-1) : all
  return (
    <nav className="files__way" aria-label="The folders above">
      <Crumb label={place.name} where={where} path="" onGo={onGo} />
      {hidden.length > 0 && <><Menu trigger={<button type="button" className="files__crumb" aria-label={`${plural(hidden.length, 'folder')} between`}>…</button>} items={hidden.map((h) => ({ label: h.name, lead: <Icon icon={Folder} size="sm" />, onSelect: () => onGo(h.path) }))} /><Icon icon={ChevronRight} size="sm" /></>}
      {shown.map((p) => <Crumb key={p.path} label={p.name} where={where} path={p.path} onGo={onGo} />)}
    </nav>
  )
}

/** The folder a narrow list shows: a press goes to the one above it, or at the top gives the folder the whole page again. */
function UpRow({ into, where, path, over, onUp }: { into: string; where: string; path: string; over: string | null; onUp: () => void }) {
  const drop = useDropMark((e) => void letGoIn(e, where, parentOf(path), over ?? into))
  return <Tip label={over ? `Up to ${over}` : 'The whole folder'}><button type="button" className="files__up" onClick={onUp} {...(over ? drop : {})}><Icon icon={over ? ArrowUp : FolderOpen} size="sm" /><span className="files__name" dir="auto">{into}</span></button></Tip>
}

/** Back, forward, and up where the way is not shown. */
function Steps({ back, on, up, children }: { back: (() => void) | null; on: (() => void) | null; up: (() => void) | null; children?: ReactNode }) {
  const { size } = useScreen()
  return (
    <span className="files__steps">
      {size !== 'narrow' && <>
        <Tip label="Back" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="Back" disabled={!back} onClick={() => back?.()}><Icon icon={ChevronLeft} /></Button></Tip>
        <Tip label="Forward" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="Forward" disabled={!on} onClick={() => on?.()}><Icon icon={ChevronRight} /></Button></Tip>
      </>}
      {size === 'narrow' && up && <Tip label="Up a folder" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="Up a folder" onClick={up}><Icon icon={ArrowUp} /></Button></Tip>}
      {children}
    </span>
  )
}

/** The places. As signs only where a list stands beside them; a window that shows one column at a time gives them all of it
    when there is no list. */
function Places({ beside, actions, children }: { beside: boolean; actions: ReactNode; children: ReactNode }) {
  const { size } = useScreen()
  return <Side rail={size !== 'narrow' || beside} icon={Folder} title="Files" actions={actions}>{children}</Side>
}

/* ───────── a file, open ───────── */

function OpenFile({ place, where, entry, now, lead, onOpen, onGo, onClose, onRenamed, onStep, asking, onAsk }: {
  place: Place; where: string; entry: FolderEntry; /** The same file as its folder lists it now. */ now: FolderEntry; lead: ReactNode
  onOpen: (e: FolderEntry) => void; onGo: (p: string) => void; onClose: () => void; onRenamed: (from: string, to: FolderEntry) => void; onStep: (way: 1 | -1) => void; asking: boolean; onAsk: () => void
}) {
  const acts = useActs({ where, place, onOpen, onGo, onRenamed, onDeleted: onClose })
  const askable = ASKABLE.has(entry.shown_as ?? '')
  const written = entry.shown_as === 'markdown' || entry.shown_as === 'html' || entry.shown_as === 'text'
  return (
    <>
      <Viewer session={where} entry={written ? entry : now} folder={place.path} onOpen={onOpen} onStep={onStep} onRenamed={(e) => onRenamed(entry.path, e)} onDeleted={onClose} frame={(p: Parts) => (
        <>
          <Main flush lead={lead} sub={p.state || undefined} title={acts.naming ? <Naming where={where} entry={entry} onDone={(to) => acts.renamed(entry.path, to)} /> : entry.name}
            menu={[...p.menu, ...(p.menu.length ? [{ kind: 'sep' as const }] : []), ...acts.menu([entry]).slice(1), { kind: 'sep' }, { label: 'Close it', hint: 'Esc', lead: <Icon icon={X} size="sm" />, onSelect: onClose }]}
            actions={<>
              {p.views && <Segmented small label="View" {...p.views} />}
              {askable && <Tip label="Ask Demido about this file" side="bottom"><Button size="sm" variant="ghost" iconOnly pressed={asking} aria-label="Ask Demido about this file" onClick={onAsk}><Icon icon={MessagesSquare} /></Button></Tip>}
              {p.editable && (p.save || p.saving) && <Button size="sm" variant="primary" disabled={!p.save} onClick={() => p.save?.()} title="Save (Ctrl+S, or ⌘S on a Mac)">Save</Button>}
            </>}>
            <div className="files__open" data-notice={p.notice ? '' : undefined}>{p.notice}{p.body}</div>
          </Main>
          <InDetails><AboutEntry where={where} place={place} entry={{ ...now, size: p.size || now.size, modified: p.modified ?? now.modified }} facts={p.facts} /></InDetails>
        </>
      )} />
      {acts.dialogs}
    </>
  )
}

/* ───────── what models made ───────── */

function OpenArtifact({ session, id, n, place, title, lead, onPut }: { session: string; id: string; n?: number; place: Place | null; title: string; lead: ReactNode; onPut: (e: FolderEntry) => void }) {
  const navigate = useNavigate()
  const toSession = () => navigate(`/sessions/${encodeURIComponent(session)}`)
  return (
    <ArtifactView session={session} id={id} n={n} folder={place?.path ?? null} onPut={onPut} frame={(p) => {
      const made = p.versions.find((v) => v.n === p.n), last = p.versions.at(-1)?.n
      return (
        <>
          <Main flush lead={lead} title={p.artifact?.name ?? 'A file a model made'} sub={p.state || (p.artifact && p.n !== last ? `Version ${p.n}, not the latest` : undefined)}
            menu={[{ label: 'Open its session', lead: <Icon icon={MessageSquareText} size="sm" />, onSelect: toSession }, ...p.menu]}
            actions={<>
              {p.views && <Segmented small label="View" {...p.views} />}
              {p.editing && <><Button size="sm" variant="ghost" onClick={p.onCancel}>Cancel</Button><Button size="sm" variant="primary" disabled={!p.save} onClick={() => p.save?.()} title="Save as a new version (Ctrl+S, or ⌘S on a Mac). The one you edited stays.">Save as a new version</Button></>}
            </>}>
            <div className="files__open" data-notice={p.notice ? '' : undefined}>{p.notice}{p.body}</div>
          </Main>
          {p.artifact && <InDetails>
            <Fold id="files.about" title="About it">
              <FactList>
                <Fact name="Kind">{kindOf({ name: p.artifact.name, kind: 'file', shown_as: p.artifact.shown_as })}</Fact>
                {made && <Fact name="Size" title={`${count(made.size)} bytes`}>{shortSize(made.size)}</Fact>}
                <When name="Made" at={made?.made_at} />
              </FactList>
              <Button size="sm" onClick={toSession}><Icon icon={MessageSquareText} size="sm" /><span className="files__name">{title}</span></Button>
            </Fold>
            <Fold id="files.versions" title="Versions" end={p.versions.length}>
              <List label="Versions">{[...p.versions].reverse().map((v) => <Row key={v.n} title={v.n === last ? `Version ${v.n}, the latest` : `Version ${v.n}`} end={shortTime(v.made_at)} current={v.n === p.n} onSelect={() => { if (!p.editing) p.onVersion(v.n) }} opens={false}
                menu={[{ label: 'Download', onSelect: () => take(session, id, v.n, p.artifact!.name) }]} />)}</List>
            </Fold>
          </InDetails>}
        </>
      )
    }} />
  )
}

/** Every made thing, under the session it was made in. */
function MadeList({ sessions, of, open, q, onOpen }: { sessions: CoreSession[]; of: (s: CoreSession) => Artifact[] | null; open: string | null; q: string; onOpen: (a: Artifact) => void }) {
  const words = q.toLocaleLowerCase().split(/\s+/).filter(Boolean)
  const fits = (text: string) => words.every((w) => text.toLocaleLowerCase().includes(w))
  const shown = sessions.map((s) => ({ s, list: (of(s) ?? []).filter((a) => !words.length || fits(`${a.name} ${s.title}`)), read: of(s) !== null })).filter((g) => g.list.length || (!g.read && !words.length))
  if (!shown.length) return words.length ? <Empty icon={SearchX} title="Nothing by that name" text="No made file, and no session that has some, is called so." /> : null
  return (
    <List label="Made by models">
      <Some of={shown} first={40}>{({ s, list, read }) => (
        <Group key={s.id} label={s.title || 'A session'} end={shortTime(s.updated_at)}>
          {!read && <Skeleton rows={Math.min(3, s.artifacts ?? 1)} lead />}
          {list.map((a) => <Row key={a.id} lead={<Icon icon={ARTIFACT_SIGN[a.shown_as]} />} title={a.name} end={a.versions > 1 ? plural(a.versions, 'version') : shortSize(a.size)} current={a.id === open} onSelect={() => onOpen(a)} menu={[
            { label: 'Open', lead: <Icon icon={ARTIFACT_SIGN[a.shown_as]} size="sm" />, onSelect: () => onOpen(a) }, { label: 'Download', onSelect: () => take(a.session_id, a.id, a.versions, a.name) },
          ]} />)}
        </Group>
      )}</Some>
    </List>
  )
}

/* ───────── what was deleted ───────── */

const KEPT_DAYS = 30
/** Everything deleted and still kept, of every place. */
function useGone(places: Place[], on: boolean) {
  const ticks = useFolderTicks((s) => s.ticks), missed = useFolderTicks((s) => s.all)
  const [got, setGot] = useState<{ place: Place; d: Deleted }[] | null>(null)
  const key = places.map((p) => p.id).join()
  useEffect(() => {
    if (!on) return
    let alive = true
    void Promise.all(places.map((place) => listDeleted(whereOf(place)).then((all) => all.map((d) => ({ place, d })), () => []))).then((all) => { if (alive) setGot(all.flat().sort((a, b) => b.d.at - a.d.at)) })
    return () => { alive = false }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [on, key, ticks, missed])
  return got
}

/* ───────── Files ───────── */

export function Files() {
  const places = usePlaces((s) => s.places), home = usePlaces((s) => s.home), problem = usePlaces((s) => s.problem)
  const focus = useFilesFocus((s) => s.focus), clearFocus = useFilesFocus((s) => s.clear)
  const [slot, setSlot] = useState<HTMLElement | null>(null)
  const [at, setAt] = useState<At>(lastAt)
  /** Where the person was, and where they came back from. */
  const [past, setPast] = useState<{ back: At[]; on: At[] }>({ back: [], on: [] })
  const now = useRef(at)
  now.current = at
  const go = useCallback((next: At) => { setPast((p) => ({ back: [...p.back.slice(-60), now.current], on: [] })); setAt(next) }, [])
  const back = () => { const to = past.back.at(-1); if (to) { setPast({ back: past.back.slice(0, -1), on: [at, ...past.on] }); setAt(to) } }
  const forward = () => { const to = past.on[0]; if (to) { setPast({ back: [...past.back, at], on: past.on.slice(1) }); setAt(to) } }

  const hidden = useSetting('ui.files.hidden', false), pictures = useSetting('ui.files.pictures', false), order = useSetting<Order>('ui.files.order', FIRST_ORDER)
  const setOrder = (o: Order) => setSetting('ui.files.order', o.by === 'name' && !o.down ? undefined : o)
  const [q, setQ] = useState('')
  const land = useRef(false)
  const [askOpen, setAskOpen] = useState(false)
  const [adding, setAdding] = useState<'place' | 'vault' | 'import' | null>(null)
  const [making, setMaking] = useState<'file' | 'folder' | null>(null)
  const [homeNo, setHomeNo] = useState(() => localStorage.getItem('demido.files.home') === 'no')
  const root = useRef<HTMLDivElement>(null), pick = useRef<HTMLInputElement>(null)
  useEffect(() => { watchFolders(); watchPlaces(); void readPlaces() }, [])

  // A place, and a file (`open`) or a folder (`in`) of it, named in the address, from elsewhere or for a window of its own.
  // The address stays, so that such a window comes back at it; `asked` in what is told says that it is asked for once more,
  // also when the person went elsewhere since.
  const location = useLocation()
  const told = useRef<{ search: string; asked?: number }>({ search: '' })
  useEffect(() => {
    const asked = (location.state as { asked?: number } | null)?.asked
    if (told.current.search === location.search && (!asked || told.current.asked === asked)) return
    told.current = { search: location.search, asked: asked ?? told.current.asked }
    const ask = new URLSearchParams(location.search), id = ask.get('place'), file = ask.get('open'), folder = ask.get('in')
    if (!id) return
    const where = id.startsWith('session:') ? id.slice('session:'.length) : `place:${id}`, path = file ? parentOf(file) : (folder ?? '')
    const { current: at } = now
    if (at.page === 'place' && at.where === where && at.path === path && (at.open?.kind === 'file' ? at.open.entry.path : at.open) === (file || null)) return
    go({ page: 'place', where, path, open: file ? { kind: 'file', entry: entryAt(file) } : null })
  }, [location, go])
  useEffect(() => { if (at !== NOWHERE) localStorage.setItem(LAST, JSON.stringify({ ...at, open: at.open?.kind === 'file' ? at.open : null })) }, [at])
  // An artifact opened from a conversation.
  useEffect(() => {
    if (!focus) return
    go({ page: 'made', where: now.current.where, path: now.current.path, open: { kind: 'artifact', session: focus.session, id: focus.artifact, n: focus.n } })
    clearFocus()
  }, [focus, clearFocus, go])

  const all = places ?? []
  const page = at.page
  const place = all.find((p) => whereOf(p) === at.where) ?? all[0] ?? null
  const where = place ? whereOf(place) : ''
  const here = place && at.where === where ? at : { ...at, path: '', open: null }
  const path = here.path, open = page === 'place' && here.open?.kind === 'file' ? here.open : null
  const artifact = page === 'made' && at.open?.kind === 'artifact' ? at.open : null
  const into = path ? nameOf(path) : (place?.name ?? '')
  const goTo = (p: Place, to = '') => { setQ(''); go({ page: 'place', where: whereOf(p), path: to, open: null }) }
  const goPage = (p: Page) => { setQ(''); go({ ...at, page: p, open: null }) }
  const goIn = (to: string) => { const from = path; setQ(''); go({ page: 'place', where, path: to, open: null }); chosen.only(from !== to && (!to || isUnder(from, to)) ? (to ? `${to}/` : '') + from.slice(to ? to.length + 1 : 0).split('/')[0]! : null); land.current = true }
  const openFile = (e: FolderEntry, inside = where) => { wasOpened(inside, e); chosen.only(e.path); land.current = true; go({ page: 'place', where: inside, path: inside === where && page === 'place' && (path === '' || isUnder(e.path, path)) ? path : parentOf(e.path), open: { kind: 'file', entry: e } }) }
  const close = () => { if (!open) return; chosen.only(open.entry.path); land.current = true; go({ ...here, path: !path || isUnder(open.entry.path, path) ? path : parentOf(open.entry.path), open: null }) }
  const refresh = () => void readPlaces()

  const folder = useFolder(where, path, hidden, order)
  const found = useSearch(where, place?.kind === 'vault' && !hidden ? place.id : null, path, page === 'place' ? q : '', hidden)
  const rows = found.rows ?? folder.rows
  const chosen = useChosen(useMemo(() => (rows ?? []).map((r) => r.key), [rows]))
  const picked = useMemo(() => (rows ?? []).filter((r) => chosen.keys.has(r.key)).map((r) => r.entry), [rows, chosen.keys])
  // Going into a folder, out of it, or to a file leaves the keyboard in the list, where it was.
  useEffect(() => {
    if (!land.current || !rows) return
    land.current = false
    const at = document.activeElement
    if (!at || at === document.body || root.current?.contains(at)) root.current?.querySelector<HTMLElement>(':is(.files__beside, .files__scroll) :is(.rows, .files__tiles)')?.focus({ preventScroll: true })
  }, [rows, path, open])
  const placeActs = usePlaceActs(page === 'place' ? place : null, refresh)
  const held = useHeld((s) => s.things.length)
  const drafts = useDrafts((s) => s.drafts)
  const unsaved = useMemo(() => Object.entries(drafts).filter(([, d]) => !d.asWritten).map(([key]) => { const cut = key.indexOf('\u0000'); return { where: key.slice(0, cut), path: key.slice(cut + 1) } }), [drafts])

  /** The one open now says so itself; listed once it is left, so that nothing moves while one writes. */
  const elsewhere = unsaved.filter((u) => u.where !== where || u.path !== open?.entry.path)

  const recent = useRecent((s) => s.list)
  const makers = useMakers()
  const made = useMade(makers.sessions, page === 'made')
  const gone = useGone(all, page === 'gone')
  const [goneAt, setGoneAt] = useState<string | null>(null)
  const given = useArtifacts(page === 'place' && place?.kind === 'session' ? where : undefined)
  const drop = useDropMark((e) => void letGoIn(e, where, path, into))

  const stepPicture = (way: 1 | -1) => {
    const all = (rows ?? []).map((r) => r.entry).filter((e) => e.shown_as === 'image' || e.shown_as === 'svg'), i = all.findIndex((e) => e.path === open?.entry.path), next = all[i + way]
    if (i >= 0 && next) setAt((a) => ({ ...a, open: { kind: 'file', entry: next } }))
  }
  // Keys of the whole window, where nothing in it took them.
  useKeysHere(root, true, (e) => {
    const mod = e.ctrlKey || e.metaKey
    if (inField(e) || (e.target as Element | null)?.closest?.('.cm-editor, [role="menu"], [role="dialog"]')) return
    if (e.altKey && !mod && e.key === 'ArrowLeft') back()
    else if (e.altKey && !mod && e.key === 'ArrowRight') forward()
    else if (page === 'place' && ((e.altKey && !mod && e.key === 'ArrowUp') || (e.key === 'Backspace' && !mod))) { if (open) close(); else if (path) goIn(parentOf(path)); else return }
    else if (e.key === 'Escape' && open) close()
    else if (e.key === 'Escape' && page === 'place' && picked.length) chosen.only(null)
    else if (page === 'place' && place && mod && e.shiftKey && e.key.toLowerCase() === 'n') setMaking('folder')
    else if (page === 'place' && place && mod && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'v' && held) void paste(where, path, into)
    else return
    e.preventDefault()
  })

  /* what can be made here, and how it is shown */
  const make: MenuEntry[] = [
    { label: 'New file…', lead: <Icon icon={FilePlus} size="sm" />, onSelect: () => setMaking('file') },
    { label: 'New folder…', hint: 'Ctrl+Shift+N', lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => setMaking('folder') },
    { label: 'Put files here…', hint: 'or drop them', lead: <Icon icon={Upload} size="sm" />, onSelect: () => pick.current?.click() },
    ...(held ? [{ label: held === 1 ? 'Paste' : `Paste ${plural(held, 'thing')}`, hint: 'Ctrl+V', lead: <Icon icon={ClipboardPaste} size="sm" />, onSelect: () => void paste(where, path, into) }] : []),
  ]
  const views: MenuEntry[] = [
    { label: 'As a list', lead: <Icon icon={ListSign} size="sm" />, checked: !pictures, onSelect: () => setSetting('ui.files.pictures', undefined) },
    { label: 'As pictures', lead: <Icon icon={LayoutGrid} size="sm" />, checked: pictures, onSelect: () => setSetting('ui.files.pictures', true) },
    { kind: 'label', label: 'Sorted by' },
    ...BY.map(([by, label]): MenuEntry => ({ label, checked: order.by === by, onSelect: () => setOrder({ by, down: by === 'changed' || by === 'size' }) })),
    { label: 'The other way round', lead: <Icon icon={ArrowUpDown} size="sm" />, checked: order.down !== (order.by === 'changed' || order.by === 'size'), onSelect: () => setOrder({ ...order, down: !order.down }) },
    { kind: 'sep' },
    { label: 'Hidden files', lead: <Icon icon={Eye} size="sm" />, checked: hidden, onSelect: () => setSetting('ui.files.hidden', hidden ? undefined : true) },
  ]
  useInFront(open?.kind === 'file' && place && { about: { kind: 'file', place: placeIdOf(where), path: open.entry.path }, title: open.entry.name })
  // What is open here is moved (dragged, pasted, from any window): it stays open, where it is now.
  useMoved((from, to, entry) => {
    if (!open || open.kind !== 'file' || from.where !== where || !isUnder(open.entry.path, from.path)) return
    const now = open.entry.path === from.path ? entry : { ...open.entry, path: entry.path + open.entry.path.slice(from.path.length) }
    setAt((a) => ({ ...a, where: to, path: to === where && (!a.path || isUnder(now.path, a.path)) ? a.path : parentOf(now.path), open: { kind: 'file', entry: now } }))
  })
  const folderActs = useActs({ where, place, onOpen: openFile, onGo: goIn, onRenamed: (from, to) => { if (path === from) go({ ...here, path: to.path }) }, onDeleted: (p) => { if (isUnder(path, p)) goIn(parentOf(p)) } })
  const thisFolder: FolderEntry = { name: into, path, kind: 'folder', shown_as: null, size: 0, modified: null }

  const find = <Find value={q} onChange={setQ} label={page === 'made' ? 'Search what models made' : page === 'place' ? `Search in ${into || 'Files'}` : 'Search'} busy={found.busy} />
  const nothing = found.rows
    ? (found.busy ? <Skeleton rows={4} lead /> : <Empty icon={SearchX} title="Nothing by that name" text={found.more ? `The first 400 folders in ${into} were looked through. Go further in to search the rest.` : `Neither in ${into} nor in the folders in it.`} />)
    : <Empty icon={FolderOpen} title="Nothing here yet" text="Drop files in from this computer, or make one." action={open ? undefined : <><Button onClick={() => setMaking('file')}><Icon icon={FilePlus} size="sm" />New file</Button><Button variant="ghost" onClick={() => pick.current?.click()}><Icon icon={Upload} size="sm" />Put files here</Button></>} />
  const list = (quick: boolean) => !place ? null
    : folder.problem && !found.rows ? <div className="files__said"><Signal level="caution" actions={<><Button size="sm" onClick={folder.again}>Try again</Button>{path && <Button size="sm" variant="ghost" onClick={() => goIn(parentOf(path))}>Up a folder</Button>}</>}>{into} could not be opened. {folder.problem}</Signal></div>
    : !rows ? <Skeleton rows={8} lead />
    : <>
        <FileList where={where} place={place} path={path} into={into} rows={rows} chosen={chosen} current={open?.entry.path ?? null} quick={quick} pictures={pictures} words={found.rows ? found.words : undefined} label={`What is in ${into}`}
          onOpen={openFile} onGo={quick ? undefined : goIn} onFold={found.rows ? (quick ? (p) => goIn(p) : undefined) : folder.fold} empty={nothing}
          onRenamed={(from, to) => { if (open && isUnder(open.entry.path, from)) setAt((a) => ({ ...a, open: { kind: 'file', entry: open.entry.path === from ? to : { ...open.entry, path: to.path + open.entry.path.slice(from.length) } } })) }}
          onDeleted={(p) => { if (open && isUnder(open.entry.path, p)) close() }} />
        {found.rows && rows.length > 0 && found.more && <p className="app-empty">Only the first 400 folders were looked through.</p>}
        {!found.rows && folder.listing && folder.listing.more > 0 && <p className="app-empty">{count(folder.listing.more)} more are not listed.</p>}
      </>

  const steps = (up: (() => void) | null, way?: ReactNode) => <Steps back={past.back.length ? back : null} on={past.on.length ? forward : null} up={up}>{way}</Steps>
  const listedNow = open ? (rows?.find((r) => r.key === open.entry.path)?.entry ?? open.entry) : null
  const askable = open && ASKABLE.has(open.entry.shown_as ?? '')
  const asking = Boolean(askOpen && askable)
  const placeOf = (w: string) => all.find((p) => whereOf(p) === w) ?? null
  const inWords = (p: Place, file: string) => [p.name, ...parentOf(file).split('/').filter(Boolean)].join(' › ')
  const hasDetails = page === 'place' ? Boolean(place) && (!place!.missing || Boolean(open)) : page === 'made' ? Boolean(artifact) : page === 'gone' && Boolean(gone?.some((g) => g.d.id === goneAt))
  const known = recent.filter((r) => placeOf(r.where))
  const goneNow = gone?.find((g) => g.d.id === goneAt) ?? null
  const putBack = (g: { place: Place; d: Deleted }) => void giveBack(whereOf(g.place), g.d).then((e) => { if (e) toast(`${e.name} is back in ${parentOf(e.path) || g.place.name}.`, { label: 'Show it', run: () => { if (e.kind === 'file') openFile(e, whereOf(g.place)); else goTo(g.place, e.path) } }, 'task-done') })

  return (
    <DetailsSlot.Provider value={slot}>
      <div ref={root} className="files">
        <Screen name="files" place={`${page}:${where}:${path}:${open?.entry.path ?? artifact?.id ?? ''}`} details={hasDetails && !asking ? <div ref={setSlot} /> : undefined}>
          <Places beside={Boolean(open || artifact)} actions={
            <Menu align="end" trigger={<Button variant="ghost" size="sm" iconOnly aria-label="Add a place"><Icon icon={Plus} /></Button>} items={[
              { label: 'Add a folder of this computer…', lead: <Icon icon={HardDrive} size="sm" />, onSelect: () => setAdding('place') },
              { label: 'New vault…', lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => setAdding('vault') },
              { label: 'Import an Obsidian vault…', lead: <Icon icon={FolderInput} size="sm" />, onSelect: () => setAdding('import') },
            ]} />}>
            <List label="Places">
              <PlaceLine icon={Clock} name="Recent" current={page === 'recent'} onSelect={() => goPage('recent')} />
              <PlaceLine icon={Gift} name="Made by models" current={page === 'made'} count={makers.count} onSelect={() => goPage('made')} />
              <PlaceLine icon={Trash2} name="Deleted" current={page === 'gone'} onSelect={() => goPage('gone')} />
              {elsewhere.length > 0 && <Group label="Not saved">{elsewhere.map((u) => { const p = placeOf(u.where); return p && <PlaceLine key={`${u.where}\u0000${u.path}`} icon={signOf(entryAt(u.path))} name={nameOf(u.path)} onSelect={() => openFile(entryAt(u.path), u.where)} /> })}</Group>}
              {problem && !places && <div className="files__said"><Signal level="caution" actions={<Button size="sm" onClick={refresh}>Try again</Button>}>The places could not be read. {problem}</Signal></div>}
              {!places && !problem && <Skeleton rows={5} lead />}
              {all.some((p) => p.kind === 'vault') && <Group label="Vaults" fold="files.vaults">{all.filter((p) => p.kind === 'vault').map((p) => <PlaceItem key={p.id} place={p} current={page === 'place' && p.id === place?.id} onGo={() => goTo(p)} onChanged={refresh} />)}</Group>}
              {places && <Group label="Folders" fold="files.folders">
                {all.filter((p) => p.kind === 'folder').map((p) => <PlaceItem key={p.id} place={p} current={page === 'place' && p.id === place?.id} onGo={() => goTo(p)} onChanged={refresh} />)}
                {home && !homeNo && <HomeOffer home={home} onAdd={() => void addPlace(home, 'folder').then((p) => { refresh(); goTo(p) }, (e: Error) => toast(e.message, undefined, 'task-failed'))} onNo={() => { localStorage.setItem('demido.files.home', 'no'); setHomeNo(true) }} />}
                {!all.some((p) => p.kind === 'folder') && (!home || homeNo) && <PlaceLine icon={Plus} name="Add a folder…" opens={false} onSelect={() => setAdding('place')} />}
              </Group>}
              {all.some((p) => p.kind === 'session') && <Group label="Sessions' folders" fold="files.sessions"><Some of={all.filter((p) => p.kind === 'session')} first={60}>{(p) => <PlaceItem key={p.id} place={p} current={page === 'place' && p.id === place?.id} onGo={() => goTo(p)} onChanged={refresh} />}</Some></Group>}
            </List>
          </Places>

          {page === 'place' && place && open && listedNow && <>
            <Mid label={`What is in ${into}`} find={find} actions={<Menu align="end" trigger={<Button variant="ghost" size="sm" iconOnly aria-label="Make something here"><Icon icon={Plus} /></Button>} items={[...make, { kind: 'sep' }, { kind: 'more', label: 'Sorted by', items: views.slice(3, 8) }, ...views.slice(-1)]} />}>
              <div className="files__beside" {...drop}>
                {!found.rows && <UpRow into={into} where={where} path={path} over={path ? (nameOf(parentOf(path)) || place.name) : null} onUp={() => (path ? setAt((a) => ({ ...a, path: parentOf(path) })) : close())} />}
                {list(true)}
              </div>
            </Mid>
            <OpenFile key={`${where}\u0000${open.entry.path}`} place={place} where={where} entry={open.entry} now={listedNow} lead={steps(null)} onOpen={openFile} onGo={goIn} onClose={close} onStep={stepPicture}
              onRenamed={(_, to) => { wasOpened(where, to); setAt((a) => ({ ...a, open: { kind: 'file', entry: to } })) }} asking={asking} onAsk={() => setAskOpen(!askOpen)} />
          </>}

          {page === 'place' && place && !open && (
            <Main flush title={into} lead={steps(path ? () => goIn(parentOf(path)) : null, path ? <Way place={place} where={where} path={parentOf(path)} onGo={goIn} /> : undefined)}
              menu={[...make, { kind: 'sep' }, ...(path ? folderActs.menu([thisFolder]).slice(1) : placeActs.items)]}
              actions={!place.missing && <>
                <span className="files__find">{find}</span>
                <Tip label="How it is shown" side="bottom"><span><Menu align="end" trigger={<Button variant="ghost" size="sm" iconOnly aria-label="How it is shown"><Icon icon={pictures ? LayoutGrid : ListSign} /></Button>} items={views} /></span></Tip>
                <Menu align="end" trigger={<Button variant="primary" size="sm" aria-label="New"><Icon icon={Plus} size="sm" /><span className="files__word">New</span></Button>} items={make} />
              </>}>
              {place.missing ? <div className="files__preview"><Empty icon={Unplug} title="This folder is not there now" text={<>A disk that is not attached, or a folder that was moved. Files shows it again when it is back at <span className="d-mono files__path">{place.path}</span></>} action={<Button onClick={refresh}>Look again</Button>} /></div> : (
                <div className="files__whole" {...drop} onClick={(e) => { if (e.target === e.currentTarget || (e.target as Element).classList.contains('files__scroll')) chosen.only(null) }}>
                  {!path && <InStep place={place} />}
                  {!pictures && rows && rows.length > 0 && <Columns order={order} onOrder={setOrder} />}
                  <div className="files__scroll">{list(false)}</div>
                </div>
              )}
            </Main>
          )}
          {page === 'place' && place && !open && !place.missing && <InDetails>
            {picked.length > 1 ? <AboutMany entries={picked} /> : picked[0] ? <AboutEntry where={where} place={place} entry={picked[0]} look /> : <AboutFolder place={place} path={path} listing={folder.listing} />}
            {given && given.length > 0 && !picked.length && <Fold id="files.given" title="Made by models here" end={given.length}><List label="Made by models here">{given.map((a) => <Row key={a.id} lead={<Icon icon={ARTIFACT_SIGN[a.shown_as]} />} title={a.name} end={a.versions > 1 ? plural(a.versions, 'version') : undefined} opens={false} onSelect={() => go({ ...at, page: 'made', open: { kind: 'artifact', session: where, id: a.id } })} />)}</List></Fold>}
          </InDetails>}
          {page === 'place' && !place && (
            <Main title={places ? 'No places yet' : 'Files'}>
              <div className="app-page"><div className="app-page__inner">{places ? <Empty icon={FolderOpen} title="Add a folder to see its files" text="Files shows the folders you add, your vaults and the folders of your sessions, and nothing else of this computer." action={<Button variant="primary" onClick={() => setAdding('place')}><Icon icon={Plus} size="sm" />Add a folder</Button>} /> : !problem && <Skeleton rows={6} lead />}</div></div>
            </Main>
          )}

          {page === 'recent' && (
            <Main title="Recent" lead={steps(null)} menu={known.length ? [{ label: 'Empty this list', hint: 'the files stay', onSelect: emptyRecent }] : undefined}>
              <div className="app-page"><div className="app-page__inner">
                {!known.length ? <Empty icon={Clock} title="No files opened yet" text="Files you open here are listed, the last one first." /> : (
                  <List label="Files opened lately"><Some of={known}>{(r) => {
                    const p = placeOf(r.where)!, e = { ...entryAt(r.entry.path), shown_as: r.entry.shown_as }
                    return <Row key={`${r.where}\u0000${r.entry.path}`} lead={<Icon icon={signOf(e)} />} title={r.entry.name} sub={inWords(p, r.entry.path)} end={shortTime(r.at)} onSelect={() => openFile(e, r.where)} menu={[
                      { label: 'Open', lead: <Icon icon={signOf(e)} size="sm" />, onSelect: () => openFile(e, r.where) }, { label: 'Open its folder', lead: <Icon icon={FolderOpen} size="sm" />, onSelect: () => goTo(p, parentOf(r.entry.path)) },
                      { kind: 'sep' }, { label: 'Take it off this list', onSelect: () => takeOff(r) },
                    ]} />
                  }}</Some></List>
                )}
              </div></div>
            </Main>
          )}

          {page === 'made' && artifact && <>
            <Mid label="Made by models" find={find}>{makers.sessions ? <MadeList sessions={makers.sessions} of={made.of} open={artifact.id} q={q} onOpen={(a) => go({ ...at, open: { kind: 'artifact', session: a.session_id, id: a.id } })} /> : <Skeleton rows={8} lead />}</Mid>
            <OpenArtifact key={`${artifact.id}:${artifact.n ?? 'last'}`} session={artifact.session} id={artifact.id} n={artifact.n} place={placeOf(artifact.session)} title={makers.sessions?.find((s) => s.id === artifact.session)?.title ?? 'Its session'} lead={steps(null)} onPut={(e) => openFile(e, artifact.session)} />
          </>}
          {page === 'made' && !artifact && (
            <Main title="Made by models" lead={steps(null)} actions={makers.count > 0 && <span className="files__find">{find}</span>}>
              <div className="app-page"><div className="app-page__inner">
                {made.failed > 0 && <Signal level="caution">What {plural(made.failed, 'session')} made could not be read.</Signal>}
                {!makers.sessions ? <Skeleton rows={8} lead /> : !makers.count ? <Empty icon={Gift} title="Models made nothing yet" text="When a model gives you a file in a session, it is kept here with every version of it." /> : <MadeList sessions={makers.sessions} of={made.of} open={null} q={q} onOpen={(a) => go({ ...at, open: { kind: 'artifact', session: a.session_id, id: a.id } })} />}
              </div></div>
            </Main>
          )}

          {page === 'gone' && (
            <Main title="Deleted" sub={gone?.length ? `Kept for ${KEPT_DAYS} days` : undefined} lead={steps(null)}>
              <div className="app-page"><div className="app-page__inner">
                {!gone ? <Skeleton rows={6} lead /> : !gone.length ? <Empty icon={Trash2} title="Nothing was deleted" text={`What you delete is kept here for ${KEPT_DAYS} days, to be put back where it was.`} /> : (
                  <List label="Deleted"><Some of={gone}>{(g) => {
                    const e = { name: nameOf(g.d.path), kind: g.d.kind ?? ('file' as const), shown_as: null }
                    return <Row key={g.d.id} lead={<Icon icon={signOf(e)} />} title={e.name} sub={inWords(g.place, g.d.path)} end={shortTime(g.d.at)} current={g.d.id === goneAt} opens={false} onSelect={() => setGoneAt(g.d.id)} menu={[{ label: 'Put it back', lead: <Icon icon={Undo2} size="sm" />, onSelect: () => putBack(g) }]} />
                  }}</Some></List>
                )}
              </div></div>
            </Main>
          )}
          {page === 'gone' && goneNow && <InDetails>
            <Fold id="files.about" title={nameOf(goneNow.d.path)}>
              <FactList>
                <Fact name="Kind">{kindOf({ name: nameOf(goneNow.d.path), kind: goneNow.d.kind ?? 'file', shown_as: null })}</Fact>
                <Fact name="Size">{shortSize(goneNow.d.size)}</Fact>
                <When name="Deleted" at={goneNow.d.at} />
                <Fact name="Kept until" title={longTime(goneNow.d.at + KEPT_DAYS * 86_400_000)}>{shortTime(goneNow.d.at + KEPT_DAYS * 86_400_000)}</Fact>
                <Fact name="Was in" title={inWords(goneNow.place, goneNow.d.path)}>{parentOf(goneNow.d.path).split('/').at(-1) || goneNow.place.name}</Fact>
              </FactList>
              <Button onClick={() => putBack(goneNow)}><Icon icon={Undo2} size="sm" />Put it back</Button>
            </Fold>
          </InDetails>}

          {asking && place && open && <AskBeside about={{ kind: 'file', place: placeIdOf(where), path: open.entry.path }} title={`About ${open.entry.name}`} onClose={() => setAskOpen(false)}
            suggestions={['What is this, in two lines?', 'What does it say about the dates and the people in it?', 'What should I do about it?']} />}
        </Screen>
        <input ref={pick} type="file" multiple hidden onChange={(e) => { const files = [...(e.target.files ?? [])]; e.target.value = ''; void putFiles(files, where, path, into) }} />
        {placeActs.dialogs}
        {folderActs.dialogs}
        {adding && <AddPlace how={adding} home={home} onClose={() => setAdding(null)} onAdded={(p) => { refresh(); goTo(p) }} />}
        {making && place && <NameIt title={making === 'folder' ? 'A new folder' : 'A new file'} text={`In ${into}. A “/” in the name makes folders on the way.`} label="Its name" initial={making === 'folder' ? 'New folder' : place.kind === 'vault' ? 'Untitled.md' : 'notes.md'} action="Make it" onClose={() => setMaking(null)}
          done={async (name) => {
            const p = joined(path, name.replace(/^\/+/, ''))
            try {
              if (making === 'folder') { await newFolder(where, p); useFolderTicks.getState().bump(where); goIn(p) } else { const made = await newFile(where, p); useFolderTicks.getState().bump(where); openFile(made); land.current = false; writeSoon(root) }
              return null
            } catch (e) {
              return e instanceof CoreProblem && e.status === 409 ? `${name} is there already.` : (e as Error).message
            }
          }} />}
      </div>
    </DetailsSlot.Provider>
  )
}

export const feature: Feature = { id: 'files', title: 'Files', icon: Folder, group: 'work', order: 2, path: 'files', Page: Files }
