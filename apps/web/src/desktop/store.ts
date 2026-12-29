/* The desktop (research note 44, wave A): every screen is an app that opens in a window of its own. A window is moved,
   resized from every edge, snapped to halves and quarters, maximized, minimized to the dock, pinned (kept above the
   others and held where it is), and closed. The layout is kept, so the desktop comes back as it was. */
import type { ComponentType, ReactNode } from 'react'
import { create } from 'zustand'
import { allFeatures, type Feature } from '@/app/registry'
import { coreGet, coreSend } from '@/data/core'
import { setting } from '@/data/settings'

export type Snap = 'left' | 'right' | 'top-left' | 'top-right' | 'bottom-left' | 'bottom-right' | 'max'
export interface Rect { x: number; y: number; w: number; h: number }

export interface Win extends Rect {
  id: string
  /** The app it shows: a feature's id. */
  app: string
  /** Where inside the app, as its own route: "/sessions/abc". */
  path: string
  minimized: boolean
  /** Maximized, or snapped to a half or a quarter of the desktop; `restore` is its place before. */
  snap: Snap | null
  restore: Rect | null
  /** Its place and size as they were left, while the desktop is too small for them: it goes back there once there is room. */
  want?: Rect | null
  /** Kept above the windows that are not, and held where it is: not moved, resized or snapped by mistake. */
  pinned: boolean
  /** Its place in the stack: higher is in front. */
  z: number
  /** Out of Demido, as a window of the system, at this place on the screens (DECISIONS I4). */
  out: { left: number; top: number; width: number; height: number } | null
  /** No app's screen, but something shown from one (DECISIONS I45): what it is, and the dock's entry it was opened from. */
  view?: { kind: ViewKind; of: string }
}

/** What can have a window of its own without being an app. */
export type ViewKind = 'demido' | 'picture' | 'file' | 'chart' | 'text' | 'story' | 'call'
/** What is in such a window. `tools`: its own buttons, in the window's bar. `onClose`: it has a say as it is closed;
    'stay' only puts it down (a call goes on). `at`: where the first of its kind opens. */
export interface View { kind: ViewKind; title: string; icon: ComponentType; body: ReactNode; tools?: ReactNode; onClose?: () => 'stay' | void; at?: At }
type At = (size: { w: number; h: number }) => { x: number; y: number }
/** The talk with Demido: a window beside those it is about, so it is not among those put side by side. */
export const isTalk = (w: Win) => w.view?.kind === 'demido'
/** What each of them shows, by the window's id: drawn from what is open now, so it is not kept over a restart. */
export const useViews = create<Record<string, View | undefined>>(() => ({}))

/** A place and size as the person left them. `max`: the window was maximized over it. */
type Left = Rect & { max: boolean }

interface Desk {
  wins: Win[]
  /** The desktop's own size, where the windows go: set by the desktop as it is laid out. */
  area: { w: number; h: number }
  /** Read from where it is kept: until then, nothing is saved over it. */
  ready: boolean
  /** Where the person last put a window of each kind, and how large: the next one of that kind opens so. */
  kinds: Record<string, Left>
}

export const useDesk = create<Desk>(() => ({ wins: [], area: { w: 1280, h: 800 }, ready: false, kinds: {} }))
const set = useDesk.setState
const get = useDesk.getState

/** The smallest a window is made. */
export const MIN = { w: 360, h: 240 }
/** The gap between islands, from the theme in use (DECISIONS I7): the desktop's edge, and between windows snapped side
    by side. */
let GAP = 8
export const gap = () => GAP
/** The theme's gap: snapped windows take their places again with it. */
export function setGap(n: number) {
  if (n === GAP) return
  GAP = n
  set({ wins: get().wins.map((w) => (w.snap ? { ...w, ...snapRect(w.snap) } : w)) })
}

const feature = (id: string) => allFeatures().find((f) => f.id === id)
/** The app a route belongs to: the feature whose path it starts with. */
export function appOf(path: string): Feature | undefined {
  const first = path.replace(/^\/+/, '').split(/[/?]/)[0]
  return allFeatures().find((f) => f.path === first)
}
/** Which app of a feature a route is in, where one has several (WhatsApp, Telegram and Discord are each an app of Messages):
    each has a window of its own. */
