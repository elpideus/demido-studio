/* A screen's frame: its columns, and the one row of heads across them. From the left: the app's own places (`Side`), a list
   (`Mid`), what is open (`Main`), and more about it (`details`). On the desktop the heads are the window's title bar: its
   buttons stand at the end of the row, and any head moves it. So nothing is said twice, by a bar and by a screen.

   How many columns show follows from the window's own width, never the screen's (DECISIONS I6):
     wide     everything, the details beside
     medium   the places as icons where there is a list too; the details over the page, when asked for
     narrow   one column at a time: the list, or what was opened from it, with a way back. */
import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react'
import type { LucideIcon } from 'lucide-react'
import { ArrowLeft, ChevronDown, PanelRight, PanelRightClose } from 'lucide-react'
import { setSetting, useSetting } from '@/data/settings'
import { Button, ContextMenu, cx, Icon, Menu, type MenuEntry, Tip } from '@/ui'
import { useKeysHere } from '@/ui/keys'

/** What the window around a screen gives it. `null` where there is none (the classic view). */
export interface Frame {
  /** A screen with heads of its own says so for as long as it is shown: the window then draws no bar over it. */
  claim: () => () => void
  /** What can be done with the window: the menu of its name. */
  menu: MenuEntry[]
}
export const FrameContext = createContext<Frame | null>(null)

export type Size = 'narrow' | 'medium' | 'wide'
const NARROW = 44, MEDIUM = 68
/** The size a width counts as, in the letters' own measure: larger letters make a window narrower. */
export const sizeOf = (width: number, rem: number): Size => (width < NARROW * rem ? 'narrow' : width < MEDIUM * rem ? 'medium' : 'wide')

interface Shape {
  name: string
  size: Size
  /** Narrow: the list is shown, and not what is open. */
  list: boolean
  showList: (on: boolean) => void
  details: { open: boolean; toggle: () => void; title: string } | null
  /** There is a list to go back to. */
  hasList: boolean
}
const ShapeContext = createContext<Shape | null>(null)
/** How the screen around this stands now. */
export function useScreen(): Shape {
  return useContext(ShapeContext) ?? { name: '', size: 'wide', list: false, showList: () => {}, details: null, hasList: false }
}

/** A head: on the desktop a press on it moves the window (`data-moves`), and a right click offers what can be done with it. */
function Bar({ className, children }: { className?: string; children: ReactNode }) {
  const frame = useContext(FrameContext)
  return <ContextMenu items={frame?.menu}><header className={cx('scr__head', className)} data-moves="">{children}</header></ContextMenu>
}

const remOf = (el: Element) => parseFloat(getComputedStyle(el.ownerDocument.documentElement).fontSize) || 16

/** `name`: what its columns' widths are remembered under. `place`: what is open; when it changes, a narrow window shows it
    instead of the list, and the list again once nothing is open (it was deleted) where that is what it shows first. `start`: what a narrow window shows first. `list`: false where nothing is chosen from a list. */
export function Screen({ name, place, start = 'main', list: hasList = true, details, detailsTitle = 'Details', className, children }: {
  name: string
  place?: string
  start?: 'list' | 'main'
  list?: boolean
  details?: ReactNode
  detailsTitle?: string
  className?: string
  children: ReactNode
}) {
  const root = useRef<HTMLDivElement>(null)
  const frame = useContext(FrameContext)
  const [size, setSize] = useState<Size>('wide')
  const [list, showList] = useState(start === 'list')
  useLayoutEffect(() => {
    const el = root.current
    if (!el) return
    const look = () => { if (el.clientWidth) setSize(sizeOf(el.clientWidth, remOf(el))) }
    look()
    const seen = new ResizeObserver(look)
    seen.observe(el)
    return () => seen.disconnect()
  }, [])
  useLayoutEffect(() => frame?.claim(), [frame?.claim])
  const was = useRef(place)
  useEffect(() => {
    if (was.current === place) return
    was.current = place
    showList(place === undefined && start === 'list')
  }, [place, start])

  // Beside the page they stay as the person left them; over it they come when asked for, and go again.
  const beside = useSetting(`ui.inspector.${name}`, true)
  const [over, setOver] = useState(false)
  const docked = size === 'wide'
  useEffect(() => { if (docked) setOver(false) }, [docked])
  const has = Boolean(details)
  const open = has && (docked ? beside : over)
  const toggle = useCallback(() => (docked ? setSetting(`ui.inspector.${name}`, !beside) : setOver((o) => !o)), [docked, beside, name])
  const shape = useMemo<Shape>(() => ({ name, size, list, showList, hasList, details: has ? { open, toggle, title: detailsTitle } : null }), [name, size, list, hasList, has, open, toggle, detailsTitle])

  // F6 goes from one column to the next, as in every program with several.
  useKeysHere(root, true, (e) => {
    if (e.key !== 'F6' || e.ctrlKey || e.altKey || e.metaKey) return
    const columns = [...root.current!.querySelectorAll<HTMLElement>(':scope > .scr__col')].filter((c) => c.offsetParent !== null || c.getClientRects().length)
    if (columns.length < 2) return
    e.preventDefault()
    const at = columns.findIndex((c) => c.contains(e.target as Node))
    const next = columns[(at + (e.shiftKey ? -1 : 1) + columns.length) % columns.length]!
    // Where one is in it, else where one writes or searches, else whatever comes first under its head.
    const into = ['[aria-current]:not([aria-current="false"])', '.d-composer__input', '.d-find input', ':scope > :not(.scr__head) :is(a[href], button, input, textarea, [tabindex="0"]):not([disabled])', 'button:not([disabled])'].reduce<HTMLElement | null>((found, s) => found ?? next.querySelector<HTMLElement>(s), null)
    ;(into ?? next).focus()
  })

  return (
    <ShapeContext.Provider value={shape}>
      <div ref={root} className={cx('scr', className)} data-size={size} data-list={size === 'narrow' && hasList && list ? '' : undefined} data-details={open ? (docked ? 'beside' : 'over') : undefined}>
        {children}
        {open && (
          <aside className="scr__col scr__details" aria-label={detailsTitle} tabIndex={-1} onKeyDown={(e) => { if (e.key === 'Escape' && !docked && !e.defaultPrevented) { e.preventDefault(); setOver(false) } }}>
            <Edge column="details" least={14} most={28} usual={17.5} from="right" />
            <Bar>
              <h2 className="scr__title scr__title--quiet">{detailsTitle}</h2>
              {!docked && <Button variant="ghost" size="sm" iconOnly aria-label={`Hide ${detailsTitle.toLowerCase()}`} onClick={() => setOver(false)}><Icon icon={PanelRightClose} /></Button>}
            </Bar>
            <div className="scr__scroll scr__details-in">{details}</div>
          </aside>
        )}
      </div>
    </ShapeContext.Provider>
  )
}

