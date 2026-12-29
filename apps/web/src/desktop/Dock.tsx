/* The dock (DECISIONS I2, I27, I29): the apps pinned to it and those with a window open, in pages where there is no room
   for all of them, with the launcher for every app. In the bar layout the place to ask is in its middle. */
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type PointerEvent as ReactPointerEvent, type WheelEvent as ReactWheelEvent } from 'react'
import { AppWindow, ChevronDown, ChevronLeft, ChevronRight, ChevronUp, Grip, House, PanelRightOpen, SquareDashedMousePointer } from 'lucide-react'
import { allFeatures } from '@/app/registry'
import { Now } from '@/app/App'
import { useApps, watchApps } from '@/data/apps'
import { useNow } from '@/data/desk'
import { useReal } from '@/data/real-sessions'
import { useSetting } from '@/data/settings'
import { Button, ContextMenu, Icon, RailSide, Tip, type MenuEntry } from '@/ui'
import logo from '@brand/logo/demido-symbol-small.svg?raw'
import { startPointing } from './change-this'
import { AskBox, Clock, DockMark, Doing, Orb, showPanel, useHasCore, usePanel } from './demido'
import { carry, useCarried } from './drag'
import { entries, entryOf, featureOf, titleOf, type Entry } from './entries'
import { Launcher, showLauncher, useLauncher } from './launcher'
import { Bell } from './notices'
import { DOCK, pagesOf, pin, pinned, placed, unpin } from './pins'
import { close, focus, minimize, open, showDesktop, useDesk } from './store'
import { awayFromDock, useLayout, useLook } from './themes'

/** What the arrows between the pages take of the dock, with the space before them. */
const PAGER = 32
/** How far a finger goes along the dock to turn its page: more than a press that slips, less than an app's length. */
const SWIPE = 36
/** From this width on the bar has the place to ask in its middle; under it, Demido's mark opens the small window. */
export const WIDE = 1000
/** Under this length of the dock's side of the desktop, what is at its foot is in the launcher: the apps have the room. */
const SHORT = 800
/** The bar's least width at each of its sides, for what Demido does and what is loaded (`desk__corner`). */
const CORNER = 236