const partOf = (path: string) => appOf(path)?.nav?.find((n) => path === `/${n.path}` || path.startsWith(`/${n.path}/`) || path.startsWith(`/${n.path}?`))?.path
/** Whether two routes are of the same app: one that names none of a feature's apps is of any. */
export function sameApp(a: string, b: string): boolean {
  const one = partOf(a), other = partOf(b)
  return appOf(a)?.id === appOf(b)?.id && (!one || !other || one === other)
}
/** Apps that open in one window only; asking for one again brings that window to the front. Sessions may have many. */
export const MANY = new Set(['sessions', 'apps'])

const top = () => Math.max(0, ...get().wins.map((w) => w.z))
const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v))

/** What a window is, for its size and place: an app (each chat service is one), or what is shown from an app. */
const kindOf = (w: Pick<Win, 'app' | 'path' | 'view'>) => (w.view ? `view/${w.view.kind}` : (partOf(w.path) ?? w.app))
/** The person put a window here: the next of its kind opens at this size and place. */
function remember(winId: string) {
  const w = get().wins.find((x) => x.id === winId), at = w && (w.snap ? w.restore : w)
  if (w && at) set({ kinds: { ...get().kinds, [kindOf(w)]: { x: at.x, y: at.y, w: at.w, h: at.h, max: w.snap === 'max' } } })
}

const STEP = 32
/** Never exactly over another window: a step further for each one that is there, from the edge again where the desktop ends. */
function clear(r: Rect): { x: number; y: number } {
  const { area, wins } = get()
  const up = wins.filter((w) => !w.minimized && !w.out && w.snap !== 'max')
  let { x, y } = r
  for (let n = 0; n < up.length + 8 && up.some((w) => Math.abs(w.x - x) < STEP / 2 && Math.abs(w.y - y) < STEP / 2); n++) {
    x = x + STEP + r.w > area.w ? GAP : x + STEP
    y = y + STEP + r.h > area.h ? GAP : y + STEP
  }
  return { x, y }
}

/** A new window of a kind, where the person left the last one, or at a sensible size and place. */
function made(win: Pick<Win, 'app' | 'path' | 'view'>, opts: { maximized?: boolean; at?: At } = {}): Win {
  const { kinds, wins, area } = get()
  const kind = kindOf(win), left = kinds[kind], size = left ? { w: left.w, h: left.h } : sizeFor(kind)
  const at = left ? { x: left.x, y: left.y } : (opts.at?.(size) ?? (kind in SIZES ? { x: Math.round((area.w - size.w) / 2), y: Math.round((area.h - size.h) / 3) } : placeFor(size)))
  const one = fitted({ ...win, id: id(), ...at, ...size, minimized: false, snap: null, restore: null, pinned: false, z: top() + 1, out: null }, ANY, area)
  const free = clear(one)
  if (free.x !== one.x || free.y !== one.y) Object.assign(one, free, { want: null })
  // Maximized as the last one was, but not over one of its kind that is there: two of them would look like one.
  if (opts.maximized || (left?.max && !wins.some((w) => !w.minimized && !w.out && kindOf(w) === kind))) Object.assign(one, snapped(one, 'max'))
  fresh.add(one.id)
  return one
}

/** Where a new window goes: a little below and to the right of the one in front, inside the desktop. */
function placeFor(size: { w: number; h: number }): { x: number; y: number } {
  const { area, wins } = get()
  const front = [...wins].filter((w) => !w.minimized && !w.out).sort((a, b) => b.z - a.z)[0]
  let x = front ? front.x + STEP : Math.round((area.w - size.w) / 2)
  let y = front ? front.y + STEP : Math.round((area.h - size.h) / 3)
  if (x + size.w > area.w - GAP || y + size.h > area.h - GAP) { x = GAP * 4; y = GAP * 4 }
  return { x: clamp(x, GAP, Math.max(GAP, area.w - size.w - GAP)), y: clamp(y, GAP, Math.max(GAP, area.h - size.h - GAP)) }
}

/** Wide enough for a screen's list beside it, at a text of 100% (Settings' has its search in it): under 52rem it hides. */
const WITH_LIST = 960

/** What needs less than an app: the talk with Demido, and what is shown from an app; at a text of 100%. */
const SIZES: Record<string, { w: number; h: number }> = {
  'view/demido': { w: 416, h: 520 }, 'view/picture': { w: 900, h: 680 }, 'view/file': { w: 840, h: 920 }, 'view/chart': { w: 980, h: 700 },
  'view/text': { w: 780, h: 620 }, 'view/story': { w: 440, h: 780 }, 'view/call': { w: 400, h: 520 },
}