/* ───────── the columns ───────── */

/** The app's own places at the left: its name (the window's menu is behind it), what can be made here, a search box, and its
    tabs or its list. `rail`: beside a list, a window that is not wide shows it as icons. */
export function Side({ icon, title, actions, find, foot, rail, children, label }: { icon: LucideIcon; title: string; actions?: ReactNode; find?: ReactNode; foot?: ReactNode; rail?: boolean; children: ReactNode; label?: string }) {
  return (
    <nav className="scr__col scr__side" data-rail={rail ? '' : undefined} aria-label={label ?? title} tabIndex={-1}>
      <Head app={{ icon, title }} actions={actions} />
      {find && <div className="scr__find">{find}</div>}
      <div className="scr__scroll scr__list">{children}</div>
      {foot && <div className="scr__foot">{foot}</div>}
      <Edge column="side" least={12} most={26} usual={rail ? 13 : 16.5} />
    </nav>
  )
}

/** The list between the app's places and what is open: mail of a folder, chats of a server. */
export function Mid({ find, title, actions, children, label, foot }: { find?: ReactNode; title?: ReactNode; actions?: ReactNode; children: ReactNode; label: string; foot?: ReactNode }) {
  return (
    <section className="scr__col scr__mid" aria-label={label} tabIndex={-1}>
      <Bar>
        {title && <h2 className="scr__title">{title}</h2>}
        {find && <div className="scr__find">{find}</div>}
        {actions && <div className="scr__acts">{actions}</div>}
      </Bar>
      <div className="scr__scroll scr__list">{children}</div>
      {foot && <div className="scr__foot">{foot}</div>}
      <Edge column="mid" least={15} most={34} usual={21} />
    </section>
  )
}

/** What is open. `flush`: what is inside scrolls by itself (a conversation, a chart, a page of the web). `app`: a screen with
    no places at the left has its name here. `menu`: what can be done with what is open, behind the arrow after its name. */
export function Main({ app, title, menu, sub, lead, actions, flush, children, tall, below }: { app?: { icon: LucideIcon; title: string }; title?: ReactNode; menu?: MenuEntry[]; sub?: ReactNode; lead?: ReactNode; actions?: ReactNode; flush?: boolean; children: ReactNode; tall?: boolean; below?: ReactNode }) {
  return (
    <main className="scr__col scr__main" tabIndex={-1}>
      <Head app={app} title={title} menu={menu} sub={sub} lead={lead} actions={actions} tall={tall} main />
      {below}
      {flush ? <div className="scr__flush">{children}</div> : <div className="scr__scroll scr__page">{children}</div>}
    </main>
  )
}

/* ───────── a head ───────── */

