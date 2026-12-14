/* The desktop (research note 44, wave A): a dock of islands at the side, and every screen in a window of its own over
   the desktop's ground. A window runs its screen under a router of its own, so a screen works in a window as it did
   on its own; a link from one screen to another opens (or brings forward) the other's window instead. */
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type PointerEvent as ReactPointerEvent } from 'react'
import { createPortal } from 'react-dom'
import { MemoryRouter, Route, Routes, useLocation, useNavigate } from 'react-router'
import { create } from 'zustand'
import { AppWindow, Maximize2, Minimize2, Minus, PanelLeft, Pin, PinOff, SquareDashedMousePointer, Undo2, X } from 'lucide-react'
import { allFeatures, GROUPS, type Feature } from '@/app/registry'
import { Fallen, Now, Toasts, useAppManners } from '@/app/App'
import { CallLayer } from '@/features/messages/calls'
import { coreSend, useCore } from '@/data/core'
import { ChangeThis, startPointing } from './change-this'
import { newSession, useReal } from '@/data/real-sessions'
import { firstModel } from '@/features/sessions/real'
import { Button, ContextMenu, Icon, LayerContext, RailSide, Signal, Tip, TooltipProvider, type MenuEntry } from '@/ui'
import logo from '@brand/logo/demido-symbol-small.svg?raw'
import { appOf, arrange, close, focus, fresh, keepLayout, load, minimize, moveTo, MIN, open, reshape, setArea, setOut, setPath, snap, snapRect, togglePin, toggleMax, unsnap, useDesk, type Rect, type Snap, type Win } from './store'
import { awayFromDock, looked, themeInto, useLook } from './themes'
import { useSetting } from '@/data/store'
import { drawn, SETTING, wallpaperStyle, useWallpapers, watchWallpapers } from '@/data/wallpaper'
import { iconOf, useApps, watchApps } from '@/data/apps'
import './desktop.css'
import { SignInBox } from '@/features/signin'

const featureOf = (id: string) => allFeatures().find((f) => f.id === id)

/** Where a window's app sits in the dock: a feature, or one of its own entries (WhatsApp, Telegram, Discord). */
interface Entry { key: string; title: string; icon: Feature['icon']; path: string; app: string; dock?: boolean }
function entries(): Entry[] {
  const own = GROUPS.flatMap((g) => allFeatures().filter((f) => f.group === g)).flatMap((f) =>
    (f.nav ?? [{ title: f.title, icon: f.icon, path: f.path }]).map((n) => ({ key: n.path, title: n.title, icon: n.icon, path: `/${(f.nav ? n.path : (f.home ?? f.path)).replace(/^\/+/, '')}`, app: f.id })),
  )
  // The apps a model made or the person added (DECISIONS I14), each with its own icon, after the Apps window.
  const apps = (useApps.getState().list ?? []).map((a) => ({ key: `apps/${a.id}`, title: a.name, icon: iconOf(a.icon), path: `/apps/${encodeURIComponent(a.id)}`, app: 'apps', dock: a.in_dock }))
  const at = own.findIndex((e) => e.app === 'apps')
  return at < 0 ? [...own, ...apps] : [...own.slice(0, at + 1), ...apps, ...own.slice(at + 1)]
}
/** The dock entry a window belongs to: the longest entry path its own path starts with. */
const entryOf = (win: Win, all: Entry[]) => all.filter((e) => e.app === win.app && (win.path === `/${e.key}` || win.path.startsWith(`/${e.key}/`) || !featureOf(e.app)?.nav)).sort((a, b) => b.key.length - a.key.length)[0]

/** A window's icon: its dock entry's (an app's own), or its feature's. */
function WinIcon({ win, feature }: { win: Win; feature: Feature }) {
  useApps((s) => s.list)
  const Own = entryOf(win, entries())?.icon ?? feature.icon
  return <Own />
}

/** What a window is called: its screen, and for a session the session's own title. */
function titleOf(win: Win, sessions: { id: string; title: string }[] | null): string {
  if (win.app === 'sessions') {
    const id = win.path.split('/')[2]
    const s = id ? sessions?.find((x) => x.id === id) : undefined
    if (s) return s.title
  }
  return entryOf(win, entries())?.title ?? featureOf(win.app)?.title ?? 'Demido'
}
function useTitle(win: Win): string {
  const sessions = useReal((s) => s.list)
  return titleOf(win, sessions)
}

/* ───────── the snap preview, while a window is dragged ───────── */
const usePreview = create<{ at: Snap | null }>(() => ({ at: null }))

/** Which snap the pointer asks for at this place of the desktop: an edge for a half, a corner for a quarter, the top
    for the whole desktop. */