/** The size a new window opens at: most of the desktop for an app, never more. */
function sizeFor(kind: string): { w: number; h: number } {
  const { area } = get()
  const text = setting('appearance.textSize', 100) / 100, own = SIZES[kind]
  if (own) return { w: Math.round(clamp(own.w * text, MIN.w, area.w - GAP * 2)), h: Math.round(clamp(own.h * text, MIN.h, area.h - GAP * 2)) }
  const list = WITH_LIST * text
  return { w: Math.round(clamp(Math.max(area.w * 0.62, list), MIN.w, area.w - GAP * 2)), h: Math.round(clamp(area.h * 0.78, MIN.h, area.h - GAP * 2)) }
}

/** Windows opened since the desktop was drawn: they come in on the spring. Those brought back from the kept layout are
    simply there. */
export const fresh = new Set<string>()

const id = () => (typeof crypto !== 'undefined' && 'randomUUID' in crypto ? crypto.randomUUID() : `w${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`)

/** What a window's place is told beside its address (the message to show, a note's line), by the window's id: heard once
    by its screen, as a router's state is, and not kept with the layout. */
export const useTold = create<Record<string, { path: string; state: unknown } | undefined>>(() => ({}))

/** What a window opens with. `at`: where, for a kind whose place the person has not chosen yet. */
interface Opts { fresh?: boolean; maximized?: boolean; at?: At }

/** Opens a route in a window. An app that opens once brings its window to the front and goes there; `fresh` always
    opens a new one. `state` is for its screen, also when the window is at that address already. Returns the window's
    id, or null when no app has that route. */
export function open(path: string, opts: Opts & { state?: unknown } = {}): string | null {
  const id = opened(path, opts)
  if (id) touched(id)
  if (id && opts.state !== undefined) useTold.setState({ [id]: { path, state: opts.state } })
  return id
}
function opened(path: string, opts: Opts): string | null {
  const app = appOf(path)
  if (!app) return null
  const wins = get().wins
  const same = wins.filter((w) => sameApp(w.path, path))
  // What an address asks for once is gone from it by now (`ui/searched.ts`): the window that was asked is at the plain one.
  const there = same.find((w) => w.path === path) ?? same.find((w) => w.path === path.split('?')[0])
  const reuse = !opts.fresh && (!MANY.has(app.id) || there) ? (there ?? same.sort((a, b) => b.z - a.z)[0]) : undefined
  // An app of many windows, asked for by its name alone: the one used last, as it is.
  const last = !opts.fresh && !reuse && path === `/${app.path}` ? same.sort((a, b) => b.z - a.z)[0] : undefined
  if (last) { focus(last.id); return last.id }
  if (reuse) {
    set({ wins: wins.map((w) => (w.id === reuse.id ? { ...w, path, minimized: false, z: top() + 1 } : w)) })
    outside.get(reuse.id)?.focus()
    return reuse.id
  }
  const win = made({ app: app.id, path }, opts)
  set({ wins: [...wins, win] })
  return win.id
}

/** A window for what is no app's screen, by what it shows: asked for again, the one that has it comes to the front. */
export function openView(kind: ViewKind, key: string, of: string, at?: At): string {
  const path = `/view/${kind}/${encodeURIComponent(key)}`
  const there = get().wins.find((w) => w.view && w.path === path)
  if (there) { focus(there.id); return there.id }
  const win = made({ app: 'view', path, view: { kind, of } }, { at })
  set({ wins: [...get().wins, win] })
  return win.id
}

const change = (winId: string, patch: Partial<Win> | ((w: Win) => Partial<Win>)) =>
  set({ wins: get().wins.map((w) => (w.id === winId ? { ...w, ...(typeof patch === 'function' ? patch(w) : patch) } : w)) })

/** The windows a model brought to the front, that the person has not touched since (DECISIONS I44). The keyboard is not
    given to one, since the person may be typing elsewhere; and what is in it does not count as read by them. */
export const useRaised = create<{ wins: string[] }>(() => ({ wins: [] }))
export const raised = (wins: string[]) => useRaised.setState({ wins })
const touched = (winId: string) => { if (useRaised.getState().wins.includes(winId)) useRaised.setState((s) => ({ wins: s.wins.filter((w) => w !== winId) })) }

/** Brings a window to the front (a pinned one stays above the rest by its own layer); one out of Demido, to the front of
    the screen. */