function Head({ app, title, menu, sub, lead, actions, tall, main }: { app?: { icon: LucideIcon; title: string }; title?: ReactNode; menu?: MenuEntry[]; sub?: ReactNode; lead?: ReactNode; actions?: ReactNode; tall?: boolean; main?: boolean }) {
  const { size, details, hasList, showList } = useScreen()
  return (
    <Bar className={cx(main && 'scr__head--main', tall && 'scr__head--tall')}>
      {main && size === 'narrow' && hasList && (
        <Tip label="Back to the list" side="bottom"><Button variant="ghost" size="sm" iconOnly className="scr__back" aria-label="Back to the list" onClick={() => showList(true)}><Icon icon={ArrowLeft} /></Button></Tip>
      )}
      {app && <AppName {...app} level={main && !title ? 1 : 2} />}
      {lead}
      {title && <div className="scr__titles"><span className="scr__named"><h1 className="scr__title" dir="auto">{title}</h1>{menu && menu.length > 0 && <Menu trigger={<Button variant="ghost" size="sm" iconOnly className="scr__menu" aria-label={typeof title === 'string' ? `What to do with “${title}”` : 'What to do with this'}><Icon icon={ChevronDown} size="sm" /></Button>} items={menu} />}</span>{sub && <span className="scr__sub">{sub}</span>}</div>}
      <span className="scr__gap" />
      {(actions || (main && details)) && (
        <div className="scr__acts">
          {actions}
          {main && details && (
            <Tip label={details.open ? `Hide ${details.title.toLowerCase()}` : `Show ${details.title.toLowerCase()}`} side="bottom">
              <Button variant="ghost" size="sm" iconOnly pressed={details.open} aria-expanded={details.open} aria-label={details.title} onClick={details.toggle}><Icon icon={details.open ? PanelRightClose : PanelRight} /></Button>
            </Tip>
          )}
        </div>
      )}
    </Bar>
  )
}

/** The app's name, once in each window. On the desktop it opens what can be done with the window. */
function AppName({ icon, title, level }: { icon: LucideIcon; title: string; level: 1 | 2 }) {
  const frame = useContext(FrameContext)
  const H = level === 1 ? 'h1' : 'h2'
  const name = <><Icon icon={icon} /><H className="scr__title">{title}</H></>
  if (!frame) return <span className="scr__app">{name}</span>
  return <Menu trigger={<button type="button" className="scr__app" aria-label={`${title}: what to do with this window`}>{name}<Icon icon={ChevronDown} size="sm" /></button>} items={frame.menu} />
}

/* ───────── the edge between two columns ───────── */

/** Drawn along a column's edge: dragged, or moved with the arrows, it makes the column wider or narrower. A double press puts
    it back. Kept for each screen. In `rem`, so larger letters keep their room. */
function Edge({ column, least, most, usual, from = 'left' }: { column: string; least: number; most: number; usual: number; from?: 'left' | 'right' }) {
  const { name } = useScreen()
  const key = `ui.width.${name}.${column}`
  const kept = useSetting<number>(key, usual)
  const width = Math.min(most, Math.max(least, Number(kept) || usual))
  const edge = useRef<HTMLDivElement>(null)
  const way = from === 'left' ? 1 : -1
  const put = (rem: number) => edge.current?.closest<HTMLElement>('.scr')?.style.setProperty(`--scr-${column}`, `${rem}rem`)
  useLayoutEffect(() => { put(width) }, [width, column])
  const keep = (rem: number) => { const w = Math.round(Math.min(most, Math.max(least, rem)) * 4) / 4; put(w); setSetting(key, w === usual ? undefined : w) }

  const grab = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return
    e.preventDefault()
    e.stopPropagation()
    const el = e.currentTarget, rem = remOf(el), from = e.clientX
    const rtl = getComputedStyle(el).direction === 'rtl' ? -1 : 1
    let now = width
    el.setPointerCapture(e.pointerId)
    el.setAttribute('data-held', '')
    const move = (ev: globalThis.PointerEvent) => { now = Math.min(most, Math.max(least, width + ((ev.clientX - from) / rem) * way * rtl)); put(now) }
    const end = () => {
      el.removeEventListener('pointermove', move)
      el.removeEventListener('lostpointercapture', end)
      el.removeAttribute('data-held')
      if (now !== width) keep(now)
    }
    el.addEventListener('pointermove', move)
    // However the pointer goes, the drag ends with it.
    el.addEventListener('lostpointercapture', end)
  }
  const press = (e: KeyboardEvent) => {
    const by = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
    if (by) { e.preventDefault(); keep(width + by * way) }
    else if (e.key === 'Home') { e.preventDefault(); keep(least) }
    else if (e.key === 'End') { e.preventDefault(); keep(most) }
  }
  return (
    <div ref={edge} className="scr__edge" data-from={from} role="separator" aria-orientation="vertical" aria-label="Width of this column" tabIndex={0}
      aria-valuenow={Math.round(width)} aria-valuemin={least} aria-valuemax={most} onPointerDown={grab} onKeyDown={press} onDoubleClick={() => keep(usual)} />
  )
}

/** Moves a column's widths into place before it is drawn the first time (used where a screen is only being loaded). */
export const widthStyle = (side: number): CSSProperties => ({ '--scr-side': `${side}rem` }) as CSSProperties