function snapAt(x: number, y: number, area: { w: number; h: number }): Snap | null {
  const edge = 12
  const corner = 96
  const left = x <= edge, right = x >= area.w - edge, topEdge = y <= edge, bottom = y >= area.h - edge
  if ((left && y <= corner) || (topEdge && x <= corner)) return 'top-left'
  if ((right && y <= corner) || (topEdge && x >= area.w - corner)) return 'top-right'
  if ((left && y >= area.h - corner) || (bottom && x <= corner)) return 'bottom-left'
  if ((right && y >= area.h - corner) || (bottom && x >= area.w - corner)) return 'bottom-right'
  if (left) return 'left'
  if (right) return 'right'
  if (topEdge) return 'max'
  return null
}

function SnapPreview() {
  const at = usePreview((s) => s.at)
  const [shown, setShown] = useState<Rect | null>(null)
  useEffect(() => { if (at) setShown(snapRect(at)) }, [at])
  if (!shown) return null
  return <div className="desk__preview" data-on={at ? '' : undefined} style={{ translate: `${shown.x}px ${shown.y}px`, width: shown.w, height: shown.h }} onTransitionEnd={() => { if (!usePreview.getState().at) setShown(null) }} />
}

/** A narrow window hides its screen's list, as a narrow page does (DECISIONS I6); its list button brings it back,
    over the content, until something else in the window is pressed or the screen moves on. Shown only when the window
    is that narrow and its screen has a list. */
function useSideList(body: React.RefObject<HTMLElement | null>, path: string) {
  const [can, setCan] = useState(false)
  const [open, setOpen] = useState(false)
  useLayoutEffect(() => {
    const el = body.current
    if (!el) return
    const look = () => {
      const rem = parseFloat(getComputedStyle(el.ownerDocument.documentElement).fontSize) || 16
      setCan(el.clientWidth < 52 * rem && Boolean(el.querySelector('.app-split > .app-side')))
    }
    look()
    const seen = new ResizeObserver(look)
    seen.observe(el)
    // A screen draws its list a moment after it is shown.
    const later = window.setTimeout(look, 300)
    return () => { seen.disconnect(); window.clearTimeout(later) }
  }, [body, path])
  useEffect(() => setOpen(false), [path])
  useEffect(() => { if (!can) setOpen(false) }, [can])
  const closeUnlessList = (e: React.PointerEvent) => { if (open && !(e.target as Element).closest('.app-side')) setOpen(false) }
  return { can, open, toggle: () => setOpen((o) => !o), closeUnlessList }
}

function ListButton({ list }: { list: ReturnType<typeof useSideList> }) {
  if (!list.can) return null
  return (
    <Tip label={list.open ? 'Hide the list' : 'The list: the window is too narrow to show it beside'}>
      <Button variant="ghost" size="sm" iconOnly pressed={list.open} aria-label={list.open ? 'Hide the list' : 'Show the list'} onClick={list.toggle}><Icon icon={PanelLeft} size="sm" /></Button>
    </Tip>
  )
}

/* ───────── a window ───────── */

type Edge = 'n' | 's' | 'e' | 'w' | 'ne' | 'nw' | 'se' | 'sw'

/** After a drag, the window's element is given its place and size as kept: what the drag set on it by hand is then
    what React would set, so the two never disagree (React leaves alone a value it believes unchanged). */
function settle(el: HTMLElement, winId: string) {
  const w = useDesk.getState().wins.find((x) => x.id === winId)
  if (!w) return
  el.style.translate = `${w.x}px ${w.y}px`
  el.style.width = `${w.w}px`
  el.style.height = `${w.h}px`
}
const EDGES: Edge[] = ['n', 's', 'e', 'w', 'ne', 'nw', 'se', 'sw']

