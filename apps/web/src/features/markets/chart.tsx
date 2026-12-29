/* The chart: what can be done on it. The wheel zooms around the pointer, dragging moves through time, dragging an axis
   stretches it, and the drawing tools draw on the price area; a drawing or an alert is taken hold of and moved. What stands
   still is in scene.tsx, the drawings are in shapes.tsx.

   Places are positions in the whole kept history (`all`), so drawings stay put when one zooms or moves. */
import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode, type RefObject } from 'react'
import { Eye, EyeOff, Plus, X as Cross } from 'lucide-react'
import { Icon, MenuAt, cx, type MenuEntry, type MenuPlace } from '@/ui'
import { byKey } from '@/ui/keys'
import { candleTime, weekday } from '@/ui/format'
import { fmt, percent, volume, type ChartType } from './kept'
import { heikin, type Candle, type Line, type Timeframe } from './plot'
import { AFTER, holdView, pricesOf, rangeOf, TIME, type Range, type Scale, type View } from './scale'
import { Scene, Tag, type Compared, type Mark, type Plotted, type Shown, type Space } from './scene'
import { DrawingShape, moved, ONCE, type Drawing, type Point, type Shape, type Tool } from './shapes'

export type { Compared, Mark, Shown }

/** What the window can have the chart do. */
export interface ChartHandle {
  /** Shows what came since then, or everything. */
  since: (from: number | null) => void
  /** Brings a moment to the middle. False: the chart does not go that far back. */
  goTo: (time: number) => boolean
  /** Back to how it opens. */
  reset: () => void
  /** The price axis follows the candles again. */
  follow: () => void
  svg: () => SVGSVGElement | null
}

interface Props {
  /** The whole kept history. */
  all: Candle[]
  /** When each candle began (ms), for the time axis in the person's own time. */
  times: number[]
  tf: Timeframe
  type: ChartType
  /** Rising candles are drawn hollow. */
  hollow: boolean
  /** Equal steps are equal percents. */
  log: boolean
  shown: Shown[]
  tool: Tool
  onTool: (t: Tool) => void
  drawings: Drawing[]
  onDrawings: (d: Drawing[]) => void
  hideDrawings: boolean
  alerts: { id: string; price: number }[]
  /** Where alerts can be set: without it, the chart offers none. */
  onAlert?: (price: number) => void
  onAlertPick: (id: string) => void
  onAlertMove: (id: string, price: number) => void
  title: string
  /** Said under the prices: that they are not the newest. */
  note?: ReactNode
  onHide: (key: string) => void
  onRemove: (key: string) => void
  /** A strategy's orders, by candle. */
  marks?: Mark[]
  /** Other symbols over this one: the price axis then says how far each moved, in percent. */
  compare?: Compared[]
  onUncompare?: (key: string) => void
  /** Brings a candle into view (a trade picked in the list); `at` changes each time it is asked. */
  focus?: { i: number; at: number } | null
  /** Opens showing what came since then. */
  since?: number | null
  /** The person moved or zoomed it. */
  onMoved?: () => void
  /** Whether the price axis follows the candles, whenever that changes. */
  onFollows?: (on: boolean) => void
  handle?: RefObject<ChartHandle | null>
  /** Whether the keyboard was on the chart before this one, of another symbol or timeframe: it is on this one then. */
  held?: RefObject<boolean>
  /** What the right click offers, at a price. */
  menu?: (price: number) => MenuEntry[]
  /** A letter typed on the chart: the start of a symbol's name. */
  onLetter?: (letter: string) => void
}

function useSize<T extends HTMLElement>() {
  const ref = useRef<T>(null)
  const [size, setSize] = useState({ w: 0, h: 0 })
  useEffect(() => {
    if (!ref.current) return
    const ro = new ResizeObserver(([e]) => e && setSize({ w: Math.floor(e.contentRect.width), h: Math.floor(e.contentRect.height) }))
    ro.observe(ref.current)
    return () => ro.disconnect()
  }, [])
  return [ref, size] as const
}

