import { Component, useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { heedModels } from '@/data/wallpaper'
import { watchChanges } from '@/data/changes'
import { ChangeThis, startPointing } from '@/desktop/change-this'
import { CLASSIC, watchAsked } from '@/desktop/asked'
import { entries } from '@/desktop/entries'
import { Launcher, showLauncher, useLauncher } from '@/desktop/launcher'
import { useTalk, watchNow } from '@/data/desk'
import { askFromAnywhere, GoContext } from '@/desktop/asking'
import { MOOD, Orb, showPanel, useHasCore, useMood } from '@/desktop/demido'
import { Bell } from '@/desktop/notices'
import { AskOver } from '@/desktop/talk'
import { ViewsOver } from '@/desktop/views'
import { Search, SquareDashedMousePointer, X } from 'lucide-react'
import { createPortal } from 'react-dom'
import { NavLink, Navigate, Route, Routes, useLocation, useNavigate } from 'react-router'
import { newSession } from '@/data/real-sessions'
import { firstModel } from '@/data/model-choices'
import { Popover } from '@base-ui/react/popover'
import { useCard } from '@/data/card'
import { useCore } from '@/data/core'
import { useSaid } from '@/data/announce'
import { HoldContext, typedIn } from '@/data/holds'
import { unloadLocal, useLocal, type ModelList } from '@/data/local-models'
import { applyAppearance } from '@/data/settings'
import { startCore } from '@/data/start'
import { watchShell } from '@/data/shell'
import { dismissToast, holdToasts, isFailure, toast, useToasts } from '@/data/toasts'
import { Button, Glyph, Icon, RailSide, Tip, TooltipProvider } from '@/ui'
import { memory } from '@/ui/format'
import { AwayCard } from './away'
import { SignedOut } from './gate'
import { Known } from './known'
import { reloadWindow } from './reload'
import { allFeatures, GROUPS } from './registry'
import { CallLayer } from '@/features/messages/calls'
import { OutsideQuestion } from '@/features/browser/outside'
import { watchLinks } from '@/data/outside'
import logo from '@brand/logo/demido-symbol-small.svg?raw'
import { SignInBox } from '@/features/signin'

/** What every layout of the window does once: the appearance, the right click, and the core behind the window. */
export function useAppManners(doc: Document = document) {
  useEffect(() => applyAppearance(), [])
  // A right click is the window's: what is under it offers its own menu (ContextMenu), and where nothing does, no
  // web page menu (back, reload, inspect) appears. Fields, links and selected text keep the browser's own.
  useEffect(() => {
    const own = (e: MouseEvent) => {
      const at = e.target instanceof Element ? e.target : null
      if (e.defaultPrevented || at?.closest('input, textarea, select, [contenteditable="true"], a[href]') || doc.getSelection()?.toString()) return
      e.preventDefault()
    }
    doc.addEventListener('contextmenu', own)
    return () => doc.removeEventListener('contextmenu', own)
  }, [doc])
  // A link to the page of a server a model started is asked about before it leaves Demido.
  useEffect(() => watchLinks(doc), [doc])
  // The core behind the window: its settings, and what the screens follow of it.
  useEffect(() => void startCore(), [])
  // A wallpaper a model chose is told, with Undo (DECISIONS I12).
  useEffect(() => heedModels(), [])
  // The changes to the window, swapped in as they move, and told with Undo (DECISIONS I21).
  useEffect(() => watchChanges(), [])
}

export function App() {
  useAppManners()
  const features = allFeatures()
  const { pathname } = useLocation()
  // A feature may ask for the whole window (voice mode does). The rail steps aside; the feature shows the way back.
  const immersive = features.some((f) => f.immersive?.some((p) => pathname === `/${p}` || pathname.startsWith(`/${p}/`)))
  // A core is here, but this browser is not signed in to it: the way in is over everything, and nothing is under it.
  const core = useCore()
  const locked = core.state === 'locked'
  const navigate = useNavigate()
  // A model that is asked for a window of Demido is told that there are none here, and may go to a screen (I42).
  const here = useRef({ navigate, pathname })
  here.current = { navigate, pathname }
  const inside = core.state === 'ready'
  useEffect(() => (inside ? watchAsked({ go: (path) => void here.current.navigate(path), at: () => here.current.pathname }) : undefined), [inside])
  // The desktop app's key for the whole computer (DECISIONS F49).
  useEffect(() => (inside ? watchShell(() => askFromAnywhere('classic', showPanel, false, true)) : undefined), [inside])
  // The window is named for the screen it shows (a session names it itself, with its title).
  useEffect(() => {
    const here = features.find((f) => pathname === `/${f.path}` || pathname.startsWith(`/${f.path}/`))
    if (here && (here.id !== 'sessions' || pathname === '/sessions')) document.title = `${here.title} · Demido Studio`
    else if (!here) document.title = 'Demido Studio'
  }, [pathname, features])
  // A few keys, as a desktop app has them: Ctrl+, opens Settings; Ctrl+K searches all of Demido; Ctrl+Shift+O starts a
  // session; / goes to the message box, but not while typing.
  useEffect(() => {
    const keys = async (e: KeyboardEvent) => {
      // A key something took already (the live browser's page, an editor) is not the window's.
      if (e.defaultPrevented) return
      const typing = e.target instanceof Element && e.target.closest('input, textarea, select, [contenteditable="true"], .lb__view')
      const mod = e.ctrlKey || e.metaKey
      if (mod && !e.shiftKey && e.key === ',') { e.preventDefault(); navigate('/settings') }
      else if (mod && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'k') { e.preventDefault(); showLauncher(!useLauncher.getState().shown) }
      else if (mod && !e.altKey && e.key.toLowerCase() === 'j') { e.preventDefault(); if (core.state === 'ready') askFromAnywhere('classic', showPanel, e.shiftKey) }
      else if (mod && e.shiftKey && !e.altKey && e.key.toLowerCase() === 'e') { e.preventDefault(); startPointing() }
      else if (mod && e.shiftKey && e.key.toLowerCase() === 'o') {
        e.preventDefault()
        if (core.state === 'ready') { const id = await newSession(firstModel()); if (id) navigate(`/sessions/${id}`) } else navigate('/sessions')
      } else if (!typing && !mod && !e.altKey && e.key === '/') {
        const box = document.querySelector<HTMLTextAreaElement>('.chat__input textarea')
        if (box) { e.preventDefault(); box.focus() }
      }
    }
    window.addEventListener('keydown', keys)
    return () => window.removeEventListener('keydown', keys)
  }, [navigate, core.state])
  return (
    <TooltipProvider delay={500} closeDelay={0}>
      <div className="app" data-immersive={immersive ? '' : undefined}>
        {!immersive && <Rail />}
        <main className="app-main" onPointerDownCapture={(e) => { if (!(e.target as Element).closest('.app-side')) document.documentElement.classList.remove('side-open') }}>
          {locked && <SignInBox version={core.version} />}
          {/* Another screen comes in with a short fade; moving within one screen does not. */}
          <div className="app-route" key={pathname.split('/')[1] ?? ''} onInputCapture={(e) => typedIn(CLASSIC, e.target)}>
            <HoldContext.Provider value={CLASSIC}>
            <Fallen at={pathname}>
            <Routes>
              {features.map((f) => (
                <Route key={f.id} path={`${f.path}/*`} element={<Known><f.Page /></Known>} />
              ))}
              <Route path="*" element={<Navigate to={`/${features[0].path}`} replace />} />
            </Routes>
            </Fallen>
            </HoldContext.Provider>
          </div>
        </main>
        <Toasts />
        <ChangeThis />
        {!locked && <SearchAll />}
        {!locked && <Ask />}
        {!locked && <ViewsOver />}
        {!locked && <CallLayer />}
        <OutsideQuestion />
      </div>
    </TooltipProvider>
  )
}

/** A screen that failed while it was drawn: said, with a way on, instead of an empty window. Another screen (or
    the same one opened again) starts over. */
export class Fallen extends Component<{ at: string; children: ReactNode }, { problem: Error | null }> {
  state = { problem: null as Error | null }
  static getDerivedStateFromError(problem: Error) { return { problem } }
  // Going elsewhere tries again, without starting over what did not fail.
  componentDidUpdate(before: { at: string }) { if (before.at !== this.props.at && this.state.problem) this.setState({ problem: null }) }
  render() {
    const { problem } = this.state
    if (!problem) return this.props.children
    const parts = /dynamically imported module|Importing a module script failed/i.test(problem.message)
    return (
      <div className="app-page"><div className="app-page__inner app-page__inner--narrow">
        <div className="d-empty">
          <span className="d-empty__art" aria-hidden="true"><Glyph name="task-failed" size="1.75rem" /></span>
          <p className="d-empty__title">{parts ? 'This screen did not load' : 'This screen stopped'}</p>
          <p className="d-empty__text">{parts ? 'Demido may have been updated, or it was away for a moment. Reloading brings the screen back.' : problem.message}</p>
          <div className="d-empty__action"><Button variant="primary" onClick={() => void reloadWindow().then((done) => { if (!done) toast('Demido is not answering. Try again in a moment.', undefined, 'task-failed') })}>Reload</Button></div>
        </div>
      </div></div>
    )
  }
}

/** The place to ask Demido (DECISIONS I46), over the screen: it goes where it leads in this one place. */
function Ask() {
  const open = useTalk((s) => s.open)
  const navigate = useNavigate()
  useEffect(() => watchNow(), [])
  return open && <GoContext.Provider value={(path) => void navigate(path)}><AskOver /></GoContext.Provider>
}
function AskMark() {
  const open = useTalk((s) => s.open)
  const mood = useMood()
  if (!useHasCore()) return null
  return (
    <button type="button" className="app-rail__item" aria-expanded={open} aria-label={`Ask Demido. ${MOOD[mood]}`} title={`Ask Demido (Ctrl+J) · ${MOOD[mood]}`} onClick={() => askFromAnywhere('classic', showPanel)}>
      <Orb size="1.5rem" />
      <span>Ask</span>
    </button>
  )
}

/** The notices that went by (DECISIONS I48), as the desktop has them. */
const NoticesMark = () => (useHasCore() ? <Bell className="app-rail__item" name="Notices" /> : null)

/** The one search (DECISIONS I38), as the desktop has it: here everything it finds opens in this one place. */
function SearchAll() {
  const shown = useLauncher((s) => s.shown)
  const navigate = useNavigate()
  useEffect(() => { if (shown) watchNow() }, [shown])
  return shown && <Launcher all={entries()} desktop={false} onOpen={(e) => navigate(e.path)} go={(path, how) => navigate(path, { state: how.state })} />
}

function Rail() {
  const features = allFeatures()
  const { pathname } = useLocation()
  // In a narrow window the list beside each screen is tucked away. Pressing the icon of the screen you
  // are on brings it back, so nothing becomes unreachable.
  useEffect(() => document.documentElement.classList.remove('side-open'), [pathname])
  const toggleSide = (path: string) => {
    if (pathname.startsWith(`/${path}`)) document.documentElement.classList.toggle('side-open')
  }
  // The selection is one pill that glides to the screen chosen, on the default spring, instead of jumping.
  const scroll = useRef<HTMLDivElement>(null)
  const [pill, setPill] = useState<{ x: number; y: number; w: number; h: number; moved: boolean } | null>(null)
  useLayoutEffect(() => {
    const place = () => {
      const on = scroll.current?.querySelector<HTMLElement>('.app-rail__item.active')
      setPill((was) => (on ? { x: on.offsetLeft, y: on.offsetTop, w: on.offsetWidth, h: on.offsetHeight, moved: was !== null } : null))
    }
    place()
    const seen = new ResizeObserver(place)
    if (scroll.current) seen.observe(scroll.current)
    return () => seen.disconnect()
  }, [pathname])
  return (
    <nav className="app-rail" aria-label="Demido Studio">
      <NavLink to="/" className="app-rail__brand" aria-label="Demido Studio" dangerouslySetInnerHTML={{ __html: logo }} />
      <button type="button" className="app-rail__item" data-launcher="" onClick={() => showLauncher(!useLauncher.getState().shown)} title="Search all of Demido (Ctrl+K)">
        <span className="d-icon d-icon--lg" aria-hidden="true"><Search /></span>
        <span>Search</span>
      </button>
      <AskMark />
      <NoticesMark />
      <div className="app-rail__scroll" ref={scroll} data-pill={pill ? '' : undefined}>
        {pill && <span className="app-rail__pill" aria-hidden="true" data-moved={pill.moved ? '' : undefined} style={{ width: pill.w, height: pill.h, transform: `translate(${pill.x}px, ${pill.y}px)` }} />}
        {GROUPS.map((g) => {
          const items = features.filter((f) => f.group === g)
          if (!items.length) return null
          return (
            <div key={g} className="app-rail__group" data-group={g}>
              {items.flatMap((f) => f.nav ?? [{ title: f.title, icon: f.icon, path: f.path }]).map((n) => (
                <NavLink key={n.path} to={pathname.startsWith(`/${n.path}`) ? pathname : `/${n.path}`} className="app-rail__item" onClick={() => toggleSide(n.path)}>
                  <span className="d-icon d-icon--lg" aria-hidden="true">
                    <n.icon />
                  </span>
                  <span>{n.title}</span>
                </NavLink>
              ))}
            </div>
          )
        })}
      </div>
      <button type="button" className="app-rail__item" onClick={startPointing} title="Point at a part of the window and say how it should change (Ctrl+Shift+E)">
        <span className="d-icon d-icon--lg" aria-hidden="true"><SquareDashedMousePointer /></span>
        <span>Change this</span>
      </button>
      <Now />
      {features.map((f) => (f.rail ? <f.rail key={f.id} /> : null))}
    </nav>
  )
}

/** "Now": which models are in memory, one press away from anywhere. Nothing until the core has said. */
export function Now() {
  const list = useLocal((s) => s.list)
  return list && <Loaded list={list} />
}
function Loaded({ list }: { list: ModelList }) {
  const side = useContext(RailSide)
  const waiting = useLocal((s) => s.waiting)
  const card = useCard()
  const loaded = list.models.filter((m) => m.state === 'loaded')
  const loading = list.models.filter((m) => m.state === 'loading' || waiting[m.id] === 'loading')
  const glyph = loading.length ? 'model-loading' : loaded.length ? 'model-loaded' : 'model-unloaded'
  const inUse = loaded.reduce((sum, m) => sum + (m.needs_mb ?? 0), 0) / 1024
  const says = loading.length ? `${loading[0].id}: loading` : loaded.length ? `${loaded.map((m) => m.id).join(', ')}: loaded` : 'No model loaded'
  return (
    <Popover.Root>
      <Tip side={side} label={says}>
        <Popover.Trigger className="app-rail__now" aria-label="What is loaded now">
          <Glyph name={glyph} busy={loading.length > 0} tone={loaded.length && !loading.length ? 'live' : undefined} size="1.25rem" />
          <span className="d-mono">{memory(inUse)}</span>
        </Popover.Trigger>
      </Tip>
      <Popover.Portal>
        <Popover.Positioner side={side} align="end" sideOffset={10} className="app-layer">
          <Popover.Popup className="d-menu app-pop app-now">
            <Popover.Title className="d-type-headline">Now</Popover.Title>
            <p className="d-type-caption d-text-secondary">{list.engine.runtime ?? 'No model runtime is installed'}{list.engine.runtime ? (list.engine.running ? ' · running' : ' · not running') : ''}</p>
            <p className="d-menu__label">Loaded</p>
            {loaded.length === 0 && loading.length === 0 && <p className="d-text-tertiary app-now__empty">No model is loaded. Models unload on their own when idle.</p>}
            {loading.map((m) => <p key={m.id} className="app-now__row"><Glyph name="model-loading" busy /> {m.id} is loading</p>)}
            {loaded.map((m) => (
              <p key={m.id} className="app-now__row"><Glyph name="model-loaded" tone="live" /> {m.id}{m.needs_mb !== null ? ` · ${memory(m.needs_mb / 1024)}` : ''}<span className="app-spacer" /><Button size="sm" variant="ghost" disabled={Boolean(waiting[m.id])} onClick={() => unloadLocal(m.id)}>Unload</Button></p>
            ))}
            {card && (
              <>
                <p className="d-menu__label">Graphics memory</p>
                <div className="d-meter" role="meter" aria-valuenow={Math.round((card.used / card.total) * 100)} aria-valuemin={0} aria-valuemax={100} aria-label="Graphics memory in use"><span style={{ '--d-meter': `${Math.min(100, (card.used / card.total) * 100)}%` } as React.CSSProperties} /></div>
                <p className="d-type-caption d-text-secondary">{card.used.toFixed(1)} of {card.total.toFixed(1)} GB in use on {card.name}: Demido's models about {memory(inUse)}, everything else on this computer {Math.max(0, card.used - inUse).toFixed(1)} GB.</p>
              </>
            )}
            <p className="d-type-caption d-text-tertiary">What a model needs is as the runtime measured it. {memory(list.engine.margin_mb / 1024)} is kept free: a model that would not fit beside the others makes the one used longest ago unload first.</p>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  )
}

/** The notices, at the top of the window under its title row: that Demido is away, what was done, what failed; and over
    everything, that this browser was signed out. Drawn last in the page, so that they can stand under a call's card,
    wherever that ends (away.css). */
export function Toasts() {
  const toasts = useToasts((s) => s.toasts)
  const said = useSaid((s) => s.text)
  const failures = toasts.filter((t) => isFailure(t) && !t.leaving)
  // A notice closed under the pointer goes without a word of the pointer leaving: the others would wait for ever.
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const el = box.current
    if (el && !el.matches(':hover') && !el.contains(el.ownerDocument.activeElement)) holdToasts(false)
  }, [toasts])
  return createPortal(
    <>
      <div className="d-visually-hidden" role="status">{said}</div>
      <SignedOut />
      <div ref={box} className="d-toasts app-toasts" onPointerEnter={() => holdToasts(true)} onPointerLeave={(e) => { if (!e.currentTarget.contains(e.currentTarget.ownerDocument.activeElement)) holdToasts(false) }}
        onFocus={() => holdToasts(true)} onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) holdToasts(false) }}>
        <AwayCard />
        {failures.length > 2 && <Button size="sm" className="app-toasts__all" onClick={() => failures.forEach((t) => dismissToast(t.id))}>Close all {failures.length}</Button>}
        {toasts.map((t) => (
          <div key={t.id} className="d-toast app-toast" role={isFailure(t) ? 'alert' : undefined} data-leaving={t.leaving ? '' : undefined}>
            {t.icon ? <Icon icon={t.icon} size="sm" /> : t.glyph && <Glyph name={t.glyph} />}
            <span className="app-toast__words">{t.title && <b>{t.title}</b>}<span>{t.text}</span></span>
            {t.action && (
              <Button size="sm" onClick={() => { t.action!.run(); dismissToast(t.id) }}>
                {t.action.label}
              </Button>
            )}
            <Button size="sm" variant="ghost" iconOnly aria-label="Close" onClick={() => dismissToast(t.id)}><Icon icon={X} size="sm" /></Button>
          </div>
        ))}
      </div>
    </>,
    document.body,
  )
}