function Window({ win, front, area }: { win: Win; front: boolean; area: React.RefObject<HTMLElement | null> }) {
  const f = featureOf(win.app)!
  const title = useTitle(win)
  const box = useRef<HTMLElement>(null)
  const body = useRef<HTMLDivElement>(null)
  const list = useSideList(body, win.path)
  const [moving, setMoving] = useState<'move' | 'resize' | null>(null)

  /** Moving by the title bar: the window follows the pointer at once, on its own layer; a snap is shown when the pointer
      reaches an edge, and taken when it is let go there. A maximized or snapped window comes off at its own size first,
      under the pointer where it was held. */
  const startMove = (e: ReactPointerEvent<HTMLElement>) => {
    if (e.button !== 0 || (e.target as Element).closest('button, a, input')) return
    focus(win.id)
    if (win.pinned) return
    // Nothing is selected on the way: a window dragged over a page is not a selection of its words.
    e.preventDefault()
    window.getSelection()?.removeAllRanges()
    const bar = e.currentTarget
    bar.setPointerCapture(e.pointerId)
    const desk = area.current!.getBoundingClientRect()
    const from = { x: e.clientX, y: e.clientY }
    let at = { x: win.x, y: win.y, w: win.w, h: win.h }
    let grab = { x: e.clientX - desk.left - win.x, y: e.clientY - desk.top - win.y }
    let started = false
    let ended = false
    // Past the edge of the main window: let go there, it goes out of Demido, where it was let go.
    let outside: { left: number; top: number } | null = null
    const el = box.current!
    const move = (ev: PointerEvent) => {
      if (!started) {
        if (Math.hypot(ev.clientX - from.x, ev.clientY - from.y) < 4) return
        started = true
        setMoving('move')
        if (win.snap && win.restore) {
          // Off the snap at its own size, held at the same share of its width as before.
          const share = grab.x / win.w
          at = { ...win.restore, x: 0, y: 0 }
          grab = { x: Math.round(at.w * share), y: Math.min(grab.y, 20) }
          el.style.width = `${at.w}px`
          el.style.height = `${at.h}px`
        }
      }
      const x = ev.clientX - desk.left - grab.x
      const y = Math.max(0, ev.clientY - desk.top - grab.y)
      at = { ...at, x, y }
      el.style.translate = `${x}px ${y}px`
      const past = ev.clientX < 0 || ev.clientY < 0 || ev.clientX > window.innerWidth || ev.clientY > window.innerHeight
      outside = past ? { left: Math.round(ev.screenX - grab.x), top: Math.round(ev.screenY - grab.y) } : null
      el.toggleAttribute('data-leaving', past)
      usePreview.setState({ at: past ? null : snapAt(ev.clientX - desk.left, ev.clientY - desk.top, { w: desk.width, h: desk.height }) })
    }
    const up = () => {
      if (ended) return
      ended = true
      bar.removeEventListener('pointermove', move)
      bar.removeEventListener('pointerup', up)
      bar.removeEventListener('pointercancel', up)
      bar.removeEventListener('lostpointercapture', up)
      const where = usePreview.getState().at
      usePreview.setState({ at: null })
      setMoving(null)
      if (!started) return
      el.removeAttribute('data-leaving')
      if (outside) {
        settle(el, win.id)
        setOut(win.id, { ...outside, width: at.w, height: at.h })
        return
      }
      if (where) {
        if (win.snap && win.restore) unsnap(win.id)
        reshape(win.id, { ...at })
        snap(win.id, where)
      } else {
        if (win.snap) reshape(win.id, at)
        moveTo(win.id, at.x, at.y)
      }
      settle(el, win.id)
    }
    bar.addEventListener('pointermove', move)
    bar.addEventListener('pointerup', up)
    bar.addEventListener('pointercancel', up)
    // However the pointer goes, the move ends with it: a window never stays half moved.
    bar.addEventListener('lostpointercapture', up)
  }

  /** Resizing from an edge or a corner: live, no smaller than the smallest window. */
  const startResize = (edge: Edge) => (e: ReactPointerEvent<HTMLElement>) => {
    if (e.button !== 0 || win.pinned) return
    e.stopPropagation()
    e.preventDefault()
    focus(win.id)
    const handle = e.currentTarget
    handle.setPointerCapture(e.pointerId)
    const start = { px: e.clientX, py: e.clientY, x: win.x, y: win.y, w: win.w, h: win.h }
    let r: Rect = { x: win.x, y: win.y, w: win.w, h: win.h }
    const el = box.current!
    setMoving('resize')
    const move = (ev: PointerEvent) => {
      const dx = ev.clientX - start.px, dy = ev.clientY - start.py
      r = { x: start.x, y: start.y, w: start.w, h: start.h }
      if (edge.includes('e')) r.w = Math.max(MIN.w, start.w + dx)
      if (edge.includes('s')) r.h = Math.max(MIN.h, start.h + dy)
      if (edge.includes('w')) { r.w = Math.max(MIN.w, start.w - dx); r.x = start.x + start.w - r.w }
      if (edge.includes('n')) { r.h = Math.max(MIN.h, start.h - dy); r.y = Math.max(0, start.y + start.h - r.h) }
      el.style.translate = `${r.x}px ${r.y}px`
      el.style.width = `${r.w}px`
      el.style.height = `${r.h}px`
    }
    let ended = false
    const up = () => {
      if (ended) return
      ended = true
      handle.removeEventListener('pointermove', move)
      handle.removeEventListener('pointerup', up)
      handle.removeEventListener('pointercancel', up)
      handle.removeEventListener('lostpointercapture', up)
      setMoving(null)
      reshape(win.id, r)
      settle(el, win.id)
    }
    handle.addEventListener('pointermove', move)
    handle.addEventListener('pointerup', up)
    handle.addEventListener('pointercancel', up)
    handle.addEventListener('lostpointercapture', up)
  }

  const style = { translate: `${win.x}px ${win.y}px`, width: win.w, height: win.h, zIndex: (win.pinned ? 100_000 : 0) + win.z } as CSSProperties
  return (
    <section ref={box} className="win" style={style} aria-label={title} data-front={front ? '' : undefined} data-snap={win.snap ?? undefined} data-pinned={win.pinned ? '' : undefined} data-moving={moving ?? undefined} data-minimized={win.minimized ? '' : undefined} data-new={fresh.has(win.id) ? '' : undefined}
      onAnimationEnd={(e) => { if (e.target === e.currentTarget) fresh.delete(win.id) }}
      onPointerDownCapture={() => focus(win.id)}>
      <header className="win__bar" onPointerDown={startMove} onDoubleClick={(e) => { if (!(e.target as Element).closest('button')) toggleMax(win.id) }}>
        <ListButton list={list} />
        <span className="win__icon" aria-hidden="true"><WinIcon win={win} feature={f} /></span>
        <span className="win__title">{title}</span>
        <span className="win__acts">
          <Tip label={win.pinned ? 'Unpin: it can be moved again, and goes back among the others' : 'Pin: above the others, and held where it is'}>
            <Button variant="ghost" size="sm" iconOnly pressed={win.pinned} aria-label={win.pinned ? 'Unpin' : 'Pin'} onClick={() => togglePin(win.id)}><Icon icon={win.pinned ? PinOff : Pin} size="sm" /></Button>
          </Tip>
          <Tip label="Out of Demido: a window of its own, for another screen. Dragging it past the edge does the same"><Button variant="ghost" size="sm" iconOnly aria-label="Out of Demido" onClick={() => takeOut(win, area.current)}><Icon icon={AppWindow} size="sm" /></Button></Tip>
          <Tip label="Minimize to the dock"><Button variant="ghost" size="sm" iconOnly aria-label="Minimize" onClick={() => minimize(win.id)}><Icon icon={Minus} size="sm" /></Button></Tip>
          <Tip label={win.snap === 'max' ? 'Back to its own size' : 'Maximize'}><Button variant="ghost" size="sm" iconOnly aria-label={win.snap === 'max' ? 'Restore' : 'Maximize'} disabled={win.pinned} onClick={() => toggleMax(win.id)}><Icon icon={win.snap === 'max' ? Minimize2 : Maximize2} size="sm" /></Button></Tip>
          <Tip label="Close"><Button variant="ghost" size="sm" iconOnly aria-label="Close" className="win__close" onClick={() => close(win.id)}><Icon icon={X} size="sm" /></Button></Tip>
        </span>
      </header>
      <div ref={body} className="win__body app-main" data-side-open={list.open ? '' : undefined} onPointerDownCapture={list.closeUnlessList}>
        <Fallen at={win.path}>
          <MemoryRouter initialEntries={[win.path]}>
            <InWindow win={win} feature={f} />
          </MemoryRouter>
        </Fallen>
      </div>
      {!win.snap && !win.pinned && EDGES.map((edge) => <span key={edge} className="win__edge" data-edge={edge} onPointerDown={startResize(edge)} />)}
    </section>
  )
}