function LegendRow({ name, colour, value, hidden, onHide, onRemove, removes }: { name: string; colour: string; value: string; hidden?: boolean; onHide?: () => void; onRemove?: () => void; removes: string }) {
  return (
    <div className="mk__row" data-hidden={hidden ? '' : undefined}>
      <span className="mk__dot" style={{ background: colour }} />
      <span className="mk__row-name">{name}</span>
      <span className="mk__row-value">{hidden ? 'hidden' : value}</span>
      {onHide && <button type="button" className="mk__mini" aria-label={`${hidden ? 'Show' : 'Hide'} ${name}`} onClick={onHide}><Icon icon={hidden ? EyeOff : Eye} size="sm" /></button>}
      {onRemove && <button type="button" className="mk__mini" aria-label={`${removes} ${name}`} onClick={onRemove}><Icon icon={Cross} size="sm" /></button>}
    </div>
  )
}
const colourOf = (p: Plotted) => p.plot.lines?.[0]?.color ?? p.plot.band?.color ?? 'var(--mk-gray)'

type Held =
  | { kind: 'move'; x: number; y: number; end: number; range: Range | null }
  | { kind: 'price'; y: number; range: Range }
  | { kind: 'time'; x: number; view: View }
  | { kind: 'drawing'; part: 'a' | 'b' | 'all'; from: Point; was: Drawing }
  | { kind: 'alert'; id: string; y: number }

/** How many candles are shown at first: as many as the person last had. */
let usual = 120