export function Dock() {
  const wins = useDesk((s) => s.wins)
  const sessions = useReal((s) => s.list)
  // What the dock opens goes away from the side the theme puts it on.
  const { at, side } = useLayout()
  const away = awayFromDock(side)
  const across = side === 'bottom' || side === 'top'
  const hasCore = useHasCore()
  const area = useDesk((s) => s.area)
  // In the bar layout the box to ask in is in the middle; where there is no room for it, its mark alone.
  const k = useScale()
  const wide = at === 'bar' && area.w >= WIDE * k && hasCore
  const short = (across ? area.w : area.h) < SHORT * k
  // The apps' own icons come and go with them.
  useApps((s) => s.list)
  useEffect(() => watchApps(), [])
  const said = useSetting<string>(DOCK, '')
  const launching = useLauncher((s) => s.shown)
  const unread = useNow((s) => s.now?.unread)
  const all = entries()
  const front = [...wins].filter((w) => !w.minimized && !w.out).sort((a, b) => b.z - a.z)[0]
  // A picture that was put down comes after the app's own windows, so that a press on the app gets to these.
  const mineOf = (e: Entry) => wins.filter((w) => entryOf(w, all)?.key === e.key).sort((a, b) => Number(Boolean(a.view && a.minimized)) - Number(Boolean(b.view && b.minimized)) || b.z - a.z)
  const press = (e: Entry) => {
    // What is only shown from it (a picture, a call) is no window of the app: one that was put down comes back, else the app opens.
    const all = mineOf(e), own = all.filter((w) => !w.view), mine = own.length || all.some((w) => w.minimized) ? all : []
    if (!mine.length) return void open(e.path)
    // The one in front, pressed again, goes down to the dock, as a taskbar's does.
    if (front && mine[0].id === front.id && !mine[0].minimized) return minimize(mine[0].id)
    focus(mine[0].id)
  }

  // Those pinned, then those only open; while one is carried, it is already where it would be put.
  const own = pinned(all, said)
  const carried = useCarried((s) => s.key), over = useCarried((s) => s.at)
  const indexOf = (o: NonNullable<typeof over>, key: string) => {
    const rest = own.filter((k) => k !== key)
    if (o === 'end') return rest.length
    const n = rest.indexOf(o.key)
    return n < 0 ? rest.length : n + (o.after ? 1 : 0)
  }
  const keys = carried && over ? placed(own, carried, indexOf(over, carried)) : own
  const byKey = new Map(all.map((e) => [e.key, e]))
  const onDock = keys.map((k) => byKey.get(k)!)
  const alsoOpen = all.filter((e) => !keys.includes(e.key) && mineOf(e).length)
  const list = [...onDock, ...alsoOpen]
  // As Demido has them, by group with a line between; in an order of the person's own, one row.
  const inOrder = keys.every((k, i) => i === 0 || all.indexOf(byKey.get(keys[i - 1])!) < all.indexOf(byKey.get(k)!))
  const groupOf = (e: Entry) => (alsoOpen.includes(e) ? 'open' : inOrder ? featureOf(e.app)?.group : 'pinned')

  const nav = useRef<HTMLElement>(null)
  const { item, boxes } = useRoom(nav, wide ? 'bar' : at === 'panel' ? 'middle' : 'whole', across)
  const pages = pagesOf(list, groupOf, { item, boxes, pager: PAGER })
  const [chosen, setChosen] = useState(0)
  const [way, setWay] = useState<'on' | 'back'>('on')
  const page = Math.min(chosen, pages.length - 1)
  const turn = (by: number) => { const to = Math.min(pages.length - 1, Math.max(0, page + by)); if (to !== page) { setWay(by > 0 ? 'on' : 'back'); setChosen(to) } }
  const pageOf = (key: string | undefined) => pages.findIndex((p) => p.flat().some((e) => e.key === key))
  // The app that comes to the front is shown, on whichever page it is, and also when the pages are others by the room there is.
  const frontKey = front && entryOf(front, all)?.key
  useEffect(() => { const to = pageOf(frontKey); if (to >= 0 && to !== page) { setWay(to > page ? 'on' : 'back'); setChosen(to) } }, [frontKey, boxes]) // eslint-disable-line react-hooks/exhaustive-deps
  /** `at`: when it last turned the page; `last`: when it last moved. A touchpad sends many small steps, a wheel a few large ones. */
  const wheel = useRef({ sum: 0, at: 0, last: 0 })
  const onWheel = (e: ReactWheelEvent) => {
    // The box to ask in keeps the wheel only while it has lines of its own to scroll.
    const box = (e.target as Element).closest('textarea')
    if (pages.length < 2 || (box && box.scrollHeight > box.clientHeight + 2)) return
    const w = wheel.current, now = performance.now()
    if (now - w.last > 400) w.sum = 0
    w.last = now
    w.sum += Math.abs(e.deltaY) > Math.abs(e.deltaX) ? e.deltaY : e.deltaX
    if (Math.abs(w.sum) >= 40 && now - w.at > 160) { turn(w.sum > 0 ? 1 : -1); w.sum = 0; w.at = now }
  }
  // By keyboard: Page Up and Page Down turn the page, the arrows go along the apps and on to the next page; what is in
  // use is never lost with the page that went.
  const goOn = useRef<'first' | 'last' | null>(null)
  const marks = () => [...(nav.current?.querySelectorAll<HTMLElement>('.dock__item[data-key]') ?? [])]
  useLayoutEffect(() => { const to = goOn.current; goOn.current = null; if (to) marks().at(to === 'first' ? 0 : -1)?.focus() }, [page])
  const onKeys = (e: ReactKeyboardEvent) => {
    // Not what is typed in the box to ask in, nor the keys of an app's menu, which reach here through React only.
    if (!nav.current?.contains(e.target as Element) || (e.target as Element).closest('textarea, input') || e.ctrlKey || e.altKey || e.metaKey) return
    const by = ({ PageDown: 1, PageUp: -1, [across ? 'ArrowRight' : 'ArrowDown']: 1, [across ? 'ArrowLeft' : 'ArrowUp']: -1 } as Record<string, number>)[e.key]
    if (!by) return
    e.preventDefault()
    const all = marks(), at = all.indexOf(document.activeElement as HTMLElement)
    if (e.key.startsWith('Arrow') && at >= 0 && all[at + by]) return all[at + by].focus()
    const to = page + by
    if (to < 0 || to >= pages.length || (e.key.startsWith('Arrow') && at < 0)) return
    goOn.current = e.key === 'ArrowUp' || e.key === 'ArrowLeft' ? 'last' : 'first'
    turn(by)
  }
  // A finger moved along the dock turns the page, once for each time it is put down. It turns under the finger, not only
  // when it is lifted; moved across the dock, or in the box to ask in, it is no swipe.
  const swipe = useRef<{ x: number; y: number } | null>(null)
  const onSwipe = (e: ReactPointerEvent) => {
    const s = swipe.current
    if (!s) return
    const x = e.clientX - s.x, y = e.clientY - s.y, [along, beside] = across ? [x, y] : [y, x]
    if (Math.abs(along) < SWIPE || Math.abs(along) < Math.abs(beside)) return
    swipe.current = null
    turn(along < 0 ? 1 : -1)
  }

  const where = at === 'bar' ? 'bar' : 'dock'
  const menu = (e: Entry): MenuEntry[] => {
    const mine = mineOf(e), n = own.indexOf(e.key)
    return [
      { label: 'New window', onSelect: () => void open(e.path, { fresh: true }) },
      { kind: 'sep' },
      n >= 0 ? { label: `Unpin from the ${where}`, onSelect: () => unpin(all, said, e.key) } : { label: `Pin to the ${where}`, onSelect: () => pin(all, said, e.key) },
      ...(n > 0 ? [{ label: 'Move earlier', onSelect: () => pin(all, said, e.key, n - 1) }] : []),
      ...(n >= 0 && n < own.length - 1 ? [{ label: 'Move later', onSelect: () => pin(all, said, e.key, n + 1) }] : []),
      ...(mine.length ? [{ kind: 'sep' as const }, ...mine.map((w) => ({ label: titleOf(w, sessions), onSelect: () => focus(w.id) })), { label: mine.length > 1 ? `Close all ${mine.length}` : 'Close', danger: true, onSelect: () => mine.forEach((w) => close(w.id)) }] : []),
    ]
  }
  const drop = (key: string) => (o: NonNullable<typeof over>) => pin(all, said, key, indexOf(o, key))
  const countOf = (e: Entry) => unread?.[e.app === 'email' ? 'mail' : e.key.replace('messages/', '')] ?? 0

  const drawn = (part: Entry[] = []) => {
    const groups: Entry[][] = []
    part.forEach((e, i) => { if (i > 0 && groupOf(e) === groupOf(part[i - 1])) groups[groups.length - 1].push(e); else groups.push([e]) })
    return groups.map((g) => (
      <div key={g[0].key} className="dock__group">
        {g.map((e) => {
          const mine = mineOf(e), n = countOf(e)
          return (
            <ContextMenu key={e.key} items={menu(e)}>
              <Tip side={away} label={[e.title, mine.length > 1 && `${mine.length} windows`, n > 0 && `${n} unread`].filter(Boolean).join(' · ')}>
                <button type="button" className="dock__item" data-key={e.key} aria-label={n > 0 ? `${e.title}, ${n} unread` : e.title} data-open={mine.length ? '' : undefined} data-front={front && mine.some((w) => w.id === front.id) ? '' : undefined} data-many={mine.length > 1 ? '' : undefined} data-carried={carried === e.key ? '' : undefined} onPointerDown={(ev) => carry(ev, e.key, e.icon, drop(e.key))} onClick={() => press(e)}>
                  <Icon icon={e.icon} size="lg" />
                  {n > 0 && <span className="dock__n">{n > 99 ? '99+' : n}</span>}
                </button>
              </Tip>
            </ContextMenu>
          )
        })}
      </div>
    ))
  }
  const shown = pages[page] ?? []
  const elsewhere = (from: number, to: number) => pages.slice(from, to).flat(2).some((e) => countOf(e) > 0)
  const start = (
    <Tip side={away} label="Search, and all apps (Ctrl+K)">
      <button type="button" className="dock__item" data-launcher="" aria-label="Search, and all apps" aria-expanded={launching} aria-haspopup="dialog" onClick={() => showLauncher(!launching)}><Icon icon={Grip} size="lg" /></button>
    </Tip>
  )
  const desk = <ShowDesktop side={away} />
  const pager = pages.length > 1 && (
    <div className="dock__pager" role="group" aria-label={`Page ${page + 1} of ${pages.length}`}>
      <button type="button" aria-label="Page before" aria-disabled={page === 0} data-news={elsewhere(0, page) ? '' : undefined} onClick={() => turn(-1)}><Icon icon={across ? ChevronUp : ChevronLeft} size="sm" /></button>
      <button type="button" aria-label="Next page" aria-disabled={page === pages.length - 1} data-news={elsewhere(page + 1, pages.length) ? '' : undefined} onClick={() => turn(1)}><Icon icon={across ? ChevronDown : ChevronRight} size="sm" /></button>
    </div>
  )
  // With pages the bar keeps its length, so that nothing moves under the mouse as they turn.
  const steady = wide && pages.length > 1 ? { inlineSize: boxes[1] * k } : undefined
  const items = (part: Entry[] | undefined, box: number) => <div key={`${page}-${box}`} className="dock__items" data-way={pages.length > 1 ? way : undefined}>{drawn(part)}</div>
  return (
    <RailSide.Provider value={away}>
    {wide && <div className="desk__corner" data-at="start"><Doing most={1} line /></div>}
    <nav className="dock" ref={nav} aria-label="Demido Studio" onWheel={onWheel}
      onPointerDown={(e) => { swipe.current = e.pointerType === 'touch' && e.isPrimary !== false && !(e.target as Element).closest('textarea') ? { x: e.clientX, y: e.clientY } : null }}
      onPointerMove={onSwipe} onPointerUp={() => { swipe.current = null }} onPointerCancel={() => { swipe.current = null }}
      onKeyDown={onKeys}>
      {wide ? (
        <>
          <div className="dock__side" style={steady}>{start}{desk}{items(shown[0], 0)}</div>
          <AskBox place="bar" lead={<Orb size="1.75rem" />} />
          <div className="dock__side" style={steady}>{items(shown[1], 1)}{pager}</div>
        </>
      ) : (
        <>
          {at !== 'panel' && (hasCore ? <DockMark side={away} /> : <span className="dock__brand" aria-hidden="true" dangerouslySetInnerHTML={{ __html: logo }} />)}
          {start}
          {desk}
          {items(shown.flat(), 0)}
          {pager}
          {at !== 'panel' && hasCore && <Bell />}
          {at !== 'panel' && !short && <DockFoot side={away} />}
        </>
      )}
    </nav>
    {wide && <div className="desk__corner" data-at="end"><DockFoot side={away} bell /></div>}
    {launching && <Launcher all={all} pinnedKeys={own} menu={(e) => menu(e as Entry)} onOpen={(e) => { const mine = mineOf(e as Entry).filter((w) => !w.view); if (mine.length) focus(mine[0].id); else open(e.path) }} onDrag={(ev, e) => carry(ev, e.key, e.icon, drop(e.key), () => showLauncher(false))} go={(path, how) => void open(path, how)} foot={short ? <DockFoot side="top" /> : null} />}
    </RailSide.Provider>
  )
}