/** Inside a window: its screen, and the bridge between the window's own router and the desktop. A route of this app
    is the window's own, and kept as its place; a route of another app opens that app's window, and this one stays. */
function InWindow({ win, feature }: { win: Win; feature: Feature }) {
  const loc = useLocation()
  const navigate = useNavigate()
  const own = useRef(win.path)
  useEffect(() => {
    const path = `${loc.pathname}${loc.search}`
    if (path === own.current) return
    const app = appOf(path)
    if (app?.id === feature.id) {
      own.current = path
      setPath(win.id, path)
      return
    }
    // Another app's: its window, and this one back where it was.
    if (app) open(path)
    navigate(own.current, { replace: true })
  }, [loc, feature.id, navigate, win.id])
  // Sent somewhere from outside (a link elsewhere, the address bar): go there. Only when the window's path itself
  // changed: `navigate` is a new function after every move, and this runs then too, while `win.path` still names the
  // place just left; going back to it and forward again lost what the move carried (its state: a line, a message).
  const told = useRef(win.path)
  useEffect(() => {
    if (win.path === told.current) return
    told.current = win.path
    if (win.path !== own.current) {
      own.current = win.path
      navigate(win.path, { replace: true })
    }
  }, [win.path, navigate])
  return (
    <div className="app-route">
      <Routes>
        <Route path={`${feature.path}/*`} element={<feature.Page />} />
        <Route path="*" element={null} />
      </Routes>
    </div>
  )
}

/* ───────── out of Demido (DECISIONS I5) ───────── */

/** Takes a window out of Demido at the place it has on the screens now. The page knows its own place on them only
    roughly (a browser's own bars are above it), so the window may come out a little lower. */
