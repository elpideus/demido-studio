/* A screen's frame: its columns, and the one row of heads across them. From the left: the app's own places (`Side`), a list
   (`Mid`), what is open (`Main`), and more about it (`details`). On the desktop the heads are the window's title bar: its
   buttons stand at the end of the row, and any head moves it. So nothing is said twice, by a bar and by a screen.

   How many columns show follows from the window's own width, never the screen's (DECISIONS I6):
     wide     everything, the details beside
     medium   the places as icons where there is a list too; the details over the page, when asked for
     narrow   one column at a time: the list, or what was opened from it, with a way back. */
import { createContext, useCallback, useContext, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState, type ReactNode, type Ref } from 'react'
import type { LucideIcon } from 'lucide-react'
import { ArrowLeft, ChevronDown, PanelRight, PanelRightClose } from 'lucide-react'
import { setSetting, useSetting } from '@/data/settings'
import { Button, ContextMenu, cx, Icon, Menu, type MenuEntry, Tip } from '@/ui'
import { useKeysHere } from '@/ui/keys'
import { Edge, remOf } from '@/ui/room'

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
/** From here on a wide window has so much room that its columns are wider too, and fewer names are cut. */
const ROOMY = 104
/** The size a width counts as, in the letters' own measure: larger letters make a window narrower. */
export const sizeOf = (width: number, rem: number): Size => (width < NARROW * rem ? 'narrow' : width < MEDIUM * rem ? 'medium' : 'wide')

/** The details, for what is not in the screen but around it. */
export interface Beside {
  open: boolean
  /** They stand over the page: the window has no room for them beside it. */
  over: boolean
  show: (on: boolean) => void
}
interface Shape {
  name: string
  size: Size
  roomy: boolean
  /** Narrow: the list is shown, and not what is open. */
  list: boolean
  showList: (on: boolean) => void
  details: (Beside & { toggle: () => void; title: string; /** The head of what is open has their button. */ inHead: boolean }) | null
  /** There is a list to go back to. */
  hasList: boolean
}
const ShapeContext = createContext<Shape | null>(null)
/** How the screen around this stands now. */
export function useScreen(): Shape {
  return useContext(ShapeContext) ?? { name: '', size: 'wide', roomy: false, list: false, showList: () => {}, details: null, hasList: false }
}

const InDetails = createContext(false)
/** Whether this is drawn in a screen's details: they have a name, and a way to shut them, already. */
export const useInDetails = () => useContext(InDetails)

/** A head: on the desktop a press on it moves the window (`data-moves`), and a right click offers what can be done with it. */
function Bar({ className, children }: { className?: string; children: ReactNode }) {
  const frame = useContext(FrameContext)
  return <ContextMenu items={frame?.menu}><header className={cx('scr__head', className)} data-moves="">{children}</header></ContextMenu>
}

/** A title in the middle of a sentence: “Ask Demido” becomes “ask Demido”, and a name in it stays one. */
const within = (title: string) => title.charAt(0).toLowerCase() + title.slice(1)

/** `name`: what its columns' widths are remembered under. `place`: what is open; when it changes, a narrow window shows it
    instead of the list, and the list again once nothing is open (it was deleted) where that is what it shows first. `start`: what a narrow window shows first. `list`: false where nothing is chosen from a list.
    The details are beside the page until the person shuts them. `detailsShut`: they come when they are asked for.
    `detailsBy="screen"`: a button of the screen's own opens them (`useScreen().details`), and the head draws none.
    `detailsRef`: for what is around the screen to show them; `onDetails` tells it when they come and go. */