/** How large the text is, and with it every size of the window: 1 at 100%. */
const useScale = () => useSetting<number>('appearance.textSize', 100) / 100

/** How long the dock's boxes for apps can be, and how long one app is: measured from the desktop and from what else is
    on the dock, never from the apps themselves, so that it does not change with them. */
function useRoom(nav: React.RefObject<HTMLElement | null>, kind: 'bar' | 'middle' | 'whole', across: boolean): { item: number; boxes: number[] } {
  const [room, setRoom] = useState<{ item: number; boxes: number[] }>({ item: 40, boxes: kind === 'bar' ? [400, 400] : [800] })
  const area = useDesk((s) => s.area)
  const k = useScale()
  const [, again] = useState(0)
  useLook((s) => s.theme)
  // The dock's own sizes change after a theme or a text size is drawn, not as it is chosen.
  useEffect(() => {
    const mark = nav.current?.querySelector('[data-launcher]')
    if (!mark) return
    const sees = new ResizeObserver(() => again((n) => n + 1))
    sees.observe(mark)
    return () => sees.disconnect()
  }, [nav, kind])
  useLayoutEffect(() => {
    const el = nav.current
    if (!el) return
    // Its exact width: a rounded one is wrong by several pixels over twenty apps.
    const mark = el.querySelector('[data-launcher]')
    const item = (mark && parseFloat(getComputedStyle(mark).width)) || 40 * k
    const box = [...el.querySelectorAll<HTMLElement>('.dock__items')]
    const pager = el.querySelector('.dock__pager') ? PAGER * k : 0
    let boxes: number[]
    // Exact as well: rounded, what is beside the apps differs by a pixel from page to page, and where that pixel decides
    // how many fit the dock never came to rest and took the whole window with it.
    const wide = (e: HTMLElement) => e.getBoundingClientRect().width
    if (kind === 'whole') boxes = [(across ? wide(box[0]) : box[0].getBoundingClientRect().height) + pager]
    else if (kind === 'middle') boxes = [area.w - (wide(el) - wide(box[0])) + pager]
    else {
      const s = getComputedStyle(el), gap = parseFloat(s.columnGap) || 0, desk = parseFloat(getComputedStyle(el.parentElement!).columnGap) || 0
      const half = (area.w - 2 * (CORNER * k + desk) - parseFloat(s.paddingLeft) - parseFloat(s.paddingRight) - 2 * gap - (el.querySelector<HTMLElement>('.me-askbox')?.offsetWidth ?? 400)) / 2
      // The launcher and "Show the desktop" are at its start.
      boxes = [half - 2 * (item + 8 * k), half]
    }
    // In the sizes of a text of 100%, which is what `pagesOf` counts in.
    boxes = boxes.map((b) => b / k)
    const one = item / k
    if (one !== room.item || boxes.length !== room.boxes.length || boxes.some((b, i) => Math.abs(b - room.boxes[i]) > 0.5)) setRoom({ item: one, boxes })
  })
  return room
}

