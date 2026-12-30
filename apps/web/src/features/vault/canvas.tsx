/* A canvas (`.canvas`, board.ts): cards on an endless board, in the Vault and in Files. Moved about with the wheel, the middle
   button or Space held; larger and smaller with Ctrl and the wheel. A card is taken hold of anywhere, made larger at its edges,
   and joined to another by a line from the dot at a side. A double press in the empty room writes a new one. All of it goes by
   keyboard too: the arrows go from card to card, with Ctrl they move one, with Shift they make it larger.

   What a card shows is data: the words of a note as they are read everywhere, a picture or a sound of this place, and of an
   address only its name, for fetching the page would tell its owner that it is looked at. */
import { memo, useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type DragEvent, type KeyboardEvent, type PointerEvent as Press, type ReactNode } from 'react'
import { ArrowLeftRight, BoxSelect, Copy, CopyPlus, ExternalLink, FilePlus, FileText, FolderOpen, Globe, Link2, Maximize, Palette, PenLine, Plus, Redo2, Spline, StickyNote, Trash2, Undo2, UnfoldVertical } from 'lucide-react'
import { areThere } from '@/data/files'
import { DRAGGED } from '@/data/places'
import { fileUrl, readText, useFolderTick, type FolderEntry } from '@/data/session-files'
import { toast } from '@/data/toasts'
import { Button, Dialog, Empty, Icon, Menu, MenuAt, Signal, Skeleton, Tip, type MenuEntry, type MenuPlace } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { count, plural } from '@/ui/format'
import { inField } from '@/ui/keys'
import { joined, nameOf, parentOf, seen, signOf } from '@/features/files/kinds'
import { besideIt } from '@/features/files/linked'
import { useSearch } from '@/features/files/listing'
import { carriedBy, putFiles, puttingOf, takesFiles } from '@/features/files/ops'
import { Reading } from '@/features/files/reading'
import { Rows, useChosen } from '@/features/files/rows'
import { Zoom } from '@/features/files/zoom'
import type { Parts, Spot } from '@/features/files/viewer'
import { around, COLOURS, colourOf, curve, even, facing, goingAlong, GRID, head, LEAST, lineOf, newId, readBoard, spot, step, touches, writeBoard, type Board, type Box, type Card, type Line, type Past, type Side } from './board'
import { useKeptFile } from './kept-file'
import { isNote, noteName } from './links'
import './canvas.css'

/* ───────── what is seen of it ───────── */

interface View { x: number; y: number; z: number; /** All of the board is seen by it. */ whole?: boolean }
const NEAREST = 4, FARTHEST = 0.05, STEP = 1.25
/** Under this, a card's words are too small to be read: only what it is called is drawn. */
const FAR = 0.3
const clamp = (z: number) => Math.min(NEAREST, Math.max(FARTHEST, z))
/** Where each board was left, for as long as the page lives. */
const left = new Map<string, View>()