export function Screen({ name, place, start = 'main', list: hasList = true, details, detailsTitle = 'Details', detailsShut = false, detailsBy = 'head', detailsRef, onDetails, className, children }: {
  name: string
  place?: string
  start?: 'list' | 'main'
  list?: boolean
  details?: ReactNode
  detailsTitle?: string
  detailsShut?: boolean
  detailsBy?: 'head' | 'screen'
  detailsRef?: Ref<Beside>
  onDetails?: (open: boolean) => void
  className?: string
  children: ReactNode
}) {
  const root = useRef<HTMLDivElement>(null)
  const frame = useContext(FrameContext)
  const [size, setSize] = useState<Size>('wide')
  const [roomy, setRoomy] = useState(false)
  const [list, showList] = useState(start === 'list')
  useLayoutEffect(() => {
    const el = root.current
    if (!el) return
    const look = () => {
      const width = el.clientWidth, rem = remOf(el)
      if (width) { setSize(sizeOf(width, rem)); setRoomy(width >= ROOMY * rem) }
    }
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
  const beside = useSetting(`ui.inspector.${name}`, !detailsShut)
  const [over, setOver] = useState(false)
  const docked = size === 'wide'
  useEffect(() => { if (docked) setOver(false) }, [docked])
  const has = Boolean(details)
  const open = has && (docked ? beside : over)
  const show = useCallback((on: boolean) => (docked ? setSetting(`ui.inspector.${name}`, on) : setOver(on)), [docked, name])
  const shape = useMemo<Shape>(() => ({ name, size, roomy, list, showList, hasList, details: has ? { open, over: !docked, show, toggle: () => show(!open), title: detailsTitle, inHead: detailsBy === 'head' } : null }), [name, size, roomy, list, hasList, has, open, docked, show, detailsTitle, detailsBy])
  useImperativeHandle(detailsRef, () => ({ open, over: !docked, show }), [open, docked, show])
  const told = useRef(open), from = useRef<Element | null>(null)
  useEffect(() => {
    if (told.current === open) return
    told.current = open
    // Shut from inside, the keyboard would be nowhere: it goes back to what opened them.
    const doc = root.current!.ownerDocument
    if (open) from.current = doc.activeElement
    else if (doc.activeElement === doc.body) (from.current as HTMLElement | null)?.focus({ preventScroll: true })
    onDetails?.(open)
  })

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
          <aside className="scr__col scr__details" aria-label={detailsTitle} tabIndex={-1} onKeyDown={(e) => { if (e.key === 'Escape' && !docked && !e.defaultPrevented) { e.preventDefault(); show(false) } }}>
            <ColumnEdge column="details" side="start" least={14} most={28} usual={17.5} roomy={20} />
            <Bar>
              <h2 className="scr__title scr__title--quiet">{detailsTitle}</h2>
              {!docked && <Button variant="ghost" size="sm" iconOnly aria-label={`Hide ${within(detailsTitle)}`} onClick={() => show(false)}><Icon icon={PanelRightClose} /></Button>}
            </Bar>
            <div className="scr__scroll scr__details-in"><InDetails value={true}>{details}</InDetails></div>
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
      <ColumnEdge column="side" least={12} most={26} usual={rail ? 13 : 16.5} roomy={rail ? 14 : 20} />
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
      <ColumnEdge column="mid" least={15} most={34} usual={21} roomy={25} />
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
  const more = main && details?.inHead ? details : null
  return (
    <Bar className={cx(main && 'scr__head--main', tall && 'scr__head--tall')}>
      {main && size === 'narrow' && hasList && (
        <Tip label="Back to the list" side="bottom"><Button variant="ghost" size="sm" iconOnly className="scr__back" aria-label="Back to the list" onClick={() => showList(true)}><Icon icon={ArrowLeft} /></Button></Tip>
      )}
      {app && <AppName {...app} level={main && !title ? 1 : 2} />}
      {lead}
      {title && <div className="scr__titles"><span className="scr__named"><h1 className="scr__title" dir="auto">{title}</h1>{menu && menu.length > 0 && <Menu trigger={<Button variant="ghost" size="sm" iconOnly className="scr__menu" aria-label={typeof title === 'string' ? `What to do with “${title}”` : 'What to do with this'}><Icon icon={ChevronDown} size="sm" /></Button>} items={menu} />}</span>{sub && <span className="scr__sub">{sub}</span>}</div>}
      <span className="scr__gap" />
      {(actions || more) && (
        <div className="scr__acts">
          {actions}
          {more && (
            <Tip label={`${more.open ? 'Hide' : 'Show'} ${within(more.title)}`} side="bottom">
              <Button variant="ghost" size="sm" iconOnly pressed={more.open} aria-expanded={more.open} aria-label={more.title} onClick={more.toggle}><Icon icon={more.open ? PanelRightClose : PanelRight} /></Button>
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

/** The edge of a column. Its width is kept for each screen. `roomy`: its usual width in a window with much room. */
function ColumnEdge({ column, side = 'end', usual, roomy: inRoom, ...rest }: { column: string; side?: 'start' | 'end'; least: number; most: number; usual: number; roomy: number }) {
  const { name, roomy } = useScreen()
  const size = { ...rest, usual: roomy ? inRoom : usual }
  return <Edge side={side} saved={`ui.width.${name}.${column}`} sets={`--scr-${column}`} on=".scr" label="Width of this column" {...size} />
}