function takeOut(win: Win, area: HTMLElement | null) {
  const desk = area?.getBoundingClientRect()
  const chrome = Math.max(0, window.outerHeight - window.innerHeight)
  setOut(win.id, { left: Math.round(window.screenX + (desk?.left ?? 0) + win.x), top: Math.round(window.screenY + chrome + (desk?.top ?? 0) + win.y), width: win.w, height: win.h })
}

/** Windows out of Demido that the browser would not open without a press: after a restart, a browser blocks a window
    no press opened. The desktop app opens them by itself. */
const useHeld = create<{ held: string[]; tries: Record<string, number> }>(() => ({ held: [], tries: {} }))
/** The page is going (a reload, Demido closing): its windows out of Demido close with it and are kept as out. */
let leaving = false
if (typeof window !== 'undefined') window.addEventListener('pagehide', () => { leaving = true })

/** A window out of Demido: a window of the system, drawn by this page into a document of its own, with this page's
    styles and theme. Its place and size on the screens are followed and kept; closed, it comes back to the desktop. */
function OutWindow({ win }: { win: Win }) {
  const [host, setHost] = useState<{ pop: Window; root: HTMLElement } | null>(null)
  // A press on its own "Open" asks again; another window's press leaves this one as it is.
  const tries = useHeld((s) => s.tries[win.id] ?? 0)
  const title = useTitle(win)
  useEffect(() => {
    const o = win.out
    if (!o) return
    // Its place and size go in the features (what a browser reads) and after the address's # (what the desktop app
    // reads: WebKitGTK gives the app no features when it is asked for the window). It is an empty page either way.
    const pop = window.open(`about:blank#demido-out:${o.left},${o.top},${o.width},${o.height}`, `demido-${win.id}`, `popup=yes,left=${o.left},top=${o.top},width=${o.width},height=${o.height}`)
    if (!pop) {
      useHeld.setState((s) => ({ held: s.held.includes(win.id) ? s.held : [...s.held, win.id] }))
      return
    }
    useHeld.setState((s) => ({ held: s.held.filter((x) => x !== win.id) }))
    const d = pop.document
    // The same styles and theme as this page; the theme followed when it changes here.
    d.head.querySelectorAll('[data-demido]').forEach((n) => n.remove())
    // The theme is written there by itself, and follows it (DECISIONS I7).
    for (const node of document.head.querySelectorAll('link[rel="stylesheet"], style:not([id^="demido-theme"])')) {
      const copy = d.importNode(node, true) as HTMLElement
      copy.dataset.demido = ''
      d.head.appendChild(copy)
    }
    const theme = () => { for (const a of document.documentElement.attributes) d.documentElement.setAttribute(a.name, a.value) }
    theme()
    const follow = new MutationObserver(theme)
    follow.observe(document.documentElement, { attributes: true })
    const unthemed = themeInto(d)
    d.body.style.margin = '0'
    let root = d.getElementById('demido-out')
    if (!root) {
      root = d.createElement('div')
      root.id = 'demido-out'
      d.body.appendChild(root)
    }
    setHost({ pop, root })
    // Where it is on the screens, as the person moves and sizes it; closed by them, it comes back in.
    const watch = window.setInterval(() => {
      if (pop.closed) {
        window.clearInterval(watch)
        if (!leaving) setOut(win.id, null)
        return
      }
      const now = { left: pop.screenX, top: pop.screenY, width: pop.innerWidth, height: pop.innerHeight }
      const was = useDesk.getState().wins.find((w) => w.id === win.id)?.out
      if (was && (was.left !== now.left || was.top !== now.top || was.width !== now.width || was.height !== now.height)) setOut(win.id, now)
    }, 600)
    const going = () => { leaving = true; pop.close() }
    window.addEventListener('pagehide', going)
    // The desktop's keys there too: Settings opens on the desktop; Ctrl+Alt+W closes this window.
    const keys = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return
      const mod = e.ctrlKey || e.metaKey
      if (mod && !e.shiftKey && !e.altKey && e.key === ',') { e.preventDefault(); open('/settings'); window.focus() }
      else if (mod && e.altKey && e.key.toLowerCase() === 'w') { e.preventDefault(); close(win.id) }
    }
    pop.addEventListener('keydown', keys)
    return () => {
      window.clearInterval(watch)
      window.removeEventListener('pagehide', going)
      pop.removeEventListener('keydown', keys)
      follow.disconnect()
      unthemed()
      setHost(null)
      if (!pop.closed) {
        // The desktop app closes it by this title: a page's own close does not reach WebKitGTK's app.
        try { pop.document.title = 'demido:close' } catch { /* already going */ }
        pop.close()
      }
    }
    // Opened once for each time it goes out (and each press that asks again), not for each move it makes.
  }, [win.id, Boolean(win.out), tries])
  useEffect(() => { if (host) host.pop.document.title = `${title} · Demido Studio` }, [host, title])
  const body = useRef<HTMLDivElement>(null)
  const list = useSideList(body, `${win.path}${host ? '' : '#'}`)
  if (!host) return null
  const f = featureOf(win.app)!
  return createPortal(
    <LayerContext.Provider value={host.root.ownerDocument.body}>
      <TooltipProvider delay={500} closeDelay={0}>
        <div className="out">
          <header className="win__bar out__bar">
            <ListButton list={list} />
            <span className="win__icon" aria-hidden="true"><WinIcon win={win} feature={f} /></span>
            <span className="win__title">{title}</span>
            <span className="win__acts">
              <Tip label="Back in Demido, where it was"><Button variant="ghost" size="sm" onClick={() => setOut(win.id, null)}><Icon icon={Undo2} size="sm" />Back in Demido</Button></Tip>
              <Tip label="Close"><Button variant="ghost" size="sm" iconOnly aria-label="Close" className="win__close" onClick={() => close(win.id)}><Icon icon={X} size="sm" /></Button></Tip>
            </span>
          </header>
          <div ref={body} className="win__body app-main" data-side-open={list.open ? '' : undefined} onPointerDownCapture={list.closeUnlessList}>
            <Fallen at={win.path}>
              <MemoryRouter initialEntries={[win.path]}>
                <InWindow win={win} feature={f} />
              </MemoryRouter>
            </Fallen>
          </div>
        </div>
      </TooltipProvider>
    </LayerContext.Provider>,
    host.root,
  )
}