export function Chart({ all, tf, type, hollow, log, shown, tool, onTool, drawings, onDrawings, hideDrawings, alerts, onAlert, onAlertPick, onAlertMove, title, note, onHide, onRemove, times, marks = NO_MARKS, compare = NO_COMPARED, onUncompare, focus, since, onMoved, onFollows, handle, held: keyboard, menu, onLetter }: Props) {
  const id = useId().replace(/[^\w-]/g, '')
  const [box, size] = useSize<HTMLDivElement>()
  const viewSince = (from: number | null): View => {
    const at = from == null ? 0 : Math.max(0, times.findIndex((t) => t >= from))
    return holdView(all.length + AFTER, all.length - at + AFTER, all.length)
  }
  const [view, setView] = useState<View>(() => (since !== undefined ? viewSince(since) : holdView(all.length + AFTER, usual, all.length)))
  const [range, setRange] = useState<Range | null>(null)
  const [hover, setHover] = useState<{ x: number; y: number } | null>(null)
  const [draft, setDraft] = useState<{ type: Shape | 'measure'; a: Point; b: Point } | null>(null)
  const [measure, setMeasure] = useState<{ a: Point; b: Point } | null>(null)
  const [picked, setPicked] = useState<number | null>(null)
  const [dragged, setDragged] = useState<Drawing | null>(null)
  const [alertAt, setAlertAt] = useState<{ id: string; price: number } | null>(null)
  const [asked, setAsked] = useState<(MenuPlace & { price: number }) | null>(null)
  const held = useRef<Held | null>(null)
  const [holding, setHolding] = useState(false)
  const data = useMemo(() => (type === 'heikin' ? heikin(all) : all), [all, type])
  const plots: Plotted[] = useMemo(() => shown.map((s) => ({ ...s, plot: s.drawer.plot(all) })), [shown, all])
  const overlays = useMemo(() => plots.filter((p) => !p.hidden && p.drawer.where === 'price'), [plots])
  const panes = useMemo(() => plots.filter((p) => !p.hidden && p.drawer.where === 'pane'), [plots])
  useEffect(() => { setDraft(null); if (tool !== 'cursor') { setMeasure(null); setPicked(null) } }, [tool])
  useEffect(() => { onFollows?.(!range) }, [!range])
  // A new candle: one who looks at the newest goes along with it.
  const count = useRef(all.length)
  useEffect(() => {
    const more = all.length - count.current, was = count.current
    count.current = all.length
    if (more > 0) setView((v) => (v.end >= was ? { ...v, end: v.end + more } : v))
  }, [all.length])

  useLayoutEffect(() => {
    const el = box.current
    const doc = el?.ownerDocument
    if (keyboard?.current && doc && (!doc.activeElement || doc.activeElement === doc.body)) el?.focus()
    if (keyboard) keyboard.current = false
    return () => { if (keyboard && el && doc?.activeElement === el) keyboard.current = true }
  }, [])

  /* ───────── where everything is ───────── */
  const h = size.h, paneH = Math.round(Math.max(60, Math.min(130, (h - TIME) * (panes.length > 2 ? 0.16 : 0.2))))
  const mainH = Math.max(90, h - TIME - panes.length * paneH)
  const start = view.end - view.count
  const first = Math.min(all.length - 1, Math.max(start, 0)), last = Math.max(first + 1, Math.min(view.end, all.length))
  // Comparing: every symbol rebased at the first candle shown, in this one's units, so the axis can say percent.
  const base = all[first]?.c ?? 1, comparing = compare.length > 0
  const rebased = useMemo(() => compare.map((s) => {
    let b: number | null = null
    for (let i = first; i < last && b == null; i++) b = s.values[i] ?? null
    return { ...s, line: { values: s.values.map((v) => (v == null || b == null ? null : (base * v) / b)), color: s.color } as Line }
  }), [compare, first, last, base])
  const s: Space = useMemo(() => {
    const own = range ?? rangeOf(data, first, last, rebased.map((r) => r.line.values), log)
    const prices = pricesOf({ ...own, high: mainH, log, base: comparing ? base : undefined })
    const axis = (v: number) => (comparing ? percent((v / base - 1) * 100) : fmt(v))
    const longest = Math.max(4, ...[...prices.ticks, all[all.length - 1]?.c ?? 0].map((v) => axis(v).length))
    const W = Math.max(1, size.w - Math.max(56, Math.ceil(longest * 6.7) + 16)), step = W / view.count
    return { id, w: size.w, h, W, mainH, paneH, start, step, first, last, X: (i) => (i - start + 0.5) * step, prices, axis }
  }, [id, size.w, h, mainH, paneH, start, view.count, first, last, data, all, rebased, range, log, comparing, base])
  /** The prices written over the axis: the numbers there make room for them. */
  const tags = useMemo(() => [all[all.length - 1]?.c ?? NaN, ...alerts.map((a) => a.price), ...(hideDrawings ? [] : drawings.filter((d) => d.type === 'hline').map((d) => d.a.p))], [all, alerts.map((a) => a.price).join(), drawings, hideDrawings])
  const { W, step, X, axis } = s, { Y, P } = s.prices
  const newest = data[all.length - 1]!
  const pointAt = (x: number, y: number): Point => ({ i: start + x / step - 0.5, p: P(Math.max(0, Math.min(mainH, y))) })
  const hold = (end: number, count: number) => { const v = holdView(end, count, all.length); usual = v.count; return v }
  const touched = () => onMoved?.()

  useEffect(() => { if (focus) setView((v) => hold(focus.i + Math.round(v.count / 2), v.count)) }, [focus?.at])
  if (handle) handle.current = {
    since: (from) => { setView(viewSince(from)); setRange(null) },
    goTo: (time) => {
      if (!times.length || time < times[0]!) return false
      const i = times.findIndex((t) => t >= time)
      setView((v) => hold((i < 0 ? times.length - 1 : i) + Math.round(v.count / 2), v.count))
      return true
    },
    reset: () => { setRange(null); setView(hold(all.length + AFTER, 120)); touched() },
    follow: () => setRange(null),
    svg: () => box.current?.querySelector('svg') ?? null,
  }

  /* ───────── the pointer ───────── */
  const local = (e: { clientX: number; clientY: number }) => { const r = box.current!.getBoundingClientRect(); return { x: e.clientX - r.left, y: e.clientY - r.top } }
  const take = (e: PointerEvent<HTMLDivElement>, what: Held | null) => {
    try { e.currentTarget.setPointerCapture(e.pointerId) } catch { /* a pointer that is already gone */ }
    held.current = what
    setHolding(true)
  }
  const down = (e: PointerEvent<HTMLDivElement>) => {
    const on = e.target as Element
    if (e.button !== 0 || on.closest('button')) return
    const { x, y } = local(e)
    if (x > W) { if (y <= mainH) take(e, { kind: 'price', y, range: { lo: s.prices.lo, hi: s.prices.hi } }); return }
    if (y > h - TIME) { take(e, { kind: 'time', x, view }); return }
    const drawing = drawings.find((d) => String(d.id) === on.closest<HTMLElement>('[data-drawing]')?.dataset.drawing)
    if (tool === 'erase') { if (drawing) onDrawings(drawings.filter((d) => d !== drawing)); return }
    if (tool !== 'cursor') {
      if (y > mainH) return
      const at = pointAt(x, y)
      if (ONCE.has(tool)) { onDrawings([...drawings, { id: Date.now(), type: tool as Shape, a: at, b: at }]); onTool('cursor') }
      else { take(e, null); setDraft({ type: tool as Shape | 'measure', a: at, b: at }) }
      return
    }
    setMeasure(null)
    setPicked(drawing?.id ?? null)
    const alert = on.closest<HTMLElement>('[data-alert]')?.dataset.alert
    take(e, drawing ? { kind: 'drawing', part: (on.getAttribute('data-part') as 'a' | 'b' | null) ?? 'all', from: pointAt(x, y), was: drawing } : alert ? { kind: 'alert', id: alert, y } : { kind: 'move', x, y, end: view.end, range })
  }
  const move = (e: PointerEvent<HTMLDivElement>) => {
    const { x, y } = local(e), g = held.current
    setHover({ x, y })
    if (draft) { setDraft({ ...draft, b: pointAt(x, y) }); return }
    if (!g) return
    if (g.kind === 'move') {
      const end = g.end - Math.round((x - g.x) / step)
      if (end !== view.end) { setView((v) => hold(end, v.count)); touched() }
      // Where the person set the prices shown, the chart moves up and down too.
      if (g.range) setRange(shiftOf(g.range, (y - g.y) / mainH, s.prices.log))
    } else if (g.kind === 'price') setRange(stretch(g.range, Math.exp(((y - g.y) / mainH) * 2.2), s.prices.log))
    else if (g.kind === 'time') { setView(hold(g.view.end, g.view.count * Math.exp((g.x - x) / W * -2.2))); touched() }
    else if (g.kind === 'drawing') { const to = pointAt(x, y); setDragged(moved(g.was, g.part, { i: to.i - g.from.i, p: to.p - g.from.p })) }
    else if (Math.abs(y - g.y) > 3 || alertAt) setAlertAt({ id: g.id, price: P(Math.max(0, Math.min(mainH, y))) })
  }
  const letGo = () => { held.current = null; setHolding(false); setDraft(null); setDragged(null); setAlertAt(null) }
  const up = () => {
    const g = held.current
    if (draft) {
      const far = Math.abs(draft.a.i - draft.b.i) * step > 4 || Math.abs(Y(draft.a.p) - Y(draft.b.p)) > 4
      if (draft.type === 'measure') { if (far) setMeasure({ a: draft.a, b: draft.b }) }
      else if (far) onDrawings([...drawings, { id: Date.now(), type: draft.type, a: draft.a, b: draft.b }])
      if (far) onTool('cursor')
    } else if (g?.kind === 'drawing' && dragged) {
      // Under a new name: one that keeps its name is where it was kept (drawings.ts).
      const now = { ...dragged, id: Date.now() }
      onDrawings(drawings.map((d) => (d.id === g.was.id ? now : d)))
      setPicked(now.id)
    } else if (g?.kind === 'alert') { if (alertAt) onAlertMove(g.id, alertAt.price); else onAlertPick(g.id) }
    letGo()
  }
  const zoom = (by: number, at = 1) => { setView((v) => { const c = hold(v.end, v.count * by).count, under = v.end - v.count + at * v.count; return hold(under - at * c + c, c) }); touched() }
  // Heard by the browser's own listener: React's cannot keep the page from scrolling or zooming with it.
  const wheel = useRef<(e: globalThis.WheelEvent) => void>(() => {})
  wheel.current = (e) => {
    e.preventDefault()
    const sideways = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.shiftKey ? e.deltaY : 0
    if (sideways) { const by = Math.sign(sideways) * Math.max(1, Math.round(Math.abs(sideways) / step)); setView((v) => hold(v.end + by, v.count)); touched(); return }
    if (e.deltaY) zoom(e.deltaY > 0 ? 1.15 : 1 / 1.15, Math.min(local(e).x, W) / W)
  }
  useEffect(() => { const el = box.current, on = (e: globalThis.WheelEvent) => wheel.current(e); el?.addEventListener('wheel', on, { passive: false }); return () => el?.removeEventListener('wheel', on) }, [])
  const twice = (e: MouseEvent) => { const { x, y } = local(e); if (x > W && y <= mainH) setRange(null); else if (y > h - TIME) { setView(hold(all.length + AFTER, 120)); touched() } }
  const rightClick = (e: MouseEvent) => {
    if (!menu) return
    e.preventDefault(); e.stopPropagation()
    const { y } = local(e)
    setPicked(drawings.find((d) => String(d.id) === (e.target as Element).closest<HTMLElement>('[data-drawing]')?.dataset.drawing)?.id ?? null)
    setAsked({ x: e.clientX, y: e.clientY, keyed: byKey(e), price: P(Math.max(0, Math.min(mainH, y))) })
  }
  const keys = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.target !== e.currentTarget || e.altKey) return
    const by = e.shiftKey || e.ctrlKey ? 10 : 1
    const go = (end: number) => { setView((v) => hold(end, v.count)); touched() }
    const does: Record<string, () => void> = {
      ArrowLeft: () => go(view.end - by), ArrowRight: () => go(view.end + by), ArrowUp: () => zoom(1 / 1.15), ArrowDown: () => zoom(1.15), '+': () => zoom(1 / 1.15), '=': () => zoom(1 / 1.15), '-': () => zoom(1.15),
      Home: () => go(0), End: () => go(all.length + AFTER),
    }
    if (e.key === 'Escape' && (holding || draft || measure || picked !== null || tool !== 'cursor')) { letGo(); setMeasure(null); setPicked(null); onTool('cursor') }
    else if ((e.key === 'Delete' || e.key === 'Backspace') && picked !== null) { onDrawings(drawings.filter((d) => d.id !== picked)); setPicked(null) }
    else if (does[e.key]) does[e.key]!()
    else if (/^[a-z]$/i.test(e.key) && !e.ctrlKey && !e.metaKey && onLetter) onLetter(e.key)
    else return
    e.preventDefault()
  }

  /* ───────── what is read under the pointer ───────── */
  const inside = hover && hover.x <= W && hover.y <= h - TIME && !(holding && held.current?.kind !== 'drawing') ? hover : null
  const at = Math.max(0, inside ? Math.max(first, Math.min(last - 1, Math.round(start + inside.x / step - 0.5))) : last - 1)
  const cur = data[at] ?? newest
  const m = draft?.type === 'measure' ? draft : measure
  const drawn = dragged ? drawings.map((d) => (held.current?.kind === 'drawing' && d.id === held.current.was.id ? dragged : d)) : drawings
  const when = times[at] === undefined ? '' : `${weekday(times[at]!)} ${candleTime(times[at]!, tf.minutes)}`, wide = when.length * 6.7 + 14
  const moves = ((cur.c - cur.o) / cur.o) * 100
  const canAlert = inside && inside.y <= mainH && tool === 'cursor' && !holding && onAlert
  const items: MenuEntry[] = asked ? [...(picked !== null ? [{ label: 'Remove this drawing', lead: <Icon icon={Cross} size="sm" />, danger: true, onSelect: () => { onDrawings(drawings.filter((d) => d.id !== picked)); setPicked(null) } } as MenuEntry, { kind: 'sep' } as MenuEntry] : []), ...(menu?.(asked.price) ?? [])] : []

  return (
    <div className="mk__box" ref={box} data-candles={hollow && type === 'candles' ? 'hollow' : undefined} data-tool={tool} data-holding={holding ? '' : undefined} data-over={hover && hover.x > W ? 'price' : hover && hover.y > h - TIME ? 'time' : undefined}
      tabIndex={0} role="group" aria-label={`${title}, a chart. Arrows move and zoom it, a letter finds a symbol.`}
      onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={letGo} onPointerLeave={() => setHover(null)} onDoubleClick={twice} onContextMenu={rightClick} onKeyDown={keys}>
      {size.w > 0 && (
        <svg className="mk__svg" width={size.w} height={size.h} role="img" aria-label={`${title}: chart of prices with ${shown.length} indicators`}>
          <Scene s={s} tags={tags} data={data} times={times} type={type} overlays={overlays} panes={panes} rebased={rebased} marks={marks} />
          <g clipPath={`url(#${id}-main)`}>
            {alerts.map((a) => { const y = Y(alertAt?.id === a.id ? alertAt.price : a.price); return <g key={a.id} data-alert={a.id} className="mk__alert"><line x1={0} x2={W} y1={y} y2={y} /><line className="mk__hit" x1={0} x2={W} y1={y} y2={y} /></g> })}
            {!hideDrawings && drawn.map((d) => <g key={d.id} data-drawing={d.id} data-held={picked === d.id || (dragged && d === dragged) ? '' : undefined} className="mk__drawing"><DrawingShape d={d} X={X} Y={Y} w={W} h={mainH} held={picked === d.id || d === dragged} axis={axis} /></g>)}
            {draft && draft.type !== 'measure' && <g className="mk__drawing" data-held=""><DrawingShape d={{ ...draft, type: draft.type }} X={X} Y={Y} w={W} h={mainH} axis={axis} /></g>}
            {m && <Measured m={m} X={X} Y={Y} w={W} />}
            <line className="mk__now" x1={0} x2={W} y1={Y(newest.c)} y2={Y(newest.c)} data-up={newest.c >= newest.o ? '' : undefined} />
          </g>
          {!hideDrawings && drawn.filter((d) => d.type === 'hline').map((d) => <Tag key={d.id} s={s} y={Y(d.a.p)} text={axis(d.a.p)} kind="line" />)}
          {alerts.map((a) => { const p = alertAt?.id === a.id ? alertAt.price : a.price, y = Y(p); return y > 0 && y < mainH ? <Tag key={a.id} s={s} y={y} text={axis(p)} kind="alert" /> : null })}
          {Y(newest.c) > 0 && Y(newest.c) < mainH && <Tag s={s} y={Y(newest.c)} text={axis(newest.c)} kind="last" up={newest.c >= newest.o} />}
          {inside && (
            <g className="mk__cross">
              <line x1={X(at)} x2={X(at)} y1={0} y2={h - TIME} />
              <rect className="mk__tag" x={Math.max(0, Math.min(W - wide, X(at) - wide / 2))} y={h - TIME + 2} width={wide} height={18} rx={3} />
              <text className="mk__tick mk__tick--tag" x={Math.max(wide / 2, Math.min(W - wide / 2, X(at)))} y={h - 7} textAnchor="middle">{when}</text>
              {inside.y <= mainH && <><line x1={0} x2={W} y1={inside.y} y2={inside.y} /><Tag s={s} y={inside.y} text={axis(P(inside.y))} /></>}
            </g>
          )}
        </svg>
      )}
      {canAlert && <button type="button" className="mk__plus" style={{ left: W - 22, top: inside.y - 10 }} aria-label={`Add an alert at ${fmt(P(inside.y))}`} onClick={() => onAlert(P(inside.y))}><Icon icon={Plus} size="sm" /></button>}
      <div className="mk__legend" style={{ maxWidth: Math.max(120, W - 16) }}>
        <p className="mk__ohlc">{([['Open', cur.o], ['High', cur.h], ['Low', cur.l], ['Close', cur.c]] as const).map(([k, v]) => <span key={k}><abbr title={k}>{k[0]}</abbr>{fmt(v)}</span>)}<span className="mk__change" data-moved={moves > 0 ? 'up' : moves < 0 ? 'down' : undefined}>{percent(moves)}</span>{cur.v > 0 && <span><abbr title="Volume">V</abbr>{volume(cur.v)}</span>}</p>
        {note}
        {plots.filter((p) => p.drawer.where === 'price' || p.hidden).map((p) => <LegendRow key={p.key} name={p.name} colour={colourOf(p)} value={p.plot.read(at)} hidden={p.hidden} removes="Remove" onHide={() => onHide(p.key)} onRemove={() => onRemove(p.key)} />)}
        {rebased.map((r) => { const v = r.line.values[at]; return <LegendRow key={r.key} name={r.name} colour={r.color} value={v == null ? '–' : `${axis(v)} · ${fmt(r.values[at] as number)}`} removes="Stop comparing" onRemove={onUncompare && (() => onUncompare(r.key))} /> })}
      </div>
      {panes.map((p, k) => (
        <div key={p.key} className={cx('mk__legend', 'mk__legend--pane')} style={{ top: mainH + k * paneH + 2, maxWidth: Math.max(120, W - 16) }}>
          <LegendRow name={p.name} colour={colourOf(p)} value={p.plot.read(at)} removes="Remove" onHide={() => onHide(p.key)} onRemove={() => onRemove(p.key)} />
        </div>
      ))}
      <MenuAt at={asked} items={items} onClose={() => setAsked(null)} />
    </div>
  )
}
const NO_MARKS: Mark[] = []
const NO_COMPARED: Compared[] = []