export function focus(winId: string) {
  touched(winId)
  outside.get(winId)?.focus()
  const w = get().wins.find((x) => x.id === winId)
  if (!w || (w.z === top() && !w.minimized)) return
  change(winId, { z: top() + 1, minimized: false })
}

/** Puts every window down, to show the desktop; again, brings back those it put down. */
let putDown: string[] = []
export function showDesktop() {
  const up = get().wins.filter((w) => !w.minimized && !w.out).map((w) => w.id)
  if (up.length) { putDown = up; set({ wins: get().wins.map((w) => (up.includes(w.id) ? { ...w, minimized: true } : w)) }); return }
  bringBack()
}
/** Which windows were put down together, for whoever puts the desktop back as it was. */
export const putDownNow = () => putDown
export const setPutDown = (wins: string[]) => { putDown = wins }
/** Brings the windows back that were put down together; with none, every one that is down. */
export function bringBack() {
  const down = get().wins.filter((w) => w.minimized && !w.out).map((w) => w.id)
  const back = putDown.some((w) => down.includes(w)) ? putDown : down
  set({ wins: get().wins.map((w) => (back.includes(w.id) ? { ...w, minimized: false } : w)) })
  putDown = []
}

export function close(winId: string) {
  if (get().wins.some((w) => w.id === winId && w.view) && useViews.getState()[winId]?.onClose?.() === 'stay') return minimize(winId)
  set({ wins: get().wins.filter((w) => w.id !== winId) })
}
export const minimize = (winId: string) => change(winId, { minimized: true })
export const setPath = (winId: string, path: string) => change(winId, (w) => (w.path === path ? {} : { path }))
export const togglePin = (winId: string) => change(winId, (w) => ({ pinned: !w.pinned, z: top() + 1 }))
/** Out of Demido at a place on the screens, or back in (`null`), where it was on the desktop and in front. */
export const setOut = (winId: string, out: Win['out']) => change(winId, out ? { out } : { out: null, minimized: false, z: top() + 1 })

/** The window's place for a snap, from the desktop's size. The desktop's own edges already have the gap around them
    (the dock's, and the window's): a snapped window meets them, as the dock does, with one gap between two windows. */
export function snapRect(where: Snap): Rect {
  const { area } = get()
  const half = { w: Math.round((area.w - GAP) / 2), h: Math.round((area.h - GAP) / 2) }
  const right = half.w + GAP
  const bottom = half.h + GAP
  switch (where) {
    case 'max': return { x: 0, y: 0, w: area.w, h: area.h }
    case 'left': return { x: 0, y: 0, w: half.w, h: area.h }
    case 'right': return { x: right, y: 0, w: area.w - right, h: area.h }
    case 'top-left': return { x: 0, y: 0, ...half }
    case 'top-right': return { x: right, y: 0, w: area.w - right, h: half.h }
    case 'bottom-left': return { x: 0, y: bottom, w: half.w, h: area.h - bottom }
    case 'bottom-right': return { x: right, y: bottom, w: area.w - right, h: area.h - bottom }
  }
}

function snapped(w: Win, where: Snap): Partial<Win> {
  return { ...snapRect(where), snap: where, restore: w.snap ? w.restore : w.want ?? { x: w.x, y: w.y, w: w.w, h: w.h }, want: null }
}

/** Snaps a window to a half, a quarter, or the whole desktop; again to the same place puts it back. */
export function snap(winId: string, where: Snap) {
  const w = get().wins.find((x) => x.id === winId)
  if (!w || w.pinned) return
  if (w.snap === where) return unsnap(winId)
  change(winId, snapped(w, where))
  remember(winId)
}

/** To a snap and in front, wherever it is now: `snap` puts one that is there already back. */
export function putAt(winId: string, where: Snap) {
  change(winId, (w) => ({ ...(w.snap === where ? {} : snapped(w, where)), minimized: false, z: top() + 1 }))
}

/** Every window that is up side by side, each where it was nearest: halves, a half and two quarters, quarters, and
    columns of two from five on. Those there is no room for are put down, the ones used longest ago first. Pinned ones
    and those out of Demido stay where they are. */
