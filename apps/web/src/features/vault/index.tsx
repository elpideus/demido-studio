/* The Vault (DECISIONS I9, research note 46): a vault's notes, Obsidian's Markdown read and written as Obsidian does.
   At the left the notes by their folders, the tags, what was starred and a search; in the middle the note that is open
   (note.tsx), the notes as they were changed, or the graph; at the right what is known of what is open. */
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Route, Routes, useLocation, useNavigate, useParams } from 'react-router'
import { AppWindow, ArrowDownUp, BookOpen, CalendarDays, ChevronLeft, ChevronRight, ChevronsUpDown, Clock, CornerDownLeft, FilePlus, FileStack, FileText, FolderCog, FolderInput, FolderOpen, FolderPlus, Frame, Hash, LayoutTemplate, ListChevronsDownUp, ListChevronsUpDown, Network, SlidersHorizontal, Star, StarOff } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { useCore } from '@/data/core'
import { listNotes, readPlaces, searchNotes, usePlaces, watchPlaces, type Found, type NoteSummary, type Place, type VaultSettings, whereOf } from '@/data/places'
import { readText, saveText, useFolderTick, watchFolders, type FolderEntry } from '@/data/session-files'
import { setSetting, setting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { open as openWindow } from '@/desktop/store'
import { Button, Empty, Glyph, Icon, Menu, Segmented, Signal, Skeleton, Tip, type MenuEntry } from '@/ui'
import { count, plural, shortSize } from '@/ui/format'
import { inField, useKeysHere } from '@/ui/keys'
import { Fact, FactList, Find, Fold, Group, List, Place as PlaceLine } from '@/ui/list'
import { Main, Screen, Side, useScreen } from '@/ui/screen'
import { useSearched } from '@/ui/searched'
import { useInFront } from '@/data/about'
import { AskBeside } from '@/features/sessions/ask-beside'
import type { VaultActs } from '@/features/files/acts'
import { fileAddress } from '@/features/files/acts'
import { NameIt } from '@/features/files/ask'
import { InStep } from '@/features/files/in-step'
import { entryAt, joined } from '@/features/files/kinds'
import type { Order } from '@/features/files/listing'
import { letGoIn, make, taken, useDropMark, useMoved } from '@/features/files/ops'
import { AddPlace, usePlaceActs } from '@/features/files/places'
import { wasOpened } from '@/features/files/recent'
import { DetailsSlot, InDetails } from '@/features/files/slot'
import { redoLast, undoLast } from '@/features/files/undo'
import { WorkStrip } from '@/features/files/work'
import '@/features/files/files.css'
import { BoardView } from './board-view'
import { openToday } from './daily'
import type { GraphShown, HowFar } from './graph'
import { Lately } from './lately'
import { calledBy, isBoard, isNote, isOurs, noteUrl } from './links'
import { NoteView, saveTheRest, type GoTo } from './note'
import { Switcher } from './switcher'
import { begunWith, FIRST, keepTemplatesIn, PickTemplate, templateSet, templatesIn, type TemplateSet } from './templates'
import { foldersTo, NotesTree, Results, Tags } from './tree'
import './vault.css'

export { resolver } from './links'
const GraphView = lazy(() => import('./graph'))

const LAST = 'demido.vault.last'
const NONE: string[] = []
const BY_NAME: Order = { by: 'name', down: false }
const GRAPH: GraphShown = { far: '1', files: false, missing: true, tags: false }
const inWindows = () => setting('appearance.desktop', true)

/* ───────── back and forward ───────── */

/** Where the person was in this window. A place gone back to is not a new one. */
function useTrail(now: string, go: (to: string) => void) {
  const [trail, setTrail] = useState({ list: [now], i: 0 })
  useEffect(() => { setTrail((t) => (t.list[t.i] === now ? t : { list: [...t.list.slice(0, t.i + 1), now].slice(-80), i: Math.min(t.i + 1, 79) })) }, [now])
  const to = (i: number) => (i >= 0 && i < trail.list.length ? () => { setTrail({ ...trail, i }); go(trail.list[i]!) } : null)
  return { back: to(trail.i - 1), on: to(trail.i + 1), renamed: (from: string, name: string) => setTrail((t) => ({ ...t, list: t.list.map((x) => (x === from ? name : x)) })) }
}

function Steps({ back, on }: { back: (() => void) | null; on: (() => void) | null }) {
  const { size } = useScreen()
  if (size === 'narrow') return null
  return (
    <span className="files__steps">
      <Tip label="Back" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="Back" disabled={!back} onClick={() => back?.()}><Icon icon={ChevronLeft} /></Button></Tip>
      <Tip label="Forward" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="Forward" disabled={!on} onClick={() => on?.()}><Icon icon={ChevronRight} /></Button></Tip>
    </span>
  )
}

/* ───────── the vault ───────── */

interface Listed { of: string; notes: NoteSummary[]; settings: VaultSettings; files: string[] }

function Vault() {
  const params = useParams(), location = useLocation(), navigate = useNavigate()
  const places = usePlaces((s) => s.places), home = usePlaces((s) => s.home), unread = usePlaces((s) => s.problem)
  const vaults = (places ?? []).filter((p) => p.kind === 'vault')
  const id = params.place ?? localStorage.getItem(LAST) ?? 'vault'
  const place = vaults.find((v) => v.id === id) ?? vaults[0]
  const path = (() => { const raw = params['*'] ?? ''; try { return decodeURIComponent(raw) } catch { return raw } })()
  const where = place ? `place:${place.id}` : ''
  const tick = useFolderTick(where)
  const [got, setGot] = useState<Listed | null>(null)
  const listed = got && got.of === place?.id ? got : null
  const [problem, setProblem] = useState<string | null>(null)
  const [slot, setSlot] = useState<HTMLElement | null>(null)
  const [graph, setGraph] = useState(false)
  const [asking, setAsking] = useState(false)
  const [going, setGoing] = useState(false)
  const [adding, setAdding] = useState<'vault' | 'import' | null>(null)
  const [folderIn, setFolderIn] = useState<string | null>(null)
  /** A new note from a template: in which folder. */
  const [from, setFrom] = useState<{ set: TemplateSet; folder?: string; /** Chosen: then its name is asked for, which the template may write in it. */ template?: NoteSummary } | null>(null)
  /** Folders made here: the core lists notes, and says nothing of a folder without one. */
  const [folders, setFolders] = useState<string[]>([])
  const order = useSetting<Order>('ui.vault.order', BY_NAME), others = useSetting('ui.vault.files', false), tagsOpen = useSetting('ui.vault.tags', false)
  const starred = useSetting(`ui.vault.starred.${place?.id}`, NONE), recent = useSetting(`ui.vault.recent.${place?.id}`, NONE)
  const shows = useSetting('ui.vault.graph', GRAPH)
  const [size, setSize] = useState<[number, number] | null>(null)
  const [typed, setTyped] = useSearched()
  const [found, setFound] = useState<{ q: string; list: Found[]; problem?: string } | null>(null)
  const [again, setAgain] = useState(0)
  const root = useRef<HTMLDivElement>(null)
  useEffect(() => { watchFolders(); watchPlaces(); if (!places) void readPlaces(); saveTheRest() }, [])
  useEffect(() => { if (place) localStorage.setItem(LAST, place.id) }, [place])
  useEffect(() => { setFolders([]) }, [place?.id])
  const relist = useCallback(() => {
    if (!place) return () => {}
    let alive = true
    listNotes(place.id).then((l) => { if (alive) { setGot({ of: place.id, ...l }); setProblem(null) } }, (e: Error) => { if (alive) setProblem(e.message) })
    return () => { alive = false }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [place?.id])
  useEffect(() => {
    let end = () => {}
    const later = window.setTimeout(() => { end = relist() }, listed ? 300 : 0)
    return () => { window.clearTimeout(later); end() }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [relist, tick])
  const sought = typed.trim()
  useEffect(() => {
    if (!place || !sought) { setFound(null); return }
    let alive = true
    const later = window.setTimeout(() => { searchNotes(place.id, sought).then((list) => { if (alive) setFound({ q: sought, list }) }, (e: Error) => { if (alive) setFound({ q: sought, list: [], problem: e.message }) }) }, 200)
    return () => { alive = false; window.clearTimeout(later) }
  }, [place?.id, sought, tick, again])

  const base = place ? noteUrl(place.id, '') : '/vault'
  const openNote = useCallback((p: string, at?: GoTo) => { setGraph(false); navigate(noteUrl(place!.id, p), { state: at ?? null }) }, [place, navigate])
  const openAny = (p: string, newWindow = false, at?: GoTo) => {
    if (!isOurs(p)) navigate(fileAddress(place!.id, entryAt(p)))
    else if (newWindow && inWindows()) openWindow(noteUrl(place!.id, p), { fresh: true })
    else openNote(p, at)
  }
  const trail = useTrail(graph ? '?graph' : path, (to) => { setGraph(to === '?graph'); if (to !== '?graph') navigate(noteUrl(place!.id, to)) })
  useEffect(() => { if (path && isOurs(path) && place) wasOpened(whereOf(place), entryAt(path)) }, [path, place?.id]) // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { if (path && isOurs(path) && place) setSetting(`ui.vault.recent.${place.id}`, [path, ...(setting(`ui.vault.recent.${place.id}`, NONE)).filter((p) => p !== path)].slice(0, 20)) }, [path, place?.id])

  /** Makes a note or a canvas where Obsidian's settings say, or in the folder asked for, and opens it. */
  const newOne = useCallback(async (folder?: string, how: { ending?: string; template?: string; set?: TemplateSet; first?: string; name?: string } = {}) => {
    if (!place || !listed) return null
    const set = listed.settings, ending = how.ending ?? '.md'
    const at = folder ?? (set.new_notes === 'folder' && set.new_notes_folder ? set.new_notes_folder.replace(/^\/+|\/+$/g, '') : set.new_notes === 'current' ? foldersTo(path).at(-1) ?? '' : '')
    const there = new Set([...listed.notes.map((x) => x.path), ...listed.files].map((p) => p.toLowerCase()))
    let n = 0, name = joined(at, `${how.name ?? 'Untitled'}${ending}`)
    while (!how.name && there.has(name.toLowerCase())) name = joined(at, `Untitled ${++n}${ending}`)
    try {
      const made = await make(where, name, 'file')
      const text = how.template ? begunWith((await readText(where, how.template, 0)).text, calledBy(made.path), how.set!) : how.first
      if (text) await saveText(where, made.path, text, '*')
      openNote(made.path)
      if (!how.name) nameSoon(root)
      return null
    } catch (e) {
      if (how.name) return taken(e, `${how.name}${ending}`)
      toast(`Not made. ${(e as Error).message}`, undefined, 'task-failed')
      return null
    }
  }, [place, listed, path, where, openNote])
  const newNote = useCallback((folder?: string) => newOne(folder), [newOne])
  const newBoard = useCallback((folder?: string) => newOne(folder, { ending: '.canvas' }), [newOne])
  const fromTemplate = useCallback((folder?: string) => void templateSet(where).then((set) => setFrom({ set, folder })), [where])
  const makeNamed = async (name: string) => { try { openNote((await make(where, `${name}.md`, 'file')).path, { write: 'start' }) } catch (e) { toast(`Not made. ${taken(e, name)}`, undefined, 'task-failed') } }
  const today = () => void openToday(place!, listed?.notes ?? []).then((p) => openNote(p, { write: 'end' }), (e: Error) => toast(`Today's note was not opened. ${e.message}`, undefined, 'task-failed'))
  const star = useCallback((p: string) => setSetting(`ui.vault.starred.${place?.id}`, starred.includes(p) ? (starred.length > 1 ? starred.filter((x) => x !== p) : undefined) : [...starred, p]), [starred, place?.id])

  const vault = useMemo((): VaultActs => ({
    onNew: (folder) => void newNote(folder), onNewFolder: setFolderIn,
    more: (e) => (e.kind === 'folder' ? [
      { label: 'New note from a template…', lead: <Icon icon={LayoutTemplate} size="sm" />, onSelect: () => fromTemplate(e.path) },
      { label: 'New canvas here', lead: <Icon icon={Frame} size="sm" />, onSelect: () => void newBoard(e.path) },
      { label: 'Keep templates here', lead: <Icon icon={FolderCog} size="sm" />, onSelect: () => void keepTemplatesIn(where, e.path).then(() => toast(`The notes in ${e.name} are templates now.`, undefined, 'task-done'), (err: Error) => toast(`Not changed. ${err.message}`, undefined, 'task-failed')) },
    ] : isOurs(e.path) ? [{ label: starred.includes(e.path) ? 'Take its star off' : 'Star it', lead: <Icon icon={starred.includes(e.path) ? StarOff : Star} size="sm" />, onSelect: () => star(e.path) }] : []),
  }), [newNote, newBoard, fromTemplate, where, starred, star])
  /** Its name changed, or it went to another folder: what is open and what is starred follow it. */
  const renamed = (from: string, to: string, write?: boolean) => {
    const now = (p: string) => (p === from ? to : p.startsWith(`${from}/`) ? to + p.slice(from.length) : p)
    if (starred.some((p) => now(p) !== p)) setSetting(`ui.vault.starred.${place!.id}`, starred.map(now))
    setFolders((all) => all.map(now))
    trail.renamed(path, now(path))
    if (now(path) !== path) navigate(noteUrl(place!.id, now(path)), { replace: true, state: write ? { write: 'start' } satisfies GoTo : null })
  }
  const gone = (p: string) => {
    const under = (x: string) => x === p || x.startsWith(`${p}/`)
    setFolders((all) => all.filter((x) => !under(x)))
    // Its star is kept: put back, it has it again; until then it is not shown.
    if (under(path)) navigate(base, { replace: true })
  }
  useInFront(!!path && !graph && place && { about: { kind: 'file', place: place.id, path }, title: calledBy(path) })
  useMoved((from, to, entry) => { if (from.where !== where) return; if (to === where) renamed(from.path, entry.path); else gone(from.path) })
  useKeysHere(root, true, (e) => {
    if (e.altKey && !e.ctrlKey && e.key === 'ArrowLeft' && trail.back) trail.back()
    else if (e.altKey && !e.ctrlKey && e.key === 'ArrowRight' && trail.on) trail.on()
    else if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'o') setGoing(true)
    // In the text, the words are undone; anywhere else, what was done with the notes.
    else if ((e.ctrlKey || e.metaKey) && !e.altKey && !inField(e) && e.key.toLowerCase() === 'z' && !e.shiftKey) { if (!undoLast()) return }
    else if ((e.ctrlKey || e.metaKey) && !e.altKey && !inField(e) && (e.key.toLowerCase() === 'z' || e.key.toLowerCase() === 'y')) { if (!redoLast()) return }
    else return
    e.preventDefault()
  })

  const anchor = (() => { const raw = location.hash.replace(/^#/, ''); try { return decodeURIComponent(raw) } catch { return raw } })()
  const goTo = useMemo(() => (location.state as GoTo | null) ?? (anchor ? { anchor } : null), [location.state, anchor])
  const placeActs = usePlaceActs(place ?? null, () => void readPlaces())
  const drop = useDropMark((e) => { if (place) void letGoIn(e, where, '', place.name) })
  const stars = useMemo(() => starred.filter((p) => !listed || listed.notes.some((n) => n.path === p) || listed.files.includes(p)), [starred, listed])
  const boards = useMemo(() => (listed?.files ?? NONE).filter(isBoard), [listed])
  /** Notes and boards, to go to one by its name. */
  const named = useMemo((): NoteSummary[] => [...(listed?.notes ?? []), ...boards.map((p) => ({ path: p, title: calledBy(p), aliases: [], tags: [], links_out: 0, links_in: 0, words: 0, size: 0, modified: null }))], [listed, boards])
  const allFolders = useMemo(() => [...new Set([...(listed?.notes ?? []).map((n) => n.path), ...(others ? listed?.files ?? [] : boards)].flatMap(foldersTo))], [listed, others, boards])
  const opened = useSetting(`ui.vault.open.${place?.id}`, NONE)
  const lately = !graph && !path
  const tagNow = /^tag:(\S+)$/.exec(sought)?.[1] ?? null
  const menuOf = (p: string): MenuEntry[] => [
    { label: 'Open', lead: <Icon icon={FileText} size="sm" />, onSelect: () => openNote(p) },
    ...(inWindows() ? [{ label: 'Open in a new window', lead: <Icon icon={AppWindow} size="sm" />, onSelect: () => openAny(p, true) }] : []),
    { label: starred.includes(p) ? 'Take its star off' : 'Star it', lead: <Icon icon={starred.includes(p) ? StarOff : Star} size="sm" />, onSelect: () => star(p) },
    { label: 'Show it in Files', lead: <Icon icon={FolderOpen} size="sm" />, onSelect: () => navigate(fileAddress(place!.id, entryAt(p))) },
  ]
  const setShows = (more: Partial<GraphShown>) => setSetting('ui.vault.graph', { ...shows, ...more })
  const steps = <Steps back={trail.back} on={trail.on} />

  if (places && !place) return (
    <div ref={root} className="vault"><Screen name="vault" list={false}><Main app={{ icon: BookOpen, title: 'Vault' }}><div className="app-page"><div className="app-page__inner">
      <Empty icon={BookOpen} title="No vault yet" text="A vault is a folder of notes that lead to one another. Start one, or bring yours from Obsidian." action={<><Button variant="primary" onClick={() => setAdding('vault')}><Icon icon={FolderPlus} size="sm" />New vault</Button><Button variant="ghost" onClick={() => setAdding('import')}><Icon icon={FolderInput} size="sm" />Import from Obsidian</Button></>} />
    </div></div></Main></Screen>
      {adding && <AddPlace how={adding} home={home} onClose={() => setAdding(null)} onAdded={(p) => { void readPlaces(); navigate(noteUrl(p.id, '')) }} />}</div>
  )
  return (
    <DetailsSlot.Provider value={slot}>
      <div ref={root} className="vault">
        <Screen name="vault" place={graph ? '?graph' : path} start={path ? 'main' : 'list'} details={asking && path && !graph ? undefined : <div ref={setSlot} />}>
          <Side icon={BookOpen} title="Vault" actions={<Tip label="New note" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="New note" disabled={!listed} onClick={() => void newNote()}><Icon icon={FilePlus} /></Button></Tip>}
            find={<Find value={typed} onChange={setTyped} label="Search the notes" placeholder="Search" busy={Boolean(sought) && found?.q !== sought} onEnter={() => { const f = found?.list[0]; if (f) openNote(f.path, { line: f.lines[0]?.line ?? 0 }) }} />}
            foot={place && <div className="vault__foot">
              <Menu trigger={<button type="button" className="vault__which" aria-label={`${place.name}: this vault, and the others`}><Icon icon={BookOpen} size="sm" /><span className="files__name" dir="auto">{place.name}</span>{place.keep_in_step && place.in_step?.held && <Glyph name="task-needs-input" tone="caution" label="Not kept in step now" />}<Icon icon={ChevronsUpDown} size="sm" /></button>} items={[
                ...vaults.map((v): MenuEntry => ({ label: v.name, checked: v.id === place.id, onSelect: () => { setTyped(''); setGraph(false); navigate(noteUrl(v.id, '')) } })),
                { kind: 'sep' },
                { label: 'Show it in Files', lead: <Icon icon={FolderOpen} size="sm" />, onSelect: () => navigate(`/files?place=${encodeURIComponent(place.id)}&in=`) },
                ...placeActs.items.slice(1), { kind: 'sep' },
                { label: 'New vault…', lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => setAdding('vault') },
                { label: 'Import an Obsidian vault…', lead: <Icon icon={FolderInput} size="sm" />, onSelect: () => setAdding('import') },
              ]} />
            </div>}>
            {place && <InStep brief place={place} />}
            {problem ? <div className="files__said"><Signal level="caution" actions={<Button size="sm" onClick={() => { setProblem(null); relist() }}>Try again</Button>}>The notes could not be read. {problem}</Signal></div>
              : unread && !places ? <div className="files__said"><Signal level="caution" actions={<Button size="sm" onClick={() => void readPlaces()}>Try again</Button>}>The vaults could not be read. {unread}</Signal></div>
              : !place || !listed ? <Skeleton rows={9} />
              : sought ? <List label="What was found"><Results found={found?.list ?? null} problem={found?.problem} onAgain={() => { setFound(null); setAgain((n) => n + 1) }} q={sought} path={path} onOpen={(p, line) => openNote(p, { line })} menu={menuOf} /></List>
              : <List label="The vault">
                <PlaceLine icon={Clock} name="Changed lately" current={lately} onSelect={() => { setGraph(false); navigate(base) }} />
                <PlaceLine icon={CalendarDays} name="Today's note" onSelect={today} />
                <PlaceLine icon={Network} name="Graph" current={graph} onSelect={() => setGraph(true)} />
                <PlaceLine icon={CornerDownLeft} name="Go to a note" opens={false} end={<kbd className="vault__key">Ctrl O</kbd>} onSelect={() => setGoing(true)} />
                {stars.length > 0 && <Group label="Starred" fold="vault.starred">{stars.map((p) => <PlaceLine key={p} icon={Star} name={calledBy(p)} current={!graph && p === path} onSelect={() => openNote(p)} menu={menuOf(p)} />)}</Group>}
                <Group label="Tags" open={tagsOpen} onToggle={() => setSetting('ui.vault.tags', tagsOpen ? undefined : true)}><Tags placeId={place.id} notes={listed.notes} current={tagNow} onTag={(t) => setTyped(`tag:${t}`)} /></Group>
                <Group label="Notes" fold="vault.notes" end={listed.notes.length || undefined} menu={[
                  { label: 'New note', lead: <Icon icon={FilePlus} size="sm" />, onSelect: () => void newNote() },
                  { label: 'New note from a template…', lead: <Icon icon={LayoutTemplate} size="sm" />, onSelect: () => fromTemplate() },
                  { label: 'New canvas', lead: <Icon icon={Frame} size="sm" />, onSelect: () => void newBoard() },
                  { label: 'New folder…', lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => setFolderIn('') },
                  { kind: 'sep' },
                  { label: 'Open every folder', lead: <Icon icon={ListChevronsUpDown} size="sm" />, onSelect: () => setSetting(`ui.vault.open.${place.id}`, allFolders) },
                  { label: 'Shut every folder', lead: <Icon icon={ListChevronsDownUp} size="sm" />, disabled: !opened.length, onSelect: () => setSetting(`ui.vault.open.${place.id}`, undefined) },
                  { kind: 'sep' },
                  { label: 'By name', lead: <Icon icon={ArrowDownUp} size="sm" />, checked: order.by === 'name', onSelect: () => setSetting('ui.vault.order', undefined) },
                  { label: 'The last changed first', lead: <Icon icon={Clock} size="sm" />, checked: order.by === 'changed', onSelect: () => setSetting('ui.vault.order', { by: 'changed', down: true } satisfies Order) },
                  { label: 'Other files too', hint: 'pictures, sheets', lead: <Icon icon={FileStack} size="sm" />, checked: others, onSelect: () => setSetting('ui.vault.files', others ? undefined : true) },
                ]}>
                  <div className="files__beside" {...drop}>
                    <NotesTree place={place} notes={listed.notes} files={others ? listed.files : boards} folders={folders} order={order} path={graph ? '' : path} vault={vault} onOpen={(e) => openAny(e.path)} onRenamed={(from, to) => renamed(from, to.path)} onDeleted={gone} />
                    {!listed.notes.length && !boards.length && <p className="vault__none vault__first">No notes yet.</p>}
                  </div>
                </Group>
              </List>}
          </Side>

          {!place ? <Main><Skeleton rows={6} /></Main> : graph ? (
            <Main flush lead={steps} title="Graph" sub={size?.[0] ? `${plural(size[0], 'note')}, ${plural(size[1], 'link')}` : undefined} actions={<>
              {path && <Segmented small label="How far" value={shows.far} onChange={(far: HowFar) => setShows({ far })} options={[{ value: '1', label: 'Its links' }, { value: '2', label: 'Two away' }, { value: 'all', label: 'All' }]} />}
              <Tip label="What it shows" side="bottom"><span><Menu align="end" trigger={<Button size="sm" variant="ghost" iconOnly aria-label="What it shows"><Icon icon={SlidersHorizontal} /></Button>} items={[
                { label: 'Files', lead: <Icon icon={FileStack} size="sm" />, checked: shows.files, stays: true, onSelect: () => setShows({ files: !shows.files }) },
                { label: 'Notes not there yet', lead: <Icon icon={FileText} size="sm" />, checked: shows.missing, stays: true, onSelect: () => setShows({ missing: !shows.missing }) },
                { label: 'Tags', lead: <Icon icon={Hash} size="sm" />, checked: shows.tags, stays: true, onSelect: () => setShows({ tags: !shows.tags }) },
              ]} /></span></Tip>
            </>}>
              <Suspense fallback={<Skeleton rows={6} />}><GraphView placeId={place.id} focus={path || null} shows={path ? shows : { ...shows, far: 'all' }} onOpen={openAny} onCount={(n, l) => setSize([n, l])} /></Suspense>
            </Main>
          ) : path && isBoard(path) ? (
            <BoardView key={`${place.id}:${path}`} place={place} path={path} lead={steps} vault={vault} starred={starred.includes(path)} onStar={() => star(path)} asking={asking} onAsk={() => setAsking(!asking)}
              onOpen={(e: FolderEntry, spot) => openAny(e.path, false, spot?.anchor ? { anchor: spot.anchor } : undefined)} onRenamed={renamed} onGone={() => gone(path)} />
          ) : path ? (
            <NoteView key={`${place.id}:${path}`} place={place} path={path} notes={listed?.notes ?? []} files={listed?.files ?? []} settings={listed?.settings ?? null} goTo={goTo} lead={steps} vault={vault}
              starred={starred.includes(path)} onStar={() => star(path)} asking={asking} onAsk={() => setAsking(!asking)} onTag={(t) => setTyped(`tag:${t}`)} onRenamed={renamed} onGone={() => gone(path)} />
          ) : (
            <Main title="Changed lately" lead={steps}><Lately notes={listed?.notes ?? (problem ? [] : null)} onOpen={openNote} onNew={() => void newNote()} menu={menuOf} /></Main>
          )}
          {place && listed && (lately || graph) && <InDetails><AboutVault place={place} listed={listed} /></InDetails>}
          {asking && path && !graph && place && <AskBeside about={{ kind: 'file', place: place.id, path }} title={`About ${calledBy(path)}`} onClose={() => setAsking(false)}
            suggestions={isBoard(path) ? ['What is on this board, in two lines?', 'What is missing on it?'] : ['What is this note about, in two lines?', 'Which of my other notes belong with it?', 'What is still to be done in it?']} />}
        </Screen>
        <WorkStrip />
        {placeActs.dialogs}
        {from && !from.template && listed && <PickTemplate title="A new note from a template" folder={from.set.folder} templates={templatesIn(listed.notes, from.set.folder)} onClose={() => setFrom(null)} onPick={(n) => setFrom({ ...from, template: n })} onFirst={() => void newOne(from.set.folder, { first: FIRST, name: 'New template' })} />}
        {from?.template && <NameIt title="A new note" text={`From the template “${from.template.title}”.`} label="Its name" initial="Untitled" action="Make it" onClose={() => setFrom(null)}
          done={(name) => (/[#|^:[\]\\/]/.test(name) ? Promise.resolve('A note\'s name cannot hold # | ^ : [ ] / or \\: links would not work.') : newOne(from.folder, { template: from.template!.path, set: from.set, name: name.trim() }))} />}
        {going && listed && <Switcher notes={named} now={path} recent={recent} onOpen={(p, w) => openAny(p, w, { write: 'start' })} onMake={(name) => void makeNamed(name)} onClose={() => setGoing(false)} />}
        {adding && <AddPlace how={adding} home={home} onClose={() => setAdding(null)} onAdded={(p) => { void readPlaces(); navigate(noteUrl(p.id, '')) }} />}
        {folderIn !== null && place && <NameIt title="A new folder" text={`In ${folderIn || place.name}.`} label="Its name" initial="New folder" action="Make it" onClose={() => setFolderIn(null)}
          done={async (name) => {
            const p = joined(folderIn, name.replace(/^\/+|\/+$/g, ''))
            try { await make(where, p, 'folder') } catch (e) { return taken(e, name) }
            setFolders((all) => [...all, p])
            const way = [...foldersTo(p), p].filter((f) => !opened.includes(f))
            if (way.length) setSetting(`ui.vault.open.${place.id}`, [...opened, ...way])
            return null
          }} />}
      </div>
    </DetailsSlot.Provider>
  )
}

/** A note just made has its name chosen, to be typed over. */
function nameSoon(root: React.RefObject<HTMLElement | null>, tries = 30) {
  const at = root.current?.querySelector<HTMLInputElement>('.vault__name')
  if (at && /^Untitled/.test(at.value)) { at.focus(); at.select() } else if (tries) window.setTimeout(() => nameSoon(root, tries - 1), 60)
}

function AboutVault({ place, listed }: { place: Place; listed: Listed }) {
  const { notes, files, settings } = listed, sum = (of: (n: NoteSummary) => number) => notes.reduce((n, x) => n + of(x), 0)
  const held = place.in_step?.held
  return (
    <Fold id="vault.this" title="This vault">
      <FactList>
        <Fact name="Notes">{count(notes.length)}</Fact>
        <Fact name="Words">{count(sum((n) => n.words))}</Fact>
        <Fact name="Links">{count(sum((n) => n.links_out))}</Fact>
        <Fact name="Tags">{new Set(notes.flatMap((n) => n.tags.map((t) => t.toLowerCase()))).size}</Fact>
        <Fact name="Other files">{count(files.length)}</Fact>
        <Fact name="Size of its notes">{shortSize(sum((n) => n.size))}</Fact>
        <Fact name="On the disk" title={place.path}>{place.path.split('/').filter(Boolean).at(-1) ?? place.path}</Fact>
        {place.keep_in_step ? <Fact name="In step with" title={held ? `Not now. ${held.message}` : place.keep_in_step}>{held && <Glyph name="task-needs-input" tone="caution" label="Not now" />} {place.keep_in_step.split('/').filter(Boolean).at(-1)}</Fact> : place.obsidian ? <Fact name="Kind">Obsidian's, where it is</Fact> : null}
        {!settings.update_links && <Fact name="Links on a rename" title="Obsidian's setting: links to a note are not changed with its name">Not changed</Fact>}
      </FactList>
    </Fold>
  )
}

export function VaultPage() {
  const core = useCore()
  if (core.state !== 'ready') return (
    <Screen name="vault" list={false}><Main app={{ icon: BookOpen, title: 'Vault' }}><div className="app-page"><div className="app-page__inner"><Empty icon={BookOpen} title="The vault needs Demido running" text="Its notes are on the computer Demido runs on, and are read there." /></div></div></Main></Screen>
  )
  return (
    <Routes>
      <Route path=":place/*" element={<Vault />} />
      <Route path="*" element={<Vault />} />
    </Routes>
  )
}

export const feature: Feature = { id: 'vault', title: 'Vault', icon: BookOpen, group: 'work', order: 3, path: 'vault', Page: VaultPage }