/** Windows out of Demido a browser would not open by itself: one press each opens it again, or all come back in. */
function Held() {
  const held = useHeld((s) => s.held)
  const wins = useDesk((s) => s.wins)
  const sessions = useReal((s) => s.list)
  const shown = wins.filter((w) => held.includes(w.id) && w.out)
  if (!shown.length) return null
  return (
    <div className="desk__held" role="status">
      <span>{shown.length === 1 ? 'A window out of Demido did not open' : `${shown.length} windows out of Demido did not open`}: a browser opens one only when you press, and may block pop-ups for Demido.</span>
      {shown.map((w) => <Button key={w.id} size="sm" onClick={() => useHeld.setState((s) => ({ tries: { ...s.tries, [w.id]: (s.tries[w.id] ?? 0) + 1 } }))}>Open {titleOf(w, sessions)}</Button>)}
      <Button size="sm" variant="ghost" onClick={() => { shown.forEach((w) => setOut(w.id, null)); useHeld.setState({ held: [] }) }}>Bring {shown.length === 1 ? 'it' : 'them'} back in</Button>
    </div>
  )
}

/* ───────── the dock ───────── */

function Dock() {
  const wins = useDesk((s) => s.wins)
  // What the dock opens goes away from the side the theme puts it on.
  const away = awayFromDock(useLook((s) => s.theme.layout?.dock?.side))
  // The apps' own icons come and go with them.
  useApps((s) => s.list)
  useEffect(() => watchApps(), [])
  const all = entries()
  const front = [...wins].filter((w) => !w.minimized).sort((a, b) => b.z - a.z)[0]
  const press = (e: Entry) => {
    const mine = wins.filter((w) => entryOf(w, all)?.key === e.key).sort((a, b) => b.z - a.z)
    if (!mine.length) return void open(e.path)
    const first = mine[0]
    // The one in front, pressed again, goes down to the dock, as a taskbar's does.
    if (front && first.id === front.id && !first.minimized) return minimize(first.id)
    focus(first.id)
  }
  const menu = (e: Entry): MenuEntry[] => {
    const mine = wins.filter((w) => entryOf(w, all)?.key === e.key)
    return [
      { label: 'New window', onSelect: () => void open(e.path, { fresh: true }) },
      ...(mine.length ? [{ kind: 'sep' as const }, ...mine.map((w) => ({ label: w.path, onSelect: () => focus(w.id) })), { kind: 'sep' as const }, { label: mine.length > 1 ? `Close all ${mine.length}` : 'Close', danger: true, onSelect: () => mine.forEach((w) => close(w.id)) }] : []),
    ]
  }
  return (
    <RailSide.Provider value={away}>
    <nav className="dock" aria-label="Demido Studio">
      <span className="dock__brand" aria-hidden="true" dangerouslySetInnerHTML={{ __html: logo }} />
      <div className="dock__items">
        {GROUPS.map((g) => {
          // An app out of the dock is still there while a window of it is open.
          const items = all.filter((e) => featureOf(e.app)?.group === g && (e.dock !== false || wins.some((w) => entryOf(w, all)?.key === e.key)))
          if (!items.length) return null
          return (
            <div key={g} className="dock__group" data-group={g}>
              {items.map((e) => {
                const mine = wins.filter((w) => entryOf(w, all)?.key === e.key)
                const isFront = front && mine.some((w) => w.id === front.id)
                return (
                  <ContextMenu key={e.key} items={menu(e)}>
                    <Tip side={away} label={mine.length > 1 ? `${e.title} · ${mine.length} windows` : e.title}>
                      <button type="button" className="dock__item" aria-label={e.title} data-open={mine.length ? '' : undefined} data-front={isFront ? '' : undefined} data-many={mine.length > 1 ? '' : undefined} onClick={() => press(e)}>
                        <Icon icon={e.icon} size="lg" />
                      </button>
                    </Tip>
                  </ContextMenu>
                )
              })}
            </div>
          )
        })}
      </div>
      <div className="dock__foot">
        <Tip side={away} label="Change this · point at a part of the window and say how it should change (Ctrl+Shift+E)">
          <button type="button" className="dock__item" aria-label="Change this" onClick={startPointing}>
            <Icon icon={SquareDashedMousePointer} size="lg" />
          </button>
        </Tip>
        <Now />
        {allFeatures().map((f) => (f.rail ? <f.rail key={f.id} /> : null))}
      </div>
    </nav>
    </RailSide.Provider>
  )
}