export function sideBySide() {
  const { area, wins } = get()
  const free = wins.filter((w) => !w.out && !w.pinned && !isTalk(w))
  const up = free.filter((w) => !w.minimized)
  const columns = Math.max(1, Math.floor((area.w + GAP) / (MIN.w + GAP)))
  const most = area.h >= MIN.h * 2 + GAP ? Math.max(4, Math.min(columns, 4) * 2) : 2
  const shown = [...(up.length ? up : free)].sort((a, b) => b.z - a.z).slice(0, most).sort((a, b) => a.x - b.x || a.y - b.y)
  const n = shown.length
  const four: Snap[] = n === 1 ? ['max'] : n === 2 ? ['left', 'right'] : n === 3 ? ['left', 'top-right', 'bottom-right'] : ['top-left', 'bottom-left', 'top-right', 'bottom-right']
  const wide = Math.ceil(n / 2)
  const at = (i: number): Partial<Win> => {
    if (n <= 4) return shown[i].snap === four[i] ? {} : snapped(shown[i], four[i])
    const column = Math.floor(i / 2)
    // The last column has one window when their number is odd: it takes the whole height.
    const alone = n % 2 === 1 && i === n - 1
    return { ...shareRect({ x: column / wide, y: alone ? 0 : (i % 2) / 2, w: 1 / wide, h: alone ? 1 : 0.5 }), snap: null, restore: null, want: null }
  }
  set({ wins: wins.map((w) => { const i = shown.findIndex((s) => s.id === w.id); return i >= 0 ? { ...w, ...at(i), minimized: false } : up.includes(w) ? { ...w, minimized: true } : w }) })
}

/** The windows out of Demido, as the browser has them. */
export const outside = new Map<string, Window>()

/** Back to its own place and size from a snap. */
export function unsnap(winId: string) {
  change(winId, (w) => (w.snap && w.restore ? fitted({ ...w, ...w.restore, snap: null, restore: null }, ANY, get().area) : { snap: null }))
  remember(winId)
}

export const toggleMax = (winId: string) => snap(winId, 'max')

/** A share of the desktop as a place: `x` and `w` of its width, `y` and `h` of its height, meeting its edges as a snap
    does, so that shares side by side have one gap between them. */
export function shareRect(s: { x: number; y: number; w: number; h: number }): Rect {
  const { area } = get()
  const w = area.w + GAP
  const h = area.h + GAP
  return { x: Math.round(s.x * w), y: Math.round(s.y * h), w: Math.round(Math.max(MIN.w, s.w * w - GAP)), h: Math.round(Math.max(MIN.h, s.h * h - GAP)) }
}

/** Lays the desktop out as a theme does (DECISIONS I7): each window it names is brought from where it is, or opened, to
    its snap or its share of the desktop, the last named in front. A pinned window stays where it is held, a window out
    of Demido stays out, and windows it does not name stay as they are. */
export function arrange(list: { path: string; snap?: Snap | null; share?: { x: number; y: number; w: number; h: number } | null }[]) {
  const used = new Set<string>()
  for (const a of list) {
    const app = appOf(a.path)
    if (!app) continue
    const same = get().wins.filter((w) => sameApp(w.path, a.path))
    const have = same.filter((w) => !w.out && !w.pinned && !used.has(w.id)).sort((x, y) => y.z - x.z)[0]
    if (!have && same.length && !MANY.has(app.id)) continue
    const winId = have?.id ?? open(a.path, { fresh: true })
    if (!winId) continue
    used.add(winId)
    const w = get().wins.find((x) => x.id === winId)!
    const place: Partial<Win> = a.snap ? snapped(w, a.snap) : a.share ? { ...shareRect(a.share), snap: null, restore: null, want: null } : {}
    change(winId, { ...place, minimized: false, z: top() + 1 })
  }
}

/** Moves a window to a place, kept on the desktop: at least its title bar stays in reach. */
export function moveTo(winId: string, x: number, y: number) {
  const { area } = get()
  change(winId, (w) => ({ x: Math.round(clamp(x, -w.w + 120, area.w - 120)), y: Math.round(clamp(y, 0, area.h - 40)), snap: null, restore: null, want: null }))
  remember(winId)
}

/** Sets a window's place and size at once (a resize from any edge), no smaller than the smallest. */
export function reshape(winId: string, r: Rect) {
  change(winId, { x: Math.round(r.x), y: Math.round(r.y), w: Math.round(Math.max(MIN.w, r.w)), h: Math.round(Math.max(MIN.h, r.h)), snap: null, restore: null, want: null })
  remember(winId)
}

/** Any desktop: for a place kept from one whose size is not known. */
const ANY = { w: Infinity, h: Infinity }
/** A window on a desktop whose size was another: a snapped one follows it, one that was all on the desktop stays all on it
    (moved in, then made smaller), and is where it was again once there is room. One its person left half over an edge
    only stays in reach. */