/** Puts every window down, so that the home screen is seen, and brings them back: what Ctrl+Alt+D does, to press. */
function ShowDesktop({ side }: { side: ReturnType<typeof awayFromDock> }) {
  const up = useDesk((s) => s.wins.some((w) => !w.minimized && !w.out))
  const none = useDesk((s) => !s.wins.some((w) => !w.out))
  const says = up || none ? 'Show the desktop' : 'Bring the windows back'
  return (
    <Tip side={side} label={`${says} (Ctrl+Alt+D)`}>
      <button type="button" className="dock__item" aria-label={says} aria-disabled={none} onClick={showDesktop}><Icon icon={up || none ? House : AppWindow} size="lg" /></button>
    </Tip>
  )
}

/** What is at the dock's foot: "Change this", what is loaded, the version. The side layout has them in its bar on top. */
function DockFoot({ side, bell }: { side: ReturnType<typeof awayFromDock>; bell?: boolean }) {
  return (
    <div className="dock__foot">
      {bell && <Bell />}
      <Tip side={side} label="Change this · point at a part of the window and say how it should change (Ctrl+Shift+E)">
        <button type="button" className="dock__item" aria-label="Change this" onClick={startPointing}>
          <Icon icon={SquareDashedMousePointer} size="lg" />
        </button>
      </Tip>
      <Now />
      {allFeatures().map((f) => (f.rail ? <f.rail key={f.id} /> : null))}
    </div>
  )
}

/** The side layout's bar on top: what is in front, what is loaded, the time, and the panel's switch. */
export function TopBar() {
  const hasCore = useHasCore()
  const wins = useDesk((s) => s.wins)
  const sessions = useReal((s) => s.list)
  const shown = usePanel()
  const k = useScale()
  const short = useDesk((s) => s.area.w < SHORT * k)
  const front = [...wins].filter((w) => !w.minimized && !w.out).sort((a, b) => b.z - a.z)[0]
  return (
    <RailSide.Provider value="bottom">
      <header className="topbar">
        <span className="dock__brand" aria-hidden="true" dangerouslySetInnerHTML={{ __html: logo }} />
        <b>{front ? titleOf(front, sessions) : 'Demido'}</b>
        <span className="app-spacer" />
        {!short && <DockFoot side="bottom" />}
        {hasCore && <Bell />}
        <Clock />
        {!shown && <Tip side="bottom" label="Show Demido's panel (Ctrl+J)"><Button variant="ghost" size="sm" iconOnly aria-label="Show Demido's panel" onClick={() => showPanel(true)}><Icon icon={PanelRightOpen} size="sm" /></Button></Tip>}
      </header>
    </RailSide.Provider>
  )
}