/** From one price and time to another: how much, how far in percent, over how many candles. */
function Measured({ m, X, Y, w }: { m: { a: Point; b: Point }; X: Scale; Y: Scale; w: number }) {
  const x1 = X(m.a.i), y1 = Y(m.a.p), x2 = X(m.b.i), y2 = Y(m.b.p), diff = m.b.p - m.a.p
  const text = `${diff >= 0 ? '+' : '−'}${fmt(Math.abs(diff))} (${percent((diff / m.a.p) * 100)}) · ${Math.round(Math.abs(m.b.i - m.a.i))} candles`
  const half = text.length * 3.4, top = Math.min(y1, y2)
  return (
    <g className="mk__measure" data-up={diff >= 0 ? '' : undefined}>
      <rect x={Math.min(x1, x2)} y={top} width={Math.abs(x2 - x1)} height={Math.abs(y2 - y1)} />
      <text x={Math.max(half, Math.min(w - half, (x1 + x2) / 2))} y={top > 18 ? top - 6 : Math.max(y1, y2) + 14} textAnchor="middle">{text}</text>
    </g>
  )
}

/** The prices shown, stretched or shifted; in equal percents on a logarithmic axis. */
function stretch({ lo, hi }: Range, by: number, log: boolean): Range {
  if (log) { const mid = Math.log(lo * hi) / 2, half = (Math.log(hi / lo) / 2) * by; return { lo: Math.exp(mid - half), hi: Math.exp(mid + half) } }
  const mid = (lo + hi) / 2, half = ((hi - lo) / 2) * by
  return { lo: mid - half, hi: mid + half }
}
function shiftOf({ lo, hi }: Range, by: number, log: boolean): Range {
  if (log) { const k = (hi / lo) ** by; return { lo: lo * k, hi: hi * k } }
  const d = (hi - lo) * by
  return { lo: lo + d, hi: hi + d }
}