/** A router for the desktop's own parts (the dock's version label, a call's card, a toast's link): wherever they go
    opens as a window, and they stay where they were. */
function Bridge({ children }: { children: React.ReactNode }) {
  return (
    <MemoryRouter initialEntries={['/']}>
      <BridgeWatch />
      {children}
    </MemoryRouter>
  )
}
function BridgeWatch() {
  const loc = useLocation()
  const navigate = useNavigate()
  useEffect(() => {
    const path = `${loc.pathname}${loc.search}`
    if (path === '/') return
    open(path)
    navigate('/', { replace: true })
  }, [loc, navigate])
  return null
}

/* ───────── the desktop ───────── */

/** The address shows the window in front, so a reload or a link brings it back; an address typed or followed opens its window. */
function useAddress() {
  const wins = useDesk((s) => s.wins)
  const ready = useDesk((s) => s.ready)
  const front = [...wins].filter((w) => !w.minimized && !w.out).sort((a, b) => b.z - a.z)[0]
  useEffect(() => {
    if (!ready) return
    const want = front ? `#${front.path}` : '#/'
    if (window.location.hash !== want) history.replaceState(null, '', want)
  }, [ready, front?.path, front?.id, front])
  useEffect(() => {
    const go = () => { const path = window.location.hash.replace(/^#/, ''); if (path && path !== '/') open(path) }
    window.addEventListener('hashchange', go)
    return () => window.removeEventListener('hashchange', go)
  }, [])
}

function useTitleOfFront() {
  const wins = useDesk((s) => s.wins)
  const front = [...wins].filter((w) => !w.minimized && !w.out).sort((a, b) => b.z - a.z)[0]
  const sessions = useReal((s) => s.list)
  useEffect(() => {
    document.title = front ? `${titleOf(front, sessions)} · Demido Studio` : 'Demido Studio'
  }, [front, sessions])
}

/** The desktop's keys, as a window manager has them; none while a field or a page in the browser has the keys. */
function useKeys() {
  const core = useCore()
  useEffect(() => {
    const keys = async (e: KeyboardEvent) => {
      if (e.defaultPrevented) return
      const typing = e.target instanceof Element && e.target.closest('input, textarea, select, [contenteditable="true"], .lb__view')
      const mod = e.ctrlKey || e.metaKey
      const front = [...useDesk.getState().wins].filter((w) => !w.minimized && !w.out).sort((a, b) => b.z - a.z)[0]
      if (mod && !e.shiftKey && !e.altKey && e.key === ',') { e.preventDefault(); open('/settings') }
      else if (mod && e.shiftKey && !e.altKey && e.key.toLowerCase() === 'e') { e.preventDefault(); startPointing() }
      else if (mod && e.shiftKey && e.key.toLowerCase() === 'o') {
        e.preventDefault()
        if (core.state === 'ready') { const s = await newSession(firstModel()); if (s) open(`/sessions/${s}`, { fresh: true }) } else open('/sessions')
      } else if (mod && e.altKey && front) {
        const k = e.key
        if (k === 'ArrowLeft') { e.preventDefault(); snap(front.id, 'left') }
        else if (k === 'ArrowRight') { e.preventDefault(); snap(front.id, 'right') }
        else if (k === 'ArrowUp') { e.preventDefault(); if (front.snap !== 'max') snap(front.id, 'max') }
        else if (k === 'ArrowDown') { e.preventDefault(); if (front.snap) unsnap(front.id); else minimize(front.id) }
        else if (k.toLowerCase() === 'p') { e.preventDefault(); togglePin(front.id) }
        else if (k.toLowerCase() === 'w') { e.preventDefault(); close(front.id) }
        else if (k === '`' || k === 'Tab') {
          // To the window furthest back, which comes to the front: through every window in turn.
          e.preventDefault()
          const back = [...useDesk.getState().wins].filter((w) => !w.out).sort((a, b) => a.z - b.z)[0]
          if (back) focus(back.id)
        }
      } else if (!typing && !mod && !e.altKey && e.key === '/') {
        const at = front ? document.querySelector<HTMLTextAreaElement>(`.win[data-front] .chat__input textarea`) : null
        if (at) { e.preventDefault(); at.focus() }
      }
    }
    window.addEventListener('keydown', keys)
    return () => window.removeEventListener('keydown', keys)
  }, [core.state])
}

/** The windows open, told to the core as they change: for a model, what "this window" is (DECISIONS I21). */
function useTellOpen() {
  const sessions = useReal((s) => s.list)
  useEffect(() => {
    let later: ReturnType<typeof setTimeout> | null = null
    const tell = () => {
      if (later) clearTimeout(later)
      later = setTimeout(() => {
        const wins = useDesk.getState().wins
        const front = [...wins].filter((w) => !w.minimized).sort((a, b) => b.z - a.z)[0]
        const shown = wins.map((w) => ({ app: w.app, title: titleOf(w, useReal.getState().list), path: w.path, front: w.id === front?.id }))
        void coreSend('PUT', '/window/open', shown).catch(() => {})
      }, 800)
    }
    tell()
    const stop = useDesk.subscribe((s, before) => { if (s.wins !== before.wins) tell() })
    return () => { stop(); if (later) clearTimeout(later) }
  }, [sessions])
}

/** What is behind the windows (DECISIONS I12): the setting's wallpaper, or the theme's, veiled as much as asked. */
function Wallpaper() {
  const value = useSetting<string>(SETTING, 'theme')
  const fit = useSetting<string>('appearance.wallpaperFit', 'fill')
  const dim = useSetting<number>('appearance.wallpaperDim', 0)
  const all = useWallpapers((s) => s.all)
  const themes = useLook((s) => s.theme.wallpaper)
  useEffect(() => watchWallpapers(), [])
  const d = drawn(value, all, fit, themes)
  return (
    <div className="desk__wallpaper wp" data-grain={d.grain ? '' : undefined} aria-hidden="true">
      <div className="wp__paint" style={wallpaperStyle(d)} />
      {dim > 0 && <div className="wp__veil" style={{ opacity: dim / 100 }} />}
    </div>
  )
}

export function Desktop() {
  useAppManners()
  const area = useRef<HTMLElement>(null)
  const wins = useDesk((s) => s.wins)
  const ready = useDesk((s) => s.ready)
  const core = useCore()
  useEffect(() => {
    keepLayout()
    void Promise.all([load(), looked()]).then(() => {
      // An address followed into Demido opens its window; a desktop with nothing open opens the windows the theme names,
      // or Sessions.
      const path = window.location.hash.replace(/^#/, '')
      if (path && path !== '/') open(path)
      else if (!useDesk.getState().wins.length) {
        arrange(useLook.getState().theme.layout?.arrangement ?? [])
        if (!useDesk.getState().wins.length) open('/sessions', { maximized: true })
      }
    })
  }, [])
  useLayoutEffect(() => {
    const el = area.current
    if (!el) return
    setArea(el.clientWidth, el.clientHeight)
    const seen = new ResizeObserver(() => setArea(el.clientWidth, el.clientHeight))
    seen.observe(el)
    return () => seen.disconnect()
  }, [])
  useAddress()
  useTitleOfFront()
  useKeys()
  useTellOpen()
  const front = [...wins].filter((w) => !w.minimized).sort((a, b) => b.z - a.z)[0]
  return (
    <TooltipProvider delay={500} closeDelay={0}>
      <div className="desk">
        <Wallpaper />
        <Bridge><Dock /></Bridge>
        <main className="desk__area" ref={area} aria-label="Desktop">
          {core.state === 'locked' && (
            <div className="desk__notice">
              <SignInBox version={core.version} />
            </div>
          )}
          {ready && wins.filter((w) => !w.out).map((w) => <Window key={w.id} win={w} front={front?.id === w.id} area={area} />)}
          <SnapPreview />
          <Held />
        </main>
        {ready && wins.filter((w) => w.out).map((w) => <OutWindow key={w.id} win={w} />)}
        <Bridge>
          <Toasts />
          <ChangeThis />
          {core.state !== 'locked' && <CallLayer />}
        </Bridge>
      </div>
    </TooltipProvider>
  )
}
