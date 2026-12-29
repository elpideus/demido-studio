/* The desktop, used by a model for the person who asked (DECISIONS I42 to I44).

   The core asks this page (`desk.asked`, by the page's own name), and waits a few seconds for what came of it. What is
   asked for is a short list of things: see what is open, put windows somewhere, change the layout or light and dark, and
   put back what an earlier one did. There is no way here to press, type or send anything in a window, and no way to
   say an address: a window is meant by a name (`names.ts`). A window that holds something unsent stays (`data/holds.ts`).

   Everything it does is shown in a short notice with Undo, and nothing it did stays when the core no longer waited for
   it: the model was told then that nothing was changed. */
import { coreSend, onCoreEvent, onMissed, PAGE } from '@/data/core'
import { heldBy, type Held } from '@/data/holds'
import { useReal } from '@/data/real-sessions'
import { setSetting, setting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { entries, entryOf, featureOf, titleOf } from './entries'
import { meant, numberOf } from './names'
import { bringBack, close, focus, isTalk, MANY, minimize, onThis, open, outside, putAt, putDownNow, raised, sameApp, setPutDown, showDesktop, sideBySide, useDesk, useViews, type Snap, type ViewKind, type Win } from './store'
import { demidoAt, LAYOUT, useLook } from './themes'

export type Place = 'left' | 'right' | 'top-left' | 'top-right' | 'bottom-left' | 'bottom-right' | 'whole' | 'front' | 'down' | 'close'
export type Do =
  | { kind: 'see' }
  | { kind: 'arrange'; windows: { name: string; place: Place }[] }
  | { kind: 'change'; layout?: string | null; look?: string | null; all?: string | null }
  | { kind: 'undo'; what: string }
interface Shown { n: number; app: string; name: string; title: string | null; session: string | null; at: string; front: boolean }
interface Came { name: string; place: Place; app: string | null; outcome: 'done' | 'not_found' | 'several' | 'stays' | 'classic'; why: Held | 'pinned' | 'out' | null }
export interface Answer { windows: Shown[]; layout: string; look: string; places: string[]; own: string[]; came: Came[]; changed: boolean }

/** In the classic view, which has no windows: how to go somewhere, and where it is. */
export interface Classic { go: (path: string) => void; at: () => string }

const LOOK = 'appearance.theme'
const sorted = () => [...useDesk.getState().wins].sort((a, b) => b.z - a.z)
const frontOf = (wins: Win[]) => wins.filter((w) => !w.minimized && !w.out).sort((a, b) => b.z - a.z)[0]
const isDark = () => { const t = setting<string>(LOOK, 'system'); return t === 'dark' || (t !== 'light' && window.matchMedia('(prefers-color-scheme: dark)').matches) }
const layoutNow = () => demidoAt(useLook.getState().theme, setting<string>(LAYOUT, 'theme'))
/** What a window's app is called on the dock; one of the person's own apps is "Apps", and its own name its title. */
const SHOWN: Record<ViewKind, string> = { demido: 'Demido', picture: 'Picture', file: 'File', chart: 'Chart', text: 'Text', story: 'Story', call: 'Call' }
const appName = (w: Win) => (w.view ? SHOWN[w.view.kind] : undefined) ?? (w.app === 'apps' ? undefined : entryOf(w, entries())?.title) ?? featureOf(w.app)?.title ?? w.app

/* ───────── what is there ───────── */

function answer(classic: Classic | undefined, came: Came[] = [], changed = false): Answer {
  const wins = classic ? [] : sorted()
  const front = frontOf(wins)
  const sessions = useReal.getState().list
  // Whose picture or which file is shown is not said to anyone (I43).
  const windows = wins.map((w): Shown => {
    const name = appName(w), title = titleOf(w, sessions)
    const session = w.app === 'sessions' ? (w.path.split(/[/?]/)[2] ?? null) : null
    return { n: numberOf(w.id), app: w.app, name, title: w.view || title === name ? null : title, session, at: w.out ? 'out' : w.minimized ? 'down' : w.snap === 'max' ? 'whole' : (w.snap ?? 'free'), front: w.id === front?.id }
  })
  const all = entries()
  const own = all.filter((e) => e.app === 'apps' && e.key !== 'apps')
  return { windows, layout: classic ? 'classic' : layoutNow(), look: isDark() ? 'dark' : 'light', places: all.filter((e) => !own.includes(e)).map((e) => e.title), own: own.map((e) => e.title), came, changed }
}

/* ───────── as it was before ───────── */

interface Was { wins: Win[]; after: Win[]; /** The desktop's size then. */ area: { w: number; h: number }; putDown: string[]; settings: { key: string; before: unknown; after: unknown }[]; undone: boolean; /** The classic view, which went elsewhere. */ back?: () => void }
/** What each one did, by what the core calls it. The last few: what was long ago is undone by hand. */
const done = new Map<string, Was>()
const KEPT = 40

/** Where a window is, as it was put there: a desktop of another size (the panel comes, Demido's own window grows) moves it
    without anyone having done so. */
const place = (w: Win) => { const at = w.want ?? w; return JSON.stringify([w.snap ?? [at.x, at.y, at.w, at.h], w.minimized]) }
/** The windows as they were, but for what the person did with them since. */
function putBack(was: Was) {
  if (was.back) return was.back()
  const now = useDesk.getState().wins, then = was.wins.map((w) => onThis(w, was.area))
  const wins = now.flatMap((w) => {
    const before = then.find((x) => x.id === w.id), after = was.after.find((x) => x.id === w.id)
    // Opened by it: closed again, unless something is in it by now.
    if (!before) return after && !heldBy(w.id) ? [] : [w]
    if (!after) return [w]
    const { x, y, w: width, h, snap, restore, want, minimized, z } = before
    return [{ ...w, ...(place(w) === place(after) ? { x, y, w: width, h, snap, restore, want, minimized } : {}), ...(w.z === after.z ? { z } : {}), ...(w.path === after.path && !heldBy(w.id) ? { path: before.path } : {}) }]
  })
  // Closed by it: open again, where they were and at what they showed, unless the person opened the app again since.
  const again = then.filter((b) => !was.after.some((a) => a.id === b.id) && !now.some((w) => w.id === b.id) && (b.view ? useViews.getState()[b.id] : MANY.has(b.app) || !now.some((w) => !w.view && sameApp(w.path, b.path))))
  useDesk.setState({ wins: [...wins, ...again] })
  setPutDown(was.putDown)
  for (const s of was.settings) if (setting(s.key, undefined) === s.after) setSetting(s.key, s.before)
}
function undo(what: string): boolean {
  const was = done.get(what)
  if (!was) return false
  // Undone from the notice already, and asked for again from the answer: it is as it was.
  if (!was.undone) { was.undone = true; putBack(was) }
  return true
}

/* ───────── doing it ───────── */

const SNAP: Partial<Record<Place, Snap>> = { left: 'left', right: 'right', 'top-left': 'top-left', 'top-right': 'top-right', 'bottom-left': 'bottom-left', 'bottom-right': 'bottom-right', whole: 'max' }

/** What keeps a window from being closed, or led elsewhere: what is in it would go. */
const holding = (w: Win): Held | null => heldBy(w.id) ?? (w.path.startsWith('/voice/talk') ? 'talk' : /^\/apps\/./.test(w.path) ? 'app' : null)

function put(name: string, to: Place, taken: Set<string>): Came {
  const came = (outcome: Came['outcome'], app: string | null = null, why: Came['why'] = null): Came => ({ name, place: to, app, outcome, why })
  const what = meant(name, taken)
  if (what === null) return came('not_found')
  if (what === 'several') return came('several')
  if (!('win' in what)) {
    // Not open: closing it or putting it down leaves nothing to do.
    if (to === 'close' || to === 'down') return came('done')
    // An app that opens once would be led there in the window it has: not from something unsent (I44).
    const kept = useDesk.getState().wins.some((w) => !w.view && w.path !== what.path && sameApp(w.path, what.path) && holding(w))
    const id = open(what.path, { fresh: kept })
    if (!id) return came('not_found')
    taken.add(id)
    // The window it had may be one that is held where it is.
    const w = useDesk.getState().wins.find((x) => x.id === id)!, app = appName(w)
    if (SNAP[to] && (w.out || w.pinned)) return came('stays', app, w.out ? 'out' : 'pinned')
    if (SNAP[to]) putAt(id, SNAP[to])
    return came('done', app)
  }
  const w = what.win, app = appName(w)
  taken.add(w.id)
  if (to === 'close') {
    const held = holding(w)
    if (held) return came('stays', app, held)
    close(w.id)
  } else if (w.out) {
    // A window of the system: where it stands is between the person and their desktop.
    if (to !== 'front') return came('stays', app, 'out')
    outside.get(w.id)?.focus()
  } else if (to === 'front') {
    focus(w.id)
  } else if (to === 'down') {
    minimize(w.id)
  } else {
    if (w.pinned) return came('stays', app, 'pinned')
    putAt(w.id, SNAP[to]!)
  }
  return came('done', app)
}

const list = (names: string[]) => { const all = [...new Set(names)]; return all.length > 3 ? `${all.slice(0, 2).join(', ')} and ${all.length - 2} more` : all.length > 1 ? `${all.slice(0, -1).join(', ')} and ${all.at(-1)}` : all[0] }
function said(what: Do, came: Came[]): string {
  if (what.kind === 'arrange') {
    const of = came.filter((c) => c.outcome === 'done' && c.app)
    const all = (place: Place) => of.every((c) => c.place === place)
    const word = all('close') ? 'closed' : all('down') ? 'put down' : all('front') || came.some((c) => c.outcome === 'classic') ? 'opened' : 'arranged'
    return `Demido ${word} ${list(of.map((c) => c.app!))}`
  }
  const { layout, look, all } = what as Extract<Do, { kind: 'change' }>
  const words = [layout && { dock: 'Demido at the side', bar: 'a bar at the bottom', panel: 'Demido in a panel' }[layout], look && { light: 'light', dark: 'dark', system: 'light or dark as this computer is' }[look], all && { 'side-by-side': 'windows side by side', down: 'windows put down', back: 'windows brought back' }[all]]
  return `Demido changed the desktop: ${words.filter(Boolean).join(', ')}`
}

function inClassic(id: string, what: Do, classic: Classic): Answer {
  if (what.kind === 'arrange') {
    const none: Came = { name: '', place: 'front', app: null, outcome: 'classic', why: null }
    const to = what.windows.map((w) => ({ w, at: w.place === 'close' || w.place === 'down' ? null : meant(w.name) })).find(({ at }) => at && typeof at === 'object')
    // The screen that is shown would go with what is typed in it.
    if (!to || heldBy(CLASSIC)) return answer(classic, [none])
    const path = (to.at as { path: string }).path
    const from = classic.at()
    classic.go(path)
    done.set(id, { wins: [], after: [], area: useDesk.getState().area, putDown: [], settings: [], undone: false, back: () => classic.go(from) })
    const one: Came = { ...to.w, app: entries().find((e) => e.path === path)?.title ?? null, outcome: 'done', why: null }
    return answer(classic, what.windows.length > 1 || to.w.place !== 'front' ? [one, none] : [one], true)
  }
  return answer(classic, [{ name: '', place: 'front', app: null, outcome: 'classic', why: null }])
}
/** What the one screen of the classic view is called where a window has an id. */
export const CLASSIC = 'classic'

/** Does what was asked, and says what came of it. `id`: what the core calls it, for undoing it. */
export function doIt(id: string, what: Do, classic?: Classic): Answer {
  if (what.kind === 'see') return answer(classic)
  if (what.kind === 'undo') return answer(classic, [], undo(what.what))
  const before = { wins: useDesk.getState().wins, area: useDesk.getState().area, putDown: putDownNow() }
  const settings: Was['settings'] = []
  const set = (key: string, none: unknown, after: unknown) => {
    const was = setting<unknown>(key, none)
    if (was === after) return
    settings.push({ key, before: was, after })
    setSetting(key, after)
  }
  let came: Came[] = []
  if (classic && (what.kind === 'arrange' || what.layout || what.all)) return inClassic(id, what, classic)
  if (what.kind === 'arrange') {
    const taken = new Set<string>()
    came = what.windows.map((w) => put(w.name, w.place, taken))
    // The talk it was asked in stays over what it moved: what it did is said there.
    const talk = before.wins.find((w) => isTalk(w) && !w.minimized && !w.out)
    if (talk && !taken.has(talk.id)) useDesk.setState((s) => ({ wins: s.wins.map((w) => (w.id === talk.id ? { ...w, z: Math.max(...s.wins.map((x) => x.z)) + 1 } : w)) }))
  } else {
    if (what.layout && what.layout !== layoutNow()) set(LAYOUT, 'theme', what.layout)
    if (what.look) set(LOOK, 'system', what.look)
    const up = before.wins.some((w) => !w.minimized && !w.out)
    if (what.all === 'side-by-side') sideBySide()
    else if (what.all === 'down' && up) showDesktop()
    else if (what.all === 'back') bringBack()
  }
  const after = useDesk.getState().wins
  const moved = after.filter((w) => { const b = before.wins.find((x) => x.id === w.id); return !b || place(b) !== place(w) || b.path !== w.path || b.z !== w.z })
  const changed = Boolean(moved.length || settings.length || after.length !== before.wins.length)
  if (changed) {
    done.set(id, { ...before, after, settings, undone: false })
    for (const old of [...done.keys()].slice(0, -KEPT)) done.delete(old)
    // What came to the front by this, also what was under a window it closed: not the person's doing.
    const front = frontOf(after)
    raised([...moved.filter((w) => !w.minimized).map((w) => w.id), ...(front && front.id !== frontOf(before.wins)?.id ? [front.id] : [])])
  }
  return answer(classic, came, changed)
}

/** The layout is read when Demido starts; what is asked before that waits for it. */
const ready = () => new Promise<void>((then) => {
  if (useDesk.getState().ready) return then()
  const stop = useDesk.subscribe((s) => { if (s.ready) { stop(); then() } })
})

async function hear(id: string, what: Do, classic?: Classic) {
  if (!classic) await ready()
  const came = doIt(id, what, classic)
  try {
    await coreSend('POST', `/desk/asked/${encodeURIComponent(id)}`, came)
  } catch {
    // Too late, or never heard: the model was told that nothing was changed, so nothing is.
    if (what.kind !== 'undo') undo(id)
    return
  }
  if (came.changed && what.kind !== 'undo') toast(said(what, came.came), { label: 'Undo', run: () => { undo(id) } }, 'task-done')
}

/* ───────── this page, as the core knows it ───────── */

const used = () => { void coreSend('PUT', '/desk/window').catch(() => {}) }
/** Often enough to know which of two pages was used last. */
const AGAIN_MS = 20_000
let last = 0
/** The person is at this page now, in it or in a window taken out of it. */
export function usedHere() {
  if (Date.now() - last < AGAIN_MS) return
  last = Date.now()
  used()
}

/** Hears what the core asks of this page's desktop, and says that the page is here. Gives back how it stops. */
export function watchAsked(classic?: Classic): () => void {
  const now = () => { last = Date.now(); used() }
  const seen = () => { if (document.visibilityState === 'visible') now() }
  // `keepalive`: the page is on its way out.
  const gone = () => { void fetch('/api/v1/desk/window', { method: 'DELETE', headers: { 'x-demido-window': PAGE }, keepalive: true }).catch(() => {}) }
  const back = (e: PageTransitionEvent) => { if (e.persisted) now() }
  now()
  const stops = [
    onCoreEvent('desk.asked', (e) => { if (e.subject === PAGE) void hear(String(e.data.id), e.data.do as Do, classic) }),
    // A core that was started again knows no page.
    onMissed(now),
  ]
  window.addEventListener('focus', now)
  document.addEventListener('visibilitychange', seen)
  document.addEventListener('pointerdown', usedHere, true)
  document.addEventListener('keydown', usedHere, true)
  window.addEventListener('pagehide', gone)
  window.addEventListener('pageshow', back)
  return () => {
    for (const stop of stops) stop()
    window.removeEventListener('focus', now)
    document.removeEventListener('visibilitychange', seen)
    document.removeEventListener('pointerdown', usedHere, true)
    document.removeEventListener('keydown', usedHere, true)
    window.removeEventListener('pagehide', gone)
    window.removeEventListener('pageshow', back)
  }
}