function fitted(win: Win, was: { w: number; h: number }, { w, h }: { w: number; h: number }): Win {
  if (win.snap) return { ...win, ...snapRect(win.snap) }
  const at = win.want ?? { x: win.x, y: win.y, w: win.w, h: win.h }
  const within = (a: { w: number; h: number }) => at.x >= 0 && at.y >= 0 && at.x + at.w <= a.w && at.y + at.h <= a.h
  if (within({ w, h })) return { ...win, ...at, want: null }
  if (win.want || within(was)) {
    const size = { w: Math.min(at.w, Math.max(MIN.w, w - GAP * 2)), h: Math.min(at.h, Math.max(MIN.h, h - GAP * 2)) }
    return { ...win, ...size, x: clamp(at.x, 0, Math.max(0, w - size.w - GAP)), y: clamp(at.y, 0, Math.max(0, h - size.h - GAP)), want: at }
  }
  return { ...win, x: clamp(win.x, -win.w + 120, Math.max(0, w - 120)), y: clamp(win.y, 0, Math.max(0, h - 40)), w: Math.min(win.w, Math.max(MIN.w, w)), h: Math.min(win.h, Math.max(MIN.h, h)) }
}

/** A window as it was on a desktop of that size, on this one. */
export function onThis(win: Win, was: { w: number; h: number }): Win {
  const { area } = get()
  return was.w === area.w && was.h === area.h ? win : fitted(win, was, area)
}

/** The desktop's own size changed: a smaller screen, a smaller window of Demido, a dock on another side. */
export function setArea(w: number, h: number) {
  const was = get().area
  if (was.w === w && was.h === h) return
  set({ area: { w, h } })
  set({ wins: get().wins.map((win) => fitted(win, was, { w, h })) })
}

/* ───────── kept between restarts ───────── */

/** This browser or app window, as the core tells layouts apart: each computer keeps its own desktop. */
export function device(): string {
  const key = 'demido.device'
  try {
    let d = localStorage.getItem(key)
    if (!d) { d = id(); localStorage.setItem(key, d) }
    return d
  } catch {
    return 'here'
  }
}

/** `area`: the desktop's size they were kept on, which may be another by the time they are read. */
interface Kept { version: 1; wins: Win[]; area?: { w: number; h: number }; kinds?: Record<string, Left> }
const LOCAL = 'demido.desktop'

/** Reads the layout: from the core when there is one, else from this browser. Windows of apps no longer there are left out. */
export async function load(): Promise<void> {
  let kept: Kept | null = null
  try {
    const layout = await coreGet<{ layout: Kept | null }>(`/desktop/${encodeURIComponent(device())}`)
    kept = layout.layout
  } catch {
    try { kept = JSON.parse(localStorage.getItem(LOCAL) ?? 'null') as Kept | null } catch { kept = null }
  }
  // On this desktop as it is now: its size, the theme's gap.
  const wins = (kept?.version === 1 ? kept.wins : []).filter((w) => feature(w.app) && typeof w.x === 'number').map((w) => fitted(w, kept?.area ?? get().area, get().area))
  const kinds = Object.fromEntries(Object.entries(kept?.kinds ?? {}).filter(([, k]) => [k?.x, k?.y, k?.w, k?.h].every(Number.isFinite)))
  // What was opened while they were read (the talk, by its key) stays, in front of them. What is only shown is never kept,
  // and stays too when the desktop is drawn again.
  const above = Math.max(0, ...wins.map((w) => w.z))
  const since = get().wins.filter((w) => w.view || !get().ready).map((w) => ({ ...w, z: w.z + above }))
  set({ wins: [...wins, ...since], kinds, ready: true })
}

let saving: ReturnType<typeof setTimeout> | null = null
/** Keeps the layout a moment after it last changed: in the core, and in this browser too. */
export function keepLayout() {
  useDesk.subscribe((s, before) => {
    if (!s.ready || (s.wins === before.wins && s.kinds === before.kinds)) return
    if (saving) clearTimeout(saving)
    saving = setTimeout(() => {
      const kept: Kept = { version: 1, wins: get().wins.filter((w) => !w.view), area: get().area, kinds: get().kinds }
      try { localStorage.setItem(LOCAL, JSON.stringify(kept)) } catch { /* full or off: the core keeps it */ }
      void coreSend('PUT', `/desktop/${encodeURIComponent(device())}`, { layout: kept }).catch(() => {})
    }, 400)
  })
}