/** The part of a note under one of its headings (`#A heading`), or the block that is marked so (`#^block`). */
export function partOf(text: string, subpath: string | undefined): string {
  const want = (subpath ?? '').split('#').at(-1)!.trim().toLowerCase()
  if (!want) return text
  const lines = text.split('\n')
  if (want.startsWith('^')) return lines.find((l) => l.trim().toLowerCase().endsWith(want))?.replace(/\s*\^[\w-]+\s*$/, '') ?? text
  const from = lines.findIndex((l) => /^#{1,6}\s/.test(l) && l.replace(/^#+\s*/, '').trim().toLowerCase() === want)
  if (from < 0) return text
  const deep = /^#+/.exec(lines[from]!)![0].length, rest = lines.slice(from + 1).findIndex((l) => { const m = /^(#{1,6})\s/.exec(l); return Boolean(m) && m![1]!.length <= deep })
  return lines.slice(from, rest < 0 ? undefined : from + 1 + rest).join('\n')
}

/** Where the files are that a board names: from the top of the vault it is in, which may be any folder above it. */
function useWhere(where: string, path: string, files: string[]) {
  const tick = useFolderTick(where), key = [...new Set(files)].sort().join('\u0000')
  const [got, setGot] = useState<{ of: string; at: Map<string, FolderEntry> } | null>(null)
  const of = `${where}\u0000${path}\u0000${key}`
  useEffect(() => {
    const all = key ? key.split('\u0000') : [], tops = ['', ...parentOf(path).split('/').filter(Boolean).map((_, i, a) => a.slice(0, i + 1).join('/'))]
    if (!all.length) { setGot({ of, at: new Map() }); return }
    let alive = true
    const wanted = all.flatMap((file) => tops.map((top) => ({ file, at: besideIt(joined(top, 'x'), file) }))).filter((w): w is { file: string; at: string } => w.at !== null)
    void (async () => {
      const there = new Map<string, FolderEntry>()
      const paths = [...new Set(wanted.map((w) => w.at))]
      for (let i = 0; i < paths.length; i += 500) for (const e of await areThere(where, paths.slice(i, i + 500))) there.set(e.path, e)
      const at = new Map<string, FolderEntry>()
      for (const w of wanted) if (!at.has(w.file) && there.has(w.at)) at.set(w.file, there.get(w.at)!)
      if (alive) setGot({ of, at })
    })().catch(() => { if (alive) setGot({ of, at: new Map() }) })
    return () => { alive = false }
  }, [of, tick]) // eslint-disable-line react-hooks/exhaustive-deps
  return got
}

/* ───────── what a card shows ───────── */

function NoteIn({ where, entry, subpath, find }: { where: string; entry: FolderEntry; subpath?: string; find: (target: string, from: string) => string | null }) {
  const tick = useFolderTick(where)
  const [text, setText] = useState<string | null>(null), [bad, setBad] = useState<string | null>(null)
  useEffect(() => { let alive = true; readText(where, entry.path, 0).then((t) => { if (alive) { setText(t.text); setBad(null) } }, (e: Error) => { if (alive) setBad(e.message) }); return () => { alive = false } }, [where, entry.path, tick])
  const from = useMemo(() => ({ where, find: (t: string) => find(t, entry.path) }), [where, find, entry.path])
  if (bad) return <p className="board__quiet">{bad}</p>
  if (text === null) return <Skeleton rows={3} />
  const part = partOf(text, subpath)
  return part.trim() ? <Reading text={part.slice(0, 40_000)} from={from} /> : <p className="board__quiet">Nothing is written in it yet.</p>
}

const Inside = memo(function Inside({ card, where, entry, ready, find }: { card: Card; where: string; entry: FolderEntry | null; ready: boolean; find: (target: string, from: string) => string | null }) {
  const self = useMemo(() => ({ where, find: (t: string) => find(t, '') }), [where, find])
  if (card.type === 'text') return card.text?.trim() ? <Reading text={card.text} from={self} /> : <p className="board__quiet">Empty. Enter writes in it.</p>
  if (card.type === 'link') return <div className="board__page"><Icon icon={Globe} size="lg" /><b dir="auto">{hostOf(card.url)}</b><span className="board__quiet">{card.url}</span></div>
  if (!entry) return ready ? <p className="board__quiet">{seen(nameOf(card.file ?? ''))} is not there.</p> : <Skeleton rows={2} />
  if (isNote(entry.path)) return <NoteIn where={where} entry={entry} subpath={card.subpath} find={find} />
  if (entry.shown_as === 'image' || entry.shown_as === 'svg') return <img className="board__picture" src={fileUrl(where, entry.path)} alt={seen(entry.name)} draggable={false} loading="lazy" decoding="async" />
  if (entry.shown_as === 'video') return <video className="board__picture" src={fileUrl(where, entry.path)} controls preload="metadata" />
  if (entry.shown_as === 'audio') return <audio src={fileUrl(where, entry.path)} controls preload="metadata" />
  return <div className="board__page"><Icon icon={signOf(entry)} size="xl" /><b dir="auto">{seen(entry.name)}</b></div>
})
const hostOf = (url: unknown) => { try { return new URL(String(url)).hostname.replace(/^www\./, '') } catch { return String(url ?? '') } }
const isWeb = (url: unknown): url is string => typeof url === 'string' && /^https?:\/\//i.test(url)

/** What a card is called, for a line that names it and for who does not see the board. */
export function calledOf(c: Card): string {
  const said = c.type === 'text' ? (c.text ?? '').split('\n').map((l) => l.replace(/^[#>\-*\s]+/, '').replace(/[*_`[\]]/g, '').trim()).find(Boolean) ?? 'An empty card' : c.type === 'group' ? c.label?.trim() || 'A group' : c.type === 'link' ? hostOf(c.url) : isNote(c.file ?? '') ? noteName(c.file!) : nameOf(c.file ?? '')
  return seen(said.length > 60 ? `${said.slice(0, 59)}…` : said)
}

const SIDES: Side[] = ['top', 'right', 'bottom', 'left']
const EDGES = ['n', 'e', 's', 'w', 'ne', 'se', 'sw', 'nw'] as const
type Edge = (typeof EDGES)[number]

/** A box pulled at one of its edges or corners, on the lines of the board. */
export function pulled(b: Box, edge: Edge, dx: number, dy: number): Box {
  let { x, y, width, height } = b
  if (edge.includes('e')) width = Math.max(LEAST.width, even(b.x + b.width + dx) - b.x)
  if (edge.includes('s')) height = Math.max(LEAST.height, even(b.y + b.height + dy) - b.y)
  if (edge.includes('w')) { x = Math.min(even(b.x + dx), b.x + b.width - LEAST.width); width = b.x + b.width - x }
  if (edge.includes('n')) { y = Math.min(even(b.y + dy), b.y + b.height - LEAST.height); height = b.y + b.height - y }
  return { x, y, width, height }
}

/** The nearest card in a direction, for the arrows. */
export function nextTo(cards: Card[], from: Card, way: 'left' | 'right' | 'up' | 'down'): Card | null {
  const mid = (c: Card) => [c.x + c.width / 2, c.y + c.height / 2] as const, [x, y] = mid(from)
  let best: Card | null = null, least = Infinity
  for (const c of cards) {
    if (c.id === from.id) continue
    const [cx, cy] = mid(c), dx = cx - x, dy = cy - y
    const flat = way === 'left' || way === 'right', along = flat ? (way === 'left' ? -dx : dx) : way === 'up' ? -dy : dy, aside = Math.abs(flat ? dy : dx)
    if (along <= 0) continue
    const far = along + aside * 2
    if (far < least) { least = far; best = c }
  }
  return best
}

/* ───────── the board ───────── */

type Doing =
  | { what: 'pan'; at: [number, number]; view: View }
  | { what: 'move'; at: [number, number]; ids: Set<string>; moved: boolean; /** The one that is pressed, chosen alone when nothing was moved. */ on: string; many: boolean }
  | { what: 'size'; at: [number, number]; id: string; edge: Edge }
  | { what: 'join'; from: string; side: Side }
  | { what: 'band'; at: [number, number]; had: ReadonlySet<string> }

export interface CanvasProps {
  where: string; entry: FolderEntry
  /** Opens a file that a card shows. */
  onOpen?: (e: FolderEntry, spot?: Spot) => void
  frame: (parts: Parts) => ReactNode
}

export default function Canvas({ where, entry, onOpen, frame }: CanvasProps) {
  const file = useKeptFile(where, entry.path)
  const [board, setBoard] = useState<Board | null>(null), [bad, setBad] = useState<string | null>(null)
  const [past, setPast] = useState<Past>({ back: [], on: [] })
  const now = useRef<Board | null>(null)
  useEffect(() => {
    if (!file.text) { setBoard(null); now.current = null; return }
    try { const b = readBoard(file.text.text); now.current = b; setBoard(b); setBad(null) } catch (e) { now.current = null; setBoard(null); setBad((e as Error).message) }
    setPast({ back: [], on: [] })
  }, [file.text])
  const { write } = file
  const show = useCallback((next: Board) => { now.current = next; setBoard(next); write(writeBoard(next)) }, [write])
  /** `same`: it belongs to the step before, and is undone with it. */
  const change = useCallback((next: Board, same = false) => { const was = now.current; if (!was || was === next) return; if (!same) setPast((p) => step(p, was)); show(next) }, [show])
  /** As if the last step had never been: there is nothing to undo of it, and nothing to do again. */
  const unmake = () => { const was = past.back.at(-1); if (was) { setPast({ back: past.back.slice(0, -1), on: [] }); show(was) } }
  const undo = () => { const was = past.back.at(-1), b = now.current; if (!was || !b) return false; setPast({ back: past.back.slice(0, -1), on: [...past.on, b] }); show(was); return true }
  const redo = () => { const was = past.on.at(-1), b = now.current; if (!was || !b) return false; setPast({ back: [...past.back, b], on: past.on.slice(0, -1) }); show(was); return true }

  const problem = file.problem ?? bad
  const body = problem ? <div className="files__preview"><div className="files__said"><Signal level="caution" actions={<Button size="sm" onClick={file.again}>Try again</Button>}>{seen(entry.name)} could not be opened. {problem}</Signal></div></div>
    : !board ? <div className="files__reading"><Skeleton rows={6} /></div>
    : <Desk {...{ where, entry, board, change, unmake, undo, redo, onOpen }} canUndo={past.back.length > 0} canRedo={past.on.length > 0} onSave={() => void file.save()} />
  const cards = board?.nodes.length ?? 0
  return <>{frame({
    state: file.state, views: null, save: file.state === 'Not saved' ? () => void file.save() : null, saving: file.state === 'Saving…', editable: Boolean(board), menu: [], size: entry.size, modified: entry.modified,
    facts: board ? [['Cards', count(cards)], ['Lines', count(board.edges.length)]] : [],
    notice: file.changed ? <div className="files__notice"><Signal level="caution" actions={<><Button size="sm" onClick={file.takeDisk}>Take what is on disk</Button><Button size="sm" variant="ghost" onClick={() => void file.save(true)}>Keep mine, over it</Button></>}>This board was changed on disk while you were changing it here. Choose which to keep.</Signal></div>
      : file.refused ? <div className="files__notice"><Signal level="caution" actions={<Button size="sm" onClick={() => void file.save()}>Try again</Button>}>The board was not saved. {file.refused}</Signal></div> : null,
    body,
  })}</>
}

const NONE: ReadonlySet<string> = new Set()
const WAYS: Record<string, 'left' | 'right' | 'up' | 'down' | undefined> = { ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down' }
const FEW = 40

function Desk({ where, entry, board, change, unmake, undo, redo, canUndo, canRedo, onOpen, onSave }: {
  where: string; entry: FolderEntry; board: Board; change: (b: Board, same?: boolean) => void; unmake: () => void; undo: () => boolean; redo: () => boolean; canUndo: boolean; canRedo: boolean; onOpen?: CanvasProps['onOpen']; onSave: () => void
}) {
  const id = useId(), box = useRef<HTMLDivElement>(null)
  const kept = `${where}\u0000${entry.path}`
  const [view, setView] = useState<View>(() => left.get(kept) ?? { x: 0, y: 0, z: 1 })
  const at = useRef(view)
  at.current = view
  const look = useCallback(({ x, y, z }: View, whole = false) => { const v = { x, y, z, whole }; left.set(kept, v); setView(v) }, [kept])
  const [room, setRoom] = useState<[number, number]>([0, 0])
  const [chosen, setChosen] = useState<ReadonlySet<string>>(NONE)
  /** A line that is chosen. */
  const [line, setLine] = useState<string | null>(null)
  const [front, setFront] = useState<string | null>(null)
  const [editing, setEditing] = useState<string | null>(null)
  const [doing, setDoing] = useState<Doing | null>(null)
  /** What is moved or pulled now is drawn from here, and written once it is let go. */
  const [live, setLive] = useState<ReadonlyMap<string, Box>>(new Map())
  const [pointer, setPointer] = useState<[number, number] | null>(null)
  const [asked, setAsked] = useState<(MenuPlace & { at: [number, number] }) | null>(null)
  const [asking, setAsking] = useState<{ what: 'file' | 'link'; at: [number, number]; card?: Card } | null>(null)
  const space = useRef(false)

  const nodes = useMemo(() => (live.size ? board.nodes.map((n) => (live.has(n.id) ? { ...n, ...live.get(n.id)! } : n)) : board.nodes), [board.nodes, live])
  const cards = useMemo(() => new Map(nodes.map((n) => [n.id, n])), [nodes])
  const files = useMemo(() => board.nodes.filter((n) => n.type === 'file' && n.file).map((n) => n.file!), [board.nodes])
  const places = useWhere(where, entry.path, files)
  const find = useCallback((target: string, from: string) => places?.at.get(target)?.path ?? besideIt(from || entry.path, target), [places, entry.path])

  /* ── looking about ── */
  const fit = useCallback((all: Box[], nearest = 1, whole = true) => {
    const el = box.current, b = around(all)
    if (!el || !el.clientWidth) return
    if (!b) { look({ x: el.clientWidth / 2, y: el.clientHeight / 2, z: 1 }, whole); return }
    const gap = 56, z = clamp(Math.min(nearest, (el.clientWidth - gap * 2) / Math.max(1, b.width), (el.clientHeight - gap * 2) / Math.max(1, b.height)))
    look({ z, x: el.clientWidth / 2 - (b.x + b.width / 2) * z, y: el.clientHeight / 2 - (b.y + b.height / 2) * z }, whole)
  }, [look])
  // All of it is seen when it is opened, and goes on being seen when the window gets another size, until the person looks about.
  const all = useRef(board.nodes)
  all.current = board.nodes
  useLayoutEffect(() => {
    const el = box.current!
    const sized = () => { setRoom([el.clientWidth, el.clientHeight]); if (el.clientWidth && (!left.has(kept) || at.current.whole)) fit(all.current) }
    sized()
    const seenOf = new ResizeObserver(sized)
    seenOf.observe(el)
    return () => seenOf.disconnect()
  }, [fit, kept])
  const zoomTo = useCallback((z: number, on?: [number, number]) => {
    const el = box.current, v = at.current, next = clamp(z)
    if (!el) return
    const [px, py] = on ?? [el.clientWidth / 2, el.clientHeight / 2]
    look({ z: next, x: px - ((px - v.x) / v.z) * next, y: py - ((py - v.y) / v.z) * next })
  }, [look])
  // Not by React: only so may it keep the page from scrolling and growing.
  useEffect(() => {
    const el = box.current!
    const wheel = (e: WheelEvent) => {
      const r = el.getBoundingClientRect(), v = at.current, by = e.deltaMode === 1 ? 32 : 1
      // What is written in the card in front scrolls first, as long as it has more.
      const words = !e.ctrlKey && !e.metaKey ? (e.target as Element).closest<HTMLElement>('.board__card[data-front] .board__in') : null
      if (words && words.scrollHeight > words.clientHeight + 1 && Math.abs(e.deltaY) > Math.abs(e.deltaX) && (e.deltaY < 0 ? words.scrollTop > 0 : words.scrollTop + words.clientHeight < words.scrollHeight - 1)) return
      e.preventDefault()
      if (e.ctrlKey || e.metaKey) zoomTo(v.z * Math.exp(Math.max(-60, Math.min(60, -e.deltaY * by)) * 0.005), [e.clientX - r.left, e.clientY - r.top])
      else { const dx = e.shiftKey && !e.deltaX ? e.deltaY : e.deltaX, dy = e.shiftKey && !e.deltaX ? 0 : e.deltaY; look({ ...v, x: v.x - dx * by, y: v.y - dy * by }) }
    }
    el.addEventListener('wheel', wheel, { passive: false })
    return () => el.removeEventListener('wheel', wheel)
  }, [look, zoomTo])
  /** A point of the window, on the board. */
  const onBoard = (x: number, y: number): [number, number] => { const r = box.current!.getBoundingClientRect(), v = at.current; return [(x - r.left - v.x) / v.z, (y - r.top - v.y) / v.z] }
  const middle = (): [number, number] => { const el = box.current!, v = at.current; return [(el.clientWidth / 2 - v.x) / v.z, (el.clientHeight / 2 - v.y) / v.z] }
  /** Brought into view when it is not. */
  const reveal = (c: Box) => {
    const el = box.current, v = at.current
    if (!el) return
    const l = c.x * v.z + v.x, t = c.y * v.z + v.y, r = l + c.width * v.z, b = t + c.height * v.z, gap = 24
    const dx = l < gap || c.width * v.z > el.clientWidth ? gap - l : r > el.clientWidth - gap ? el.clientWidth - gap - r : 0, dy = t < gap || c.height * v.z > el.clientHeight ? gap - t : b > el.clientHeight - gap ? el.clientHeight - gap - b : 0
    if (dx || dy) look({ ...v, x: v.x + dx, y: v.y + dy })
  }

  /* ── changing it ── */
  const setCard = (cid: string, with_: Partial<Card>, same = false) => change({ ...board, nodes: board.nodes.map((n) => (n.id === cid ? tidy({ ...n, ...with_ }) : n)) }, same)
  /** The card that was just made and waits for its first words: both are one step. */
  const fresh = useRef<string | null>(null)
  const setEdge = (eid: string, with_: Partial<Line>) => change({ ...board, edges: board.edges.map((e) => (e.id === eid ? tidy({ ...e, ...with_ }) : e)) })
  const choose = (ids: Iterable<string>, main?: string | null) => { const all = new Set(ids); setChosen(all); setLine(null); setFront(main ?? [...all].at(-1) ?? null) }
  /** Groups lie under the cards in them: a new one goes first. */
  const add = (made: Omit<Card, 'id'>, join?: { from: string; side: Side }, edit = false) => {
    const card = { id: newId(), ...made } as Card
    change({ ...board, nodes: card.type === 'group' ? [card, ...board.nodes] : [...board.nodes, card], edges: join ? [...board.edges, { id: newId(), fromNode: join.from, fromSide: join.side, toNode: card.id, toSide: facing(card, spot(cards.get(join.from)!, join.side)) }] : board.edges })
    choose([card.id])
    if (edit) { fresh.current = card.id; setEditing(card.id) }
    else box.current?.focus({ preventScroll: true })
    return card
  }
  const write = ([x, y]: [number, number], join?: { from: string; side: Side }) => add({ type: 'text', text: '', x: even(x - 125), y: even(y - 30), width: 260, height: 60 }, join, true)
  const putFile = (e: { path: string; shown_as: string | null }, [x, y]: [number, number], n = 0) => {
    const small = e.shown_as === 'audio', width = small ? 360 : 400, height = small ? 80 : 400
    return { id: newId(), type: 'file' as const, file: e.path, x: even(x - width / 2) + n * GRID * 2, y: even(y - height / 2) + n * GRID * 2, width, height }
  }
  /** Files are on their way for a while: what is on the board by then stays. */
  const latest = useRef(board)
  latest.current = board
  const putCards = (made: Card[]) => { if (!made.length) return; change({ ...latest.current, nodes: [...latest.current.nodes, ...made] }); choose(made.map((c) => c.id)); box.current?.focus({ preventScroll: true }) }
  const drop = (ids: ReadonlySet<string>, edge: string | null) => {
    if (!ids.size && !edge) return
    change({ ...board, nodes: board.nodes.filter((n) => !ids.has(n.id)), edges: board.edges.filter((e) => e.id !== edge && !ids.has(e.fromNode) && !ids.has(e.toNode)) })
    setChosen(NONE); setLine(null); setFront(null)
  }
  const paint = (color: string | undefined) => (line ? setEdge(line, { color }) : change({ ...board, nodes: board.nodes.map((n) => (chosen.has(n.id) ? tidy({ ...n, color }) : n)) }))
  /** The same cards once more, with the lines among them. */
  const again = (from: { nodes: Card[]; edges: Line[] }, by: [number, number]) => {
    const names = new Map(from.nodes.map((n) => [n.id, newId()]))
    const made = from.nodes.map((n) => ({ ...n, id: names.get(n.id)!, x: n.x + by[0], y: n.y + by[1] })), groups = made.filter((n) => n.type === 'group')
    change({ ...board, nodes: [...groups, ...board.nodes, ...made.filter((n) => n.type !== 'group')], edges: [...board.edges, ...from.edges.filter((e) => names.has(e.fromNode) && names.has(e.toNode)).map((e) => ({ ...e, id: newId(), fromNode: names.get(e.fromNode)!, toNode: names.get(e.toNode)! }))] })
    choose(made.map((n) => n.id))
  }
  const taken = () => { const ids = goingAlong(board.nodes, chosen); return { nodes: board.nodes.filter((n) => ids.has(n.id)), edges: board.edges.filter((e) => ids.has(e.fromNode) && ids.has(e.toNode)) } }
  const group = () => { const b = around(board.nodes.filter((n) => chosen.has(n.id))); if (b) add({ type: 'group', label: '', x: b.x - GRID, y: b.y - GRID, width: b.width + GRID * 2, height: b.height + GRID * 2 }, undefined, true) }
  const join = (from: Card, to: Card) => change({ ...board, edges: [...board.edges, { id: newId(), fromNode: from.id, fromSide: facing(from, [to.x + to.width / 2, to.y + to.height / 2]), toNode: to.id, toSide: facing(to, [from.x + from.width / 2, from.y + from.height / 2]) }] })
  /** As high as what is written in it. */
  const fitWords = (c: Card) => { const el = box.current?.querySelector(`[data-card="${CSS.escape(c.id)}"] .board__in`); if (el) setCard(c.id, { height: Math.max(LEAST.height, Math.ceil((inner(el) + 4) / GRID) * GRID) }) }

  const openIt = (c: Card) => {
    if (c.type === 'text' || c.type === 'group') { setEditing(c.id); return }
    if (c.type === 'link') { if (isWeb(c.url)) window.open(c.url, '_blank', 'noopener,noreferrer'); else setAsking({ what: 'link', at: middle(), card: c }); return }
    const e = places?.at.get(c.file ?? '')
    if (e) onOpen?.(e, c.subpath ? { anchor: c.subpath.replace(/^#/, ''), at: Date.now() } : undefined)
    else toast(`${seen(nameOf(c.file ?? ''))} is not there.`)
  }

  /* ── with the pointer ── */
  const begin = (e: Press, d: Doing) => { e.preventDefault(); box.current?.setPointerCapture(e.pointerId); box.current?.focus({ preventScroll: true }); setDoing(d) }
  const down = (e: Press) => {
    if (inField(e) || doing) return
    const on = e.target as Element, p: [number, number] = [e.clientX, e.clientY]
    if (on.closest('.files__zoom, .board__tools')) return
    if (editing) setEditing(null)
    if (e.button === 1 || (e.button === 0 && space.current)) { begin(e, { what: 'pan', at: p, view: at.current }); return }
    if (e.button !== 0) return
    const card = on.closest<HTMLElement>('[data-card]')?.dataset.card, dot = on.closest<HTMLElement>('[data-dot]')?.dataset.dot as Side | undefined, edge = on.closest<HTMLElement>('[data-edge]')?.dataset.edge as Edge | undefined, drawn = on.closest<SVGElement>('[data-line]')?.dataset.line
    if (card && dot) { begin(e, { what: 'join', from: card, side: dot }); setPointer(onBoard(...p)); return }
    if (card && edge) { choose([card]); begin(e, { what: 'size', at: p, id: card, edge }); return }
    if (card) {
      // What is played, or a link in what is written, is pressed as anywhere.
      if (on.closest('video, audio, a, button')) return
      const many = e.shiftKey || e.ctrlKey || e.metaKey
      const ids = many ? new Set(chosen.has(card) ? [...chosen].filter((x) => x !== card) : [...chosen, card]) : chosen.has(card) ? new Set(chosen) : new Set([card])
      choose(ids, ids.has(card) ? card : undefined)
      begin(e, { what: 'move', at: p, ids: goingAlong(board.nodes, ids), moved: false, on: card, many })
      return
    }
    if (drawn) { setChosen(NONE); setFront(null); setLine(drawn); e.preventDefault(); box.current?.focus({ preventScroll: true }); return }
    if (e.pointerType === 'touch') { begin(e, { what: 'pan', at: p, view: at.current }); return }
    const had = e.shiftKey || e.ctrlKey || e.metaKey ? chosen : NONE
    choose(had)
    setPointer(onBoard(...p))
    begin(e, { what: 'band', at: onBoard(...p), had })
  }
  const over = (e: Press) => {
    if (!doing) return
    const v = at.current
    if (doing.what === 'pan') { look({ ...doing.view, x: doing.view.x + e.clientX - doing.at[0], y: doing.view.y + e.clientY - doing.at[1] }); return }
    if (doing.what === 'join') { setPointer(onBoard(e.clientX, e.clientY)); return }
    if (doing.what === 'band') {
      const p = onBoard(e.clientX, e.clientY), b = bandOf(doing.at, p)
      setPointer(p)
      const ids = new Set(doing.had)
      for (const n of board.nodes) if (n.type === 'group' ? n.x >= b.x && n.y >= b.y && n.x + n.width <= b.x + b.width && n.y + n.height <= b.y + b.height : touches(n, b)) ids.add(n.id)
      setChosen(ids)
      return
    }
    const dx = (e.clientX - doing.at[0]) / v.z, dy = (e.clientY - doing.at[1]) / v.z
    if (doing.what === 'size') { const n = board.nodes.find((x) => x.id === doing.id)!; setLive(new Map([[n.id, pulled(n, doing.edge, dx, dy)]])); return }
    if (!doing.moved && Math.hypot(e.clientX - doing.at[0], e.clientY - doing.at[1]) < 4) return
    if (!doing.moved) setDoing({ ...doing, moved: true })
    // All by the same steps as the one that is held, so that they keep their places to one another.
    const held = board.nodes.find((n) => n.id === doing.on)!, bx = (e.altKey ? Math.round(held.x + dx) : even(held.x + dx)) - held.x, by = (e.altKey ? Math.round(held.y + dy) : even(held.y + dy)) - held.y
    setLive(new Map(board.nodes.filter((n) => doing.ids.has(n.id)).map((n) => [n.id, { x: n.x + bx, y: n.y + by, width: n.width, height: n.height }])))
  }
  const up = (e: Press) => {
    if (!doing) return
    setDoing(null)
    setPointer(null)
    if (doing.what === 'join') {
      const p = onBoard(e.clientX, e.clientY), from = cards.get(doing.from)!
      // From a card in a group to the room around it is not to the group.
      const to = [...nodes].reverse().find((n) => n.id !== doing.from && p[0] >= n.x - 8 && p[0] <= n.x + n.width + 8 && p[1] >= n.y - 8 && p[1] <= n.y + n.height + 8 && (n.type !== 'group' || !touches(n, from)))
      if (to) change({ ...board, edges: [...board.edges, { id: newId(), fromNode: doing.from, fromSide: doing.side, toNode: to.id, toSide: facing(to, p) }] })
      else if (Math.hypot(p[0] - spot(from, doing.side)[0], p[1] - spot(from, doing.side)[1]) > 40) write(p, { from: doing.from, side: doing.side })
      return
    }
    if (live.size) { change({ ...board, nodes: board.nodes.map((n) => (live.has(n.id) ? { ...n, ...live.get(n.id)! } : n)) }); setLive(new Map()) }
    else if (doing.what === 'move' && !doing.many && chosen.size > 1) choose([doing.on])
  }
  const off = () => { setDoing(null); setPointer(null); setLive(new Map()) }
  const twice = (e: React.MouseEvent) => {
    if (inField(e) || (e.target as Element).closest('.files__zoom, .board__tools, a, button, video, audio')) return
    const card = (e.target as Element).closest<HTMLElement>('[data-card]')?.dataset.card, drawn = (e.target as Element).closest<SVGElement>('[data-line]')?.dataset.line
    if (card) openIt(cards.get(card)!)
    else if (drawn) setEditing(drawn)
    else write(onBoard(e.clientX, e.clientY))
  }

  /* ── by keyboard ── */
  const keys = (e: KeyboardEvent) => {
    if (e.key === ' ' && !inField(e)) { e.preventDefault(); space.current = true; return }
    if (inField(e) || e.defaultPrevented || (e.target as Element).closest('[role="menu"], [role="dialog"], .files__zoom, .board__tools')) return
    const mod = e.ctrlKey || e.metaKey, k = e.key.toLowerCase(), way = WAYS[e.key]
    const here = front ? cards.get(front) : undefined
    const used = () => { e.preventDefault(); e.stopPropagation() }
    if (way && e.altKey) return
    if (way) {
      used()
      const dx = way === 'left' ? -GRID : way === 'right' ? GRID : 0, dy = way === 'up' ? -GRID : way === 'down' ? GRID : 0
      if (mod && chosen.size) { const ids = goingAlong(board.nodes, chosen); change({ ...board, nodes: board.nodes.map((n) => (ids.has(n.id) ? { ...n, x: n.x + dx, y: n.y + dy } : n)) }) }
      else if (e.shiftKey && here) setCard(here.id, { width: Math.max(LEAST.width, here.width + dx), height: Math.max(LEAST.height, here.height + dy) })
      else if (!mod && !e.shiftKey) { const next = here ? nextTo(nodes, here, way) : nodes[0]; if (next) { choose([next.id]); reveal(next) } }
    } else if (e.key === 'Home' || e.key === 'End') { used(); const next = e.key === 'Home' ? nodes[0] : nodes.at(-1); if (next) { choose([next.id]); reveal(next) } }
    else if (e.key === 'Enter' && !mod && !e.altKey) { if (line) { used(); setEditing(line) } else if (here) { used(); openIt(here) } }
    else if ((e.key === 'Delete' || e.key === 'Backspace') && (chosen.size || line)) { used(); drop(chosen, line) }
    else if (e.key === 'Backspace') used()
    else if (e.key === 'Escape' && doing) { used(); off() }
    else if (e.key === 'Escape' && (chosen.size || line)) { used(); choose([]) }
    else if (mod && !e.altKey && k === 'a') { used(); choose(e.shiftKey ? [] : nodes.map((n) => n.id)) }
    else if (mod && !e.altKey && k === 'z') { used(); if (!(e.shiftKey ? redo() : undo())) toast(e.shiftKey ? 'Nothing to do again.' : 'Nothing to undo.') }
    else if (mod && !e.altKey && k === 'y') { used(); if (!redo()) toast('Nothing to do again.') }
    else if (mod && !e.altKey && !e.shiftKey && k === 'd' && chosen.size) { used(); again(taken(), [GRID * 2, GRID * 2]) }
    else if (mod && !e.altKey && !e.shiftKey && k === 'g' && chosen.size) { used(); group() }
    else if (mod && !e.altKey && !e.shiftKey && k === 's') { used(); onSave() }
    else if (!mod && !e.altKey && (e.key === '+' || e.key === '=')) { used(); zoomTo(view.z * STEP) }
    else if (!mod && !e.altKey && e.key === '-') { used(); zoomTo(view.z / STEP) }
    else if (!mod && !e.altKey && e.key === '0') { used(); fit(nodes) }
    else if (!mod && !e.altKey && k === 'n') { used(); write(here ? [here.x + here.width / 2, here.y + here.height + 100] : middle()) }
    else if (e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) {
      used()
      const r = box.current!.getBoundingClientRect(), on = here && [r.left + here.x * view.z + view.x + 24, r.top + here.y * view.z + view.y + 24]
      setAsked({ x: on ? on[0]! : r.left + r.width / 2, y: on ? on[1]! : r.top + r.height / 2, keyed: true, at: middle() })
    }
  }

  /* ── put there from elsewhere ── */
  const letGo = async (e: DragEvent) => {
    e.preventDefault()
    e.stopPropagation()
    const p = onBoard(e.clientX, e.clientY)
    if ([...e.dataTransfer.types].includes(DRAGGED)) {
      const all = carriedBy(e).filter((t) => t.kind === 'file'), ours = all.filter((t) => t.where === where)
      if (ours.length < all.length) toast('A board shows files of its own place. Copy that one here first.')
      putCards(ours.map((t, n) => putFile(t, p, n)))
      return
    }
    // Files of the computer are put beside the board, and shown on it.
    const folder = parentOf(entry.path), files = await puttingOf(e.dataTransfer)
    await putFiles(files, where, folder, folder ? nameOf(folder) : 'the folder of the board')
    const there = await areThere(where, files.filter((f) => f.file).map((f) => joined(folder, f.path))).catch(() => [])
    putCards(there.map((t, n) => putFile(t, p, n)))
  }
  const copied = (e: React.ClipboardEvent, cut: boolean) => {
    if (inField(e) || !chosen.size) return
    const what = taken()
    e.preventDefault()
    e.stopPropagation()
    // As text: another board reads it, and so does Obsidian.
    e.clipboardData.setData('text/plain', JSON.stringify(what))
    if (cut) drop(new Set(what.nodes.map((n) => n.id)), null)
  }
  const pasted = (e: React.ClipboardEvent) => {
    if (inField(e)) return
    const text = e.clipboardData.getData('text/plain').trim(), files = [...e.clipboardData.files]
    if (!text && !files.length) return
    e.preventDefault()
    e.stopPropagation()
    const p = middle()
    if (files.length) { void puttingOf(e.clipboardData).then(async (put) => { const folder = parentOf(entry.path); await putFiles(put, where, folder, folder ? nameOf(folder) : 'the folder of the board'); putCards((await areThere(where, put.map((f) => joined(folder, f.path))).catch(() => [])).map((t, n) => putFile(t, p, n))) }); return }
    if (/^\{\s*"nodes"/.test(text)) {
      try { const b = readBoard(text), all = around(b.nodes); if (all) { again(b, [even(p[0] - all.x - all.width / 2), even(p[1] - all.y - all.height / 2)]); return } } catch { /* it is text like any other */ }
    }
    if (isWeb(text) && !/\s/.test(text)) putCards([{ id: newId(), type: 'link', url: text, x: even(p[0] - 200), y: even(p[1] - 60), width: 400, height: 120 }])
    else putCards([{ id: newId(), type: 'text', text, x: even(p[0] - 150), y: even(p[1] - 60), width: 300, height: Math.min(600, Math.max(60, even(40 + text.split('\n').length * 24 + text.length / 2))) }])
  }

  /* ── its menus ── */
  const colours: MenuEntry = { kind: 'more', label: 'Colour', lead: <Icon icon={Palette} size="sm" />, items: (() => {
    const has = line ? board.edges.find((e) => e.id === line)?.color : front ? cards.get(front)?.color : undefined
    return [{ label: 'None', checked: !has, onSelect: () => paint(undefined) }, ...COLOURS.map(([c, name]): MenuEntry => ({ label: name, lead: <span className="board__dot" style={{ background: colourOf(c) }} />, checked: has === c, onSelect: () => paint(c) }))]
  })() }
  const makes = (p: [number, number]): MenuEntry[] => [
    { label: 'Card', hint: 'N, or a double press', lead: <Icon icon={StickyNote} size="sm" />, onSelect: () => window.setTimeout(() => write(p)) },
    { label: 'Note or file…', lead: <Icon icon={FilePlus} size="sm" />, onSelect: () => setAsking({ what: 'file', at: p }) },
    { label: 'Web address…', lead: <Icon icon={Globe} size="sm" />, onSelect: () => setAsking({ what: 'link', at: p }) },
    { label: 'Group', lead: <Icon icon={BoxSelect} size="sm" />, onSelect: () => window.setTimeout(() => add({ type: 'group', label: '', x: even(p[0] - 300), y: even(p[1] - 200), width: 600, height: 400 }, undefined, true)) },
  ]
  const menuNow = (p: [number, number]): MenuEntry[] => {
    if (line) {
      const e = board.edges.find((x) => x.id === line)
      if (!e) return []
      const arrow = (end: 'fromEnd' | 'toEnd') => (e[end] ?? (end === 'toEnd' ? 'arrow' : 'none')) === 'arrow'
      return [
        { label: e.label ? 'Change its words' : 'Write on it', hint: 'Enter', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => window.setTimeout(() => setEditing(line)) },
        colours,
        { label: 'Arrow at its end', checked: arrow('toEnd'), onSelect: () => setEdge(line, { toEnd: arrow('toEnd') ? 'none' : undefined }) },
        { label: 'Arrow at its start', checked: arrow('fromEnd'), onSelect: () => setEdge(line, { fromEnd: arrow('fromEnd') ? undefined : 'arrow' }) },
        { label: 'Turn it round', lead: <Icon icon={ArrowLeftRight} size="sm" />, onSelect: () => setEdge(line, { fromNode: e.toNode, fromSide: e.toSide, toNode: e.fromNode, toSide: e.fromSide }) },
        { kind: 'sep' },
        { label: 'Delete the line', hint: 'Del', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => drop(NONE, line) },
      ]
    }
    const one = chosen.size === 1 ? cards.get([...chosen][0]!) : undefined
    if (!chosen.size) return [...makes(p), { kind: 'sep' }, { label: 'See all of it', hint: '0', lead: <Icon icon={Maximize} size="sm" />, onSelect: () => fit(nodes) }, { label: 'Choose all', hint: 'Ctrl+A', disabled: !nodes.length, onSelect: () => choose(nodes.map((n) => n.id)) }]
    const others = one ? nodes.filter((n) => n.id !== one.id) : []
    return [
      ...(one ? [{ label: one.type === 'text' ? 'Write in it' : one.type === 'group' ? 'Its name' : 'Open', hint: 'Enter', lead: <Icon icon={one.type === 'text' || one.type === 'group' ? PenLine : one.type === 'link' ? ExternalLink : FileText} size="sm" />, onSelect: () => window.setTimeout(() => openIt(one)) } satisfies MenuEntry] : [{ kind: 'label', label: plural(chosen.size, 'card') } satisfies MenuEntry]),
      ...(one?.type === 'link' ? [{ label: 'Change the address…', lead: <Icon icon={Link2} size="sm" />, onSelect: () => setAsking({ what: 'link', at: p, card: one }) }, { label: 'Copy the address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(one.url ?? '') }] : []),
      ...(one?.type === 'file' ? [{ label: 'Show another file…', lead: <Icon icon={FolderOpen} size="sm" />, onSelect: () => setAsking({ what: 'file', at: p, card: one }) }] : []),
      ...(one?.type === 'text' || (one?.type === 'file' && isNote(one.file ?? '')) ? [{ label: 'As high as its words', lead: <Icon icon={UnfoldVertical} size="sm" />, onSelect: () => fitWords(one) }] : []),
      colours,
      ...(one && others.length ? [{ kind: 'more', label: 'Draw a line to', lead: <Icon icon={Spline} size="sm" />, items: others.slice(0, FEW).map((n) => ({ label: calledOf(n), onSelect: () => join(one, n) })) } satisfies MenuEntry] : []),
      { label: 'Put a group around', hint: 'Ctrl+G', lead: <Icon icon={BoxSelect} size="sm" />, onSelect: () => window.setTimeout(group) },
      { label: 'Go to it', lead: <Icon icon={Maximize} size="sm" />, onSelect: () => fit(nodes.filter((n) => chosen.has(n.id)), 1.5, false) },
      { kind: 'sep' },
      { label: 'Once more', hint: 'Ctrl+D', lead: <Icon icon={CopyPlus} size="sm" />, onSelect: () => again(taken(), [GRID * 2, GRID * 2]) },
      { label: chosen.size > 1 ? `Delete ${plural(chosen.size, 'card')}` : 'Delete', hint: 'Del', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => drop(chosen, null) },
    ]
  }

  /* ── drawn ── */
  const margin = 200 / view.z
  const shown: Box = { x: -view.x / view.z - margin, y: -view.y / view.z - margin, width: room[0] / view.z + margin * 2, height: room[1] / view.z + margin * 2 }
  const drawn = nodes.filter((n) => touches(n, shown) || chosen.has(n.id))
  const lines = useMemo(() => board.edges.map((e) => ({ e, l: lineOf(e, cards) })).filter((x): x is { e: Line; l: NonNullable<typeof x.l> } => x.l !== null), [board.edges, cards])
  const band = doing?.what === 'band' && pointer ? bandOf(doing.at, pointer) : null
  const joining = doing?.what === 'join' && pointer ? (() => { const from = cards.get(doing.from)!, s = spot(from, doing.side); return curve(s, doing.side, pointer, facing({ x: pointer[0] - 1, y: pointer[1] - 1, width: 2, height: 2 }, s)) })() : null
  const wide = Math.max(1, 2 / Math.max(view.z, 0.5))

  return (
    <div className="board" data-doing={doing?.what} data-far={view.z < FAR ? '' : undefined}>
      <div ref={box} className="board__room" tabIndex={0} role="application" aria-roledescription="board" aria-label={`${seen(entry.name)}: ${plural(nodes.length, 'card')}, ${plural(board.edges.length, 'line')}. The arrows go from card to card.`} aria-activedescendant={front && drawn.some((n) => n.id === front) ? `${id}-${front}` : undefined}
        style={{ backgroundSize: `${GRID * view.z * (view.z < 0.5 ? 4 : 1)}px ${GRID * view.z * (view.z < 0.5 ? 4 : 1)}px`, backgroundPosition: `${view.x}px ${view.y}px` }}
        onPointerDown={down} onPointerMove={over} onPointerUp={up} onPointerCancel={off} onDoubleClick={twice} onAuxClick={(e) => { if (e.button === 1) e.preventDefault() }}
        onKeyDown={keys} onKeyUp={(e) => { if (e.key === ' ') space.current = false }} onBlur={() => { space.current = false }}
        onContextMenu={(e) => {
          if (inField(e)) return
          e.preventDefault()
          const card = (e.target as Element).closest<HTMLElement>('[data-card]')?.dataset.card, edge = (e.target as Element).closest<SVGElement>('[data-line]')?.dataset.line
          if (card) { if (!chosen.has(card)) choose([card]) } else if (edge) { choose([]); setLine(edge) } else choose([])
          setAsked({ x: e.clientX, y: e.clientY, at: onBoard(e.clientX, e.clientY) })
        }}
        onDragOver={(e) => { if (takesFiles(e)) { e.preventDefault(); e.stopPropagation(); e.dataTransfer.dropEffect = [...e.dataTransfer.types].includes(DRAGGED) ? 'move' : 'copy' } }} onDrop={(e) => void letGo(e)}
        onCopy={(e) => copied(e, false)} onCut={(e) => copied(e, true)} onPaste={pasted}>
        <div className="board__plane" style={{ transform: `translate(${view.x}px, ${view.y}px) scale(${view.z})` }}>
          {drawn.filter((n) => n.type === 'group').map((n) => <CardBox key={n.id} {...{ id, card: n, where, z: view.z }} on={chosen.has(n.id)} front={front === n.id} editing={editing === n.id} entry={null} ready picture={n.background ? find(String(n.background), '') : null} find={find} onDone={(t) => { setEditing(null); box.current?.focus({ preventScroll: true }); const made = fresh.current === n.id; fresh.current = null; if (t !== null && t !== (n.label ?? '')) setCard(n.id, { label: t }, made) }} />)}
          <svg className="board__lines" aria-hidden="true">
            {lines.map(({ e, l }) => {
              const c = colourOf(e.color)
              return (
                <g key={e.id} data-line={e.id} data-on={line === e.id ? '' : undefined} style={c ? { color: c } : undefined}>
                  <path className="board__line-room" d={l.d} strokeWidth={Math.max(14, 14 / view.z)} />
                  <path className="board__line" d={l.d} strokeWidth={line === e.id ? wide * 1.75 : wide} />
                  {(e.toEnd ?? 'arrow') === 'arrow' && <path className="board__head" d={head(l.to, l.toOut)} />}
                  {e.fromEnd === 'arrow' && <path className="board__head" d={head(l.from, l.fromOut)} />}
                </g>
              )
            })}
            {joining && <path className="board__line" d={joining.d} strokeWidth={wide} />}
          </svg>
          {drawn.filter((n) => n.type !== 'group').map((n) => <CardBox key={n.id} {...{ id, card: n, where, z: view.z }} on={chosen.has(n.id)} front={front === n.id} editing={editing === n.id} entry={n.type === 'file' ? places?.at.get(n.file ?? '') ?? null : null} ready={Boolean(places)} find={find}
            onDone={(t, high) => { setEditing(null); box.current?.focus({ preventScroll: true }); const made = fresh.current === n.id; fresh.current = null; if (t === null) return; if (!t.trim() && !n.text) { if (made) { choose([]); unmake() } else drop(new Set([n.id]), null); return } if (t !== n.text) setCard(n.id, { text: t, height: Math.max(n.height, Math.ceil(high / GRID) * GRID) }, made) }} />)}
          {lines.map(({ e, l }) => (editing === e.id ? <LineWords key={e.id} said={e.label ?? ''} at={l.mid} onDone={(t) => { setEditing(null); box.current?.focus({ preventScroll: true }); if (t !== null && t !== (e.label ?? '')) setEdge(e.id, { label: t || undefined }) }} />
            : e.label ? <span key={e.id} className="board__label" data-line={e.id} dir="auto" style={{ left: l.mid[0], top: l.mid[1] }}>{e.label}</span> : null))}
          {band && <span className="files__band" style={{ left: band.x, top: band.y, width: band.width, height: band.height }} />}
        </div>
        {!nodes.length && !doing && <div className="board__empty"><Empty icon={StickyNote} title="An empty board" text="Press twice anywhere to write a card. Files can be dropped here." action={<Button onClick={() => write(middle())}><Icon icon={Plus} size="sm" />New card</Button>} /></div>}
      </div>
      <div className="board__tools" role="toolbar" aria-label="The board">
        <Menu trigger={<Button variant="ghost" size="sm" iconOnly aria-label="Put something on the board"><Icon icon={Plus} /></Button>} items={makes(middleOf(view, room))} />
        <Tip label="Undo (Ctrl+Z)"><Button variant="ghost" size="sm" iconOnly aria-label="Undo" disabled={!canUndo} onClick={undo}><Icon icon={Undo2} /></Button></Tip>
        <Tip label="Do it again (Ctrl+Y)"><Button variant="ghost" size="sm" iconOnly aria-label="Do it again" disabled={!canRedo} onClick={redo}><Icon icon={Redo2} /></Button></Tip>
      </div>
      <Zoom at={view.z} onStep={(way) => zoomTo(way > 0 ? view.z * STEP : view.z / STEP)} onWhole={() => fit(nodes)} whole="See all of it" />
      <MenuAt at={asked} items={asked ? menuNow(asked.at) : []} onClose={() => { setAsked(null); box.current?.focus({ preventScroll: true }) }} />
      {asking?.what === 'file' && <PickFile where={where} onClose={() => setAsking(null)} onPick={(e) => { if (asking.card) setCard(asking.card.id, { file: e.path, subpath: undefined }); else putCards([putFile(e, asking.at)]) }} />}
      {asking?.what === 'link' && <PickLink first={asking.card?.url ?? ''} onClose={() => setAsking(null)} onPick={(url) => { if (asking.card) setCard(asking.card.id, { url }); else putCards([{ id: newId(), type: 'link', url, x: even(asking.at[0] - 200), y: even(asking.at[1] - 60), width: 400, height: 120 }]) }} />}
    </div>
  )
}

const bandOf = (a: [number, number], b: [number, number]): Box => ({ x: Math.min(a[0], b[0]), y: Math.min(a[1], b[1]), width: Math.abs(a[0] - b[0]), height: Math.abs(a[1] - b[1]) })
const middleOf = (v: View, [w, h]: [number, number]): [number, number] => [(w / 2 - v.x) / v.z, (h / 2 - v.y) / v.z]
/** What is not there is not written: `"color":null` means nothing to another program. */
const tidy = <T extends object>(o: T): T => Object.fromEntries(Object.entries(o).filter(([, v]) => v !== undefined)) as T
/** How high what is in an element is, whatever its own height. */
const inner = (el: Element) => { const last = [...el.children].at(-1) as HTMLElement | undefined, s = getComputedStyle(el); return last ? last.offsetTop + last.offsetHeight + parseFloat(s.paddingBottom || '0') : 0 }

/** One card: what it shows, its edges to pull at and its dots to draw a line from. */
const CardBox = memo(function CardBox({ id, card, where, z, on, front, editing, entry, ready, picture, find, onDone }: {
  id: string; card: Card; where: string; z: number; on: boolean; front: boolean; editing: boolean; entry: FolderEntry | null; ready: boolean; picture?: string | null
  find: (target: string, from: string) => string | null; onDone: (text: string | null, high: number) => void
}) {
  const colour = colourOf(card.color), group = card.type === 'group', far = z < FAR
  const style = { left: card.x, top: card.y, width: card.width, height: card.height, '--card': colour, '--z': z } as React.CSSProperties
  const name = card.type === 'file' ? `${isNote(card.file ?? '') ? noteName(card.file!) : nameOf(card.file ?? '')}${card.subpath ? ` › ${card.subpath.replace(/^#/, '')}` : ''}` : card.type === 'group' ? card.label ?? '' : ''
  return (
    <div id={`${id}-${card.id}`} data-card={card.id} className={group ? 'board__group' : 'board__card'} role="group" aria-label={`${calledOf(card)}${on ? ', chosen' : ''}`} data-on={on ? '' : undefined} data-front={front ? '' : undefined} data-coloured={colour ? '' : undefined} data-kind={card.type}
      style={group && picture ? { ...style, backgroundImage: `url(${JSON.stringify(fileUrl(where, picture))})` } : style}>
      {group && editing ? <NameIn first={card.label ?? ''} label="The group's name" onDone={(t) => onDone(t, 0)} /> : name && <span className="board__name" dir="auto">{seen(name)}</span>}
      {!group && (editing ? <WordsIn first={card.text ?? ''} onDone={onDone} /> : <div className="board__in">{far ? <span className="board__far" dir="auto">{calledOf(card)}</span> : <Inside card={card} where={where} entry={entry} ready={ready} find={find} />}</div>)}
      {!editing && EDGES.map((edge) => <span key={edge} data-edge={edge} className="board__edge" />)}
      {!editing && SIDES.map((side) => <span key={side} data-dot={side} className="board__join" />)}
    </div>
  )
})

/** The words of a card, written where they stand. Escape and a press elsewhere keep them, as everywhere in a note. */
function WordsIn({ first, onDone }: { first: string; onDone: (text: string | null, high: number) => void }) {
  const [text, setText] = useState(first), box = useRef<HTMLTextAreaElement>(null), over = useRef(false)
  useEffect(() => { const el = box.current; el?.focus({ preventScroll: true }); el?.setSelectionRange(el.value.length, el.value.length) }, [])
  // The card grows with what is written on it, and is as it was again when nothing comes of it.
  useLayoutEffect(() => {
    const el = box.current, card = el?.parentElement
    if (!el || !card) return
    const was = card.style.height
    el.style.height = '0'
    const high = Math.ceil((el.scrollHeight + 4) / GRID) * GRID
    el.style.height = ''
    if (high > parseFloat(was)) card.style.height = `${high}px`
    return () => { card.style.height = was }
  }, [text])
  const end = () => { if (over.current) return; over.current = true; const el = box.current; if (el) el.style.height = '0'; onDone(text, el ? el.scrollHeight + 4 : 0) }
  // The page goes: what is written is kept with the board first (data/drafts.ts writes it down then).
  const ends = useRef(end)
  ends.current = end
  useEffect(() => { const go = () => ends.current(); window.addEventListener('pagehide', go, true); return () => window.removeEventListener('pagehide', go, true) }, [])
  return <textarea ref={box} className="board__words" aria-label="What is written on the card" value={text} dir="auto" spellCheck={false} onChange={(e) => setText(e.target.value)} onBlur={end}
    onKeyDown={(e) => { if (e.nativeEvent.isComposing) return; if (e.key === 'Escape' || (e.key === 'Enter' && (e.ctrlKey || e.metaKey))) { e.preventDefault(); e.stopPropagation(); end() } }} />
}
function NameIn({ first, label, onDone }: { first: string; label: string; onDone: (text: string | null) => void }) {
  const [text, setText] = useState(first), over = useRef(false), box = useRef<HTMLInputElement>(null)
  useEffect(() => { box.current?.focus({ preventScroll: true }); box.current?.select() }, [])
  const end = (t: string | null) => { if (over.current) return; over.current = true; onDone(t) }
  return <input ref={box} className="d-input board__name-in" aria-label={label} value={text} dir="auto" spellCheck={false} autoComplete="off" onChange={(e) => setText(e.target.value)} onBlur={() => end(text.trim())}
    onKeyDown={(e) => { if (e.nativeEvent.isComposing) return; if (e.key === 'Enter') { e.preventDefault(); e.stopPropagation(); end(text.trim()) } else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); end(null) } }} />
}
const LineWords = ({ said, at, onDone }: { said: string; at: [number, number]; onDone: (text: string | null) => void }) => <span className="board__label-in" style={{ left: at[0], top: at[1] }}><NameIn first={said} label="What is written on the line" onDone={onDone} /></span>

/* ───────── what is asked ───────── */

/** A file of this place, by its name. */
export function PickFile({ where, onPick, onClose, title = 'A note or a file' }: { where: string; onPick: (e: FolderEntry) => void; onClose: () => void; title?: string }) {
  const [q, setQ] = useState(''), box = useRef<HTMLDivElement>(null)
  const found = useSearch(where, '', q, false, false), rows = useMemo(() => (found.rows ?? []).filter((r) => !r.folder), [found.rows])
  const chosen = useChosen(useMemo(() => rows.map((r) => r.key), [rows]))
  const take = (e: FolderEntry) => { onPick(e); onClose() }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title}>
      <div className="vault__go">
        <input className="d-input" autoFocus aria-label="Its name" placeholder="Its name, or a part of it" value={q} spellCheck={false} autoComplete="off" onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => { if (e.nativeEvent.isComposing) return; if (e.key === 'Enter' && rows[0]) { e.preventDefault(); take(rows[0].entry) } else if (e.key === 'ArrowDown') { e.preventDefault(); box.current?.querySelector<HTMLElement>('[role="tree"], [role="listbox"]')?.focus() } }} />
        <div ref={box} className="vault__go-list">
          <Rows rows={rows} label="What was found" chosen={chosen} quick flat onPress={(r) => take(r.entry)} onOpen={(r) => take(r.entry)} empty={<p className="app-empty">{!q.trim() ? 'Write a part of its name.' : found.busy ? 'Looking…' : 'Nothing by that name.'}</p>}
            draw={(r) => <><span className="files__sign"><Icon icon={signOf(r.entry)} size="sm" /></span><span className="files__name" dir="auto">{seen(r.name)}</span>{r.inside && <span className="files__inside" dir="auto">{seen(r.inside)}</span>}</>} />
        </div>
      </div>
    </Dialog>
  )
}
function PickLink({ first, onPick, onClose }: { first: string; onPick: (url: string) => void; onClose: () => void }) {
  const [url, setUrl] = useState(first), [bad, setBad] = useState(false)
  const go = () => {
    const t = url.trim(), whole = /^[a-z][a-z\d+.-]*:/i.test(t) ? t : `https://${t}`
    if (!isWeb(whole) || !URL.canParse(whole)) { setBad(true); return }
    onPick(whole)
    onClose()
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="A web address" text="The card shows the address. The page itself is opened in the browser." actions={<><Button variant="ghost" onClick={onClose}>Cancel</Button><Button variant="primary" onClick={go}>{first ? 'Change it' : 'Put it there'}</Button></>}>
      <input className="d-input" autoFocus aria-label="The address" aria-invalid={bad || undefined} placeholder="https://" value={url} spellCheck={false} autoComplete="off" inputMode="url" onChange={(e) => { setUrl(e.target.value); setBad(false) }} onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) { e.preventDefault(); go() } }} />
      {bad && <p className="d-type-caption d-text-secondary" role="alert">That is no address of a page.</p>}
    </Dialog>
  )
}
