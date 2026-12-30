/* Everything the Markets screen knows and does: what is open, its candles and what is worked out from them, the watchlist,
   the alerts, and what is drawn. The screen's parts only show it.

   What is worked out from candles is kept with what those candles are, and shown only over the same ones: an answer about
   the symbol that was open before is never put under this one's name. */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useSearchParams } from 'react-router'
import { coreGet, coreSend, onCoreEvent } from '@/data/core'
import { change as changeKept, readAll, refresh, useRead } from '@/data/read'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { count } from '@/ui/format'
import type { ChartHandle, Mark } from './chart'
import { useCandleColours } from './colours'
import { byTime, onCandles, type Drawn } from './drawings'
import { newKey } from './indicators'
import {
  candlesPath, CELLS_KEY, change, COMPARE_KEY, DAY, DRAWINGS_KEY, fmt, fromIds, INTERVAL_KEY, keepStock, keepSymbol, keptStocks, lastSymbol, longOf, LOOK, percent, SOURCE_KEY, SPLITS, store, stored,
  type Alert, type BuiltIn, type Cell, type ChartType, type History, type Indicator, type Inputs, type Kept, type Look, type NewAlert, type PriceScale, type Script, type Split, type Stocks, type Symbol,
} from './kept'
import { useLayouts } from './layouts'
import { sectionsOf, useLists, useQuotes, type Order } from './lists'
import { follows, useLive } from './live'
import { FIRST_SCRIPT, type OnChart } from './pine-run'
import { useReplay } from './replay'
import { loadOlder, pastOf, useSeries } from './series'
import type { Drawing, Extras, Tool } from './shapes'

export type Dock = 'pine' | 'tester' | null

const NO_SYMBOLS: Symbol[] = []
const NO_HISTORIES: History[] = []
const NO_ALERTS: Alert[] = []
const NO_BUILT_IN: BuiltIn[] = []
const NO_SCRIPTS: Script[] = []
const NO_DRAWINGS: Drawn[] = []
const FIRST_ON = ['ema20']
/** A date is looked for this many pages of 600 candles back at most. */
const PAGES = 60

/** How far back the chart shows, and the candles it takes for that: about as many as the feeds give (720). */
export const SPANS: { id: string; label: string; days: number | null; every: number }[] = [
  { id: '1d', label: '1 day', days: 1, every: 5 }, { id: '5d', label: '5 days', days: 5, every: 15 }, { id: '1m', label: '1 month', days: 30, every: 60 }, { id: '3m', label: '3 months', days: 91, every: 240 },
  { id: '6m', label: '6 months', days: 182, every: 1440 }, { id: '1y', label: '1 year', days: 365, every: 1440 }, { id: '5y', label: '5 years', days: 1826, every: 10080 }, { id: 'all', label: 'All', days: null, every: 10080 },
]

interface Grid { split: Split; cells: Cell[]; active: number }
const plain = (symbol: string, interval: number): Cell => ({ symbol, interval, compare: [], whole: false })
/** The charts as they were last; from before there could be several, the one there was. */
function firstGrid(): Grid {
  const was = stored<Grid | null>(CELLS_KEY, null), symbol = lastSymbol()
  if (!was?.cells?.length || !SPLITS[was.split]) return { split: 'one', active: 0, cells: [{ ...plain(symbol, stored(INTERVAL_KEY, 1440)), compare: stored(COMPARE_KEY, []) }] }
  const active = Math.min(was.active ?? 0, was.cells.length - 1)
  return { ...was, active, cells: was.cells.map((c, k) => ({ ...plain(c.symbol, c.interval), ...c, whole: false, symbol: k === active ? symbol : c.symbol })) }
}

export type Market = ReturnType<typeof useMarket>

export function useMarket() {
  const { data: own = NO_SYMBOLS } = useRead<Symbol[]>('/markets/symbols')
  const { data: stocks = null } = useRead<Stocks>('/markets/stocks')
  const [opened, setOpened] = useState<Symbol[]>(keptStocks)
  const symbols = useMemo(() => [...own, ...opened.filter((s) => !own.some((o) => o.id === s.id))], [own, opened])
  const remember = (s: Symbol) => { if (!own.some((o) => o.id === s.id)) { keepStock(s); setOpened(keptStocks()) } }

  /* ───────── the charts ───────── */
  const [grid, setGridNow] = useState(firstGrid)
  const gridNow = useRef(grid)
  gridNow.current = grid
  const setGrid = (to: (was: Grid) => Grid) => { const next = to(gridNow.current); gridNow.current = next; setGridNow(next); store(CELLS_KEY, next); keepSymbol(next.cells[next.active]!.symbol) }
  const { split, cells, active } = grid
  const { symbol, interval, compare } = cells[active]!
  /** Changes one of the charts: the one in use when none is named. */
  const setCell = (to: Partial<Cell>, which?: number) => setGrid((g) => ({ ...g, cells: g.cells.map((c, k) => (k === (which ?? g.active) ? { ...c, ...to } : c)) }))
  const setInterval = (minutes: number) => setCell({ interval: minutes })
  const setActive = (which: number) => { if (which !== gridNow.current.active) { setSpan(null); setGrid((g) => ({ ...g, active: which })) } }
  /** More charts begin with what is watched, so that there is something else to see beside this one. */
  const setSplit = (to: Split) => setGrid((g) => {
    const there = g.cells.map((c) => c.symbol), others = [...watch, ...watch].filter((id) => !there.includes(id))
    // Fewer: the one in use stays, and those after the first ones go.
    const left = g.active >= SPLITS[to].n ? [g.cells[g.active]!, ...g.cells.filter((_, k) => k !== g.active)] : g.cells
    const cells = Array.from({ length: SPLITS[to].n }, (_, k) => left[k] ?? plain(others[k - left.length] ?? symbol, interval))
    return { split: to, cells, active: g.active >= SPLITS[to].n ? 0 : g.active }
  })
  const sym = symbols.find((s) => s.id === symbol)
  const intervals = sym?.intervals ?? [interval]
  const type = useSetting<ChartType>('markets.type', 'candles')
  // Before there were four ways, there was one switch.
  const wasLog = useSetting<boolean>('markets.log', false)
  const scale = useSetting<PriceScale>('markets.scale', wasLog ? 'log' : 'normal')
  const lookSet = useSetting<Partial<Look>>('markets.look', LOOK)
  const look = useMemo(() => ({ ...LOOK, ...lookSet }), [lookSet])
  const colours = useCandleColours()
  const lists = useLists(), { watch } = lists

  /* ───────── the candles ───────── */
  // The history kept on this computer (M24): shown on the chart, and what scripts run over, when asked.
  const { data: histories = NO_HISTORIES } = useRead<History[]>('/markets/history')
  const kept = histories.find((h) => h.symbol === symbol && h.interval === interval)
  const has = (c: Pick<Cell, 'symbol' | 'interval'>) => histories.some((h) => h.symbol === c.symbol && h.interval === c.interval)
  const whole = cells[active]!.whole, setWhole = (on: boolean) => setCell({ whole: on })
  const overHistory = whole && !!kept
  const replay = useReplay()
  const series = useSeries(symbol, interval, overHistory, replay.at)
  const { here, data, candles, times, problem, again: read } = series
  replay.along(series.all, interval)
  /** Has the core ask the feed itself, and then reads what it gave. */
  const [asking, setAsking] = useState(false)
  const readFresh = async () => {
    setAsking(true)
    await (overHistory ? read() : coreGet(candlesPath(symbol, interval, '&fresh=true')).then(read, (e: Error) => toast(`The feed was not read. ${e.message}`, undefined, 'task-failed')))
    setAsking(false)
  }
  const index = useMemo(() => new Map(candles.map((c, i) => [c.t, i])), [candles])

  /* ───────── prices as they change ───────── */
  // A stock that is only looked at is not asked for as well: its feed answers few requests.
  const quotedIds = [...new Set([...watch, ...cells.map((c) => c.symbol).filter((id) => symbols.some((s) => s.id === id && s.kind !== 'stock'))])]
  const liveNow = useRef<string[]>([])
  const { quotes, price } = useQuotes(quotedIds, liveNow.current)
  const charts = cells.flatMap((c) => [c.symbol, ...c.compare].map((id) => ({ symbol: id, interval: c.interval }))).filter((c, k, all) => all.findIndex((x) => x.symbol === c.symbol && x.interval === c.interval) === k)
  const live = useLive(charts, quotedIds, price)
  liveNow.current = [...live.prices, ...live.charts.map((c) => c.symbol)]
  const isLive = follows(live, symbol, interval)
  // What does not come by itself is asked for again; the rest now and then, should something have been missed.
  const byItself = charts.every((c) => follows(live, c.symbol, c.interval))
  useEffect(() => {
    const every = window.setInterval(() => void readAll('candles/'), byItself ? 120_000 : 30_000)
    return () => window.clearInterval(every)
  }, [byItself])
  // Symbols that are shown but were never opened here (a layout, a link): what they are is asked for.
  const unknown = own.length ? [...new Set([...charts.map((c) => c.symbol), ...watch])].filter((id) => !symbols.some((s) => s.id === id)).join('|') : ''
  useEffect(() => { if (unknown) void coreGet<Symbol[]>(`/markets/symbols?ids=${encodeURIComponent(unknown)}`).then((all) => { all.forEach(keepStock); if (all.length) setOpened(keptStocks()) }, () => {}) }, [unknown])
  // A timeframe the symbol does not have (a rate is told once a day) becomes the nearest it has.
  const fits = (id: string, minutes: number) => { const all = symbols.find((s) => s.id === id)?.intervals; return !all || all.includes(minutes) ? minutes : all.includes(1440) ? 1440 : all[0]! }
  const wrong = cells.some((c) => fits(c.symbol, c.interval) !== c.interval)
  useEffect(() => { if (wrong) setGrid((g) => ({ ...g, cells: g.cells.map((c) => ({ ...c, interval: fits(c.symbol, c.interval) })) })) }, [wrong])

  /* ───────── how much of it is shown ───────── */
  const chart = useRef<ChartHandle | null>(null)
  const [span, setSpan] = useState<{ id: string; since: number | null } | null>(null)
  const setSymbol = (id: string) => setCell({ symbol: id, interval: fits(id, interval), compare: compare.filter((x) => x !== id) })
  const showSpan = (id: string) => {
    const s = SPANS.find((x) => x.id === id)!, since = s.days == null ? null : Date.now() - s.days * DAY
    // The kept history has the candles as they are; the feed's are taken as long as the span needs.
    const every = overHistory ? interval : intervals.includes(s.every) ? s.every : intervals.reduce((a, b) => (Math.abs(b - s.every) < Math.abs(a - s.every) ? b : a), intervals[0]!)
    setSpan({ id, since })
    if (every !== interval) setInterval(every)
    else chart.current?.since(since)
  }
  /** Another timeframe is asked for by itself: the span goes with it. */
  const setTimeframe = (minutes: number) => { setSpan(null); setInterval(minutes) }

  /** Goes to a date, reading what came before when it is needed. `first`: there is nothing so early, and the chart is at the
      first candle there is; `far`: it would take too many candles of this length. */
  const goTo = async (time: number): Promise<'there' | 'first' | 'far' | 'failed'> => {
    setSpan(null)
    if (chart.current?.goTo(time)) return 'there'
    // An exchange of shares is open for a fifth of the week.
    const away = ((firstNow.current ?? time) - time) / (interval * 60_000) * (sym?.kind === 'stock' && interval < 1440 ? 0.2 : 1)
    if (away > PAGES * 600) return 'far'
    for (let n = 0; n < PAGES; n++) {
      if (!(await loadOlder(symbol, interval, overHistory))) { chart.current?.goTo(firstNow.current ?? 0); return pastOf(here).failed ? 'failed' : 'first' }
      // The chart has them once they are drawn.
      await new Promise((r) => setTimeout(r, 30))
      if (chart.current?.goTo(time)) return 'there'
    }
    return 'far'
  }
  const firstNow = useRef<number | undefined>(undefined)
  firstNow.current = times[0]

  /* ───────── the watchlist ───────── */
  const order = useSetting<Order>('markets.watch_order', 'own')
  /** The next symbol of the list, as it is ordered, or the one before. */
  const next = (by: 1 | -1) => { const all = sectionsOf(lists.list.items, order, quotes).flatMap((s) => s.ids); if (all.length) setSymbol(all[(Math.max(by < 0 ? 0 : -1, all.indexOf(symbol)) + by + all.length) % all.length]!) }

  /* ───────── alerts ───────── */
  const { data: alerts = NO_ALERTS } = useRead<Alert[]>('/markets/alerts')
  const readAlerts = () => refresh('/markets/alerts')
  const readHistories = () => refresh('/markets/history')
  useEffect(() => {
    const off = [onCoreEvent('markets.alerts', readAlerts), onCoreEvent('markets.alert', readAlerts), onCoreEvent('markets.history', readHistories)]
    return () => off.forEach((f) => f())
  }, [])
  const changeAlert = async (id: string, to: Partial<Pick<Alert, 'price' | 'state'>>) => {
    changeKept<Alert[]>('/markets/alerts', (was) => was?.map((a) => (a.id === id ? { ...a, ...to } : a)))
    try { await coreSend('PATCH', `/markets/alerts/${id}`, to) } catch (e) { toast(`The alert was not changed. ${(e as Error).message}`, undefined, 'task-failed') }
    readAlerts()
  }
  const removeAlert = async (a: Alert) => {
    try {
      await coreSend('DELETE', `/markets/alerts/${a.id}`)
      readAlerts()
      const again = () => void coreSend('POST', '/markets/alerts', { symbol: a.symbol, kind: a.kind, about: a.about, price: a.price, direction: a.direction, every_time: a.every_time, message: a.message, ends_at: a.ends_at } satisfies NewAlert).then(readAlerts, (e: Error) => toast(`Not set again. ${e.message}`, undefined, 'task-failed'))
      toast(`Removed the alert on ${a.symbol}.`, { label: 'Set it again', run: again })
    } catch (e) { toast(`Not removed. ${(e as Error).message}`, undefined, 'task-failed') }
  }

  /* ───────── other symbols over this one, indicators and scripts ───────── */
  const setCompare = (next: string[]) => setCell({ compare: next })
  const { data: builtIn = NO_BUILT_IN } = useRead<BuiltIn[]>('/markets/built-in')
  const { data: scripts = NO_SCRIPTS } = useRead<Script[]>('/markets/scripts')
  const onIds = useSetting<string[]>('markets.on', FIRST_ON)
  const onSet = useSetting<Indicator[] | null>('markets.indicators', null)
  const indicators = useMemo(() => onSet ?? fromIds(onIds), [onSet, onIds])
  const setIndicators = (all: Indicator[]) => setSetting('markets.indicators', all)
  /** Puts one on the charts, and gives its key. */
  const add = (of: string) => { const key = newKey(of, indicators); setIndicators([...indicators, { key, of }]); return key }
  const setInputs = (key: string, inputs: Inputs | undefined) => setIndicators(indicators.map((i) => (i.key === key ? { ...i, inputs } : i)))
  const [edited, setEditor] = useState<{ at: string; on: OnChart } | null>(null)
  const [hideEditor, setHideEditor] = useState(false)
  const editor = edited?.at === here ? edited.on : null
  const [offAsk, setOffAsk] = useState(0)
  const remove = (key: string) => {
    if (key === 'editor') { setOffAsk((n) => n + 1); return }
    const was = indicators
    setIndicators(indicators.filter((i) => i.key !== key))
    // One that was set would have to be set again.
    if (was.find((i) => i.key === key)?.inputs) toast('The indicator was taken off the chart.', { label: 'Put it back', run: () => setIndicators(was) })
  }
  const hide = (key: string) => (key === 'editor' ? setHideEditor((h) => !h) : setIndicators(indicators.map((i) => (i.key === key ? { ...i, hidden: !i.hidden || undefined } : i))))

  /* ───────── the editor, and what a strategy did ───────── */
  const [dock, setDock] = useState<Dock>(null)
  const [source, setSourceNow] = useState(() => stored(SOURCE_KEY, FIRST_SCRIPT))
  const setSource = (s: string) => { setSourceNow(s); store(SOURCE_KEY, s) }
  /** The kept script that the text in the editor is of, also once it was changed: it is what Keep writes over. */
  const [script, setScript] = useState<Script | null>(null)
  /** Another text in place of the one there, which can be had back. `of`: the kept script it is of; left out, it is
      another version of the same. */
  const replaceSource = (s: string, said: string, of: Script | null = script) => {
    if (s !== source && source.trim() && source !== FIRST_SCRIPT) toast(said, { label: 'Back to what was there', run: () => { setSource(source); setScript(script) } })
    setSource(s)
    setScript(of)
  }
  const [runAsk, setRunAsk] = useState(0)
  const test = editor?.ran.strategy ?? null
  // The strategy's orders, on the candles they filled in; those older than the chart's candles are not drawn.
  const marks: Mark[] = useMemo(() => {
    if (!test || hideEditor) return []
    const out: Mark[] = []
    const cut = (s: string) => (s.length > 14 ? `${s.slice(0, 13)}…` : s)
    for (const t of test.trades) {
      const dir = t.long ? 'long' : 'short'
      const e = index.get(t.entry.time)
      if (e !== undefined) out.push({ i: e, long: t.long, exit: false, label: cut(t.entry.signal), title: `Entry ${dir} #${t.n}: ${t.entry.signal}, ${count(t.qty, 0, 8)} at ${fmt(t.entry.price)}` })
      const x = t.exit ? index.get(t.exit.time) : undefined
      if (t.exit && x !== undefined) out.push({ i: x, long: t.long, exit: true, label: cut(t.exit.signal), title: `Exit ${dir} #${t.n}: ${t.exit.signal}, at ${fmt(t.exit.price)}, ${percent(t.profit_pct)}` })
    }
    return out
  }, [test, index, hideEditor])
  const [focus, setFocus] = useState<{ i: number; at: number } | null>(null)
  const showTrade = async (time: number) => {
    let i = index.get(time)
    if (i === undefined && time < (times[0] ?? 0) && (await goTo(time)) === 'there') return
    i = index.get(time)
    if (i === undefined) { toast('That trade is before the first candle there is.'); return }
    setFocus({ i, at: Date.now() })
  }

  /* ───────── drawings ───────── */
  const [tool, setTool] = useState<Tool>('cursor')
  const [hideDrawings, setHideDrawings] = useState(false)
  const [drawings, setDrawingsNow] = useState<Record<string, Drawn[]>>(() => stored(DRAWINGS_KEY, {}))
  const setDrawings = (d: Record<string, Drawn[]>) => { setDrawingsNow(d); store(DRAWINGS_KEY, d) }
  const mine = drawings[symbol] ?? NO_DRAWINGS
  /** What was drawn on each symbol before, and what was taken back. */
  const past = useRef<Record<string, { back: Drawn[][]; forth: Drawn[][] }>>({})
  const stepsOf = (id: string) => (past.current[id] ??= { back: [], forth: [] })
  const steps = stepsOf(symbol)
  const drawn = useRef({ drawings, symbol })
  drawn.current = { drawings, symbol }
  const putDrawings = (next: Drawn[], id = symbol) => { const s = stepsOf(id), all = drawn.current.drawings; s.back = [...s.back.slice(-49), all[id] ?? []]; s.forth = []; setDrawings({ ...all, [id]: next }); if (hideDrawings) setHideDrawings(false) }
  /** Drawings of a symbol as they are on a chart's candles; and what was drawn there, by time. */
  const placedOn = useCallback((id: string, on: number[], minutes: number) => onCandles(drawings[id] ?? NO_DRAWINGS, on, minutes), [drawings])
  const drawOn = (id: string, now: Drawing[], on: number[], minutes: number) => putDrawings(byTime(now, drawings[id] ?? NO_DRAWINGS, on, minutes), id)
  const setDrawing = (id: string, which: number, to: Extras) => putDrawings((drawings[id] ?? NO_DRAWINGS).map((d) => (d.id === which ? { ...d, ...to } : d)), id)
  /** One step back or forth, on the symbol open now or on the one named (a notice is pressed later). */
  const step = (from: 'back' | 'forth', id = drawn.current.symbol) => {
    const on = past.current[id], was = on?.[from].pop(), all = drawn.current.drawings
    if (!on || !was) return
    on[from === 'back' ? 'forth' : 'back'].push(all[id] ?? [])
    setDrawings({ ...all, [id]: was })
  }

  /* ───────── layouts, and what the address asks for ───────── */
  /** Opened for one symbol: that is what it shows, not the layout's. */
  const cameFor = useRef(false)
  const [params, setParams] = useSearchParams()
  // A notice of an alert opens its chart: #/markets?symbol=…
  useEffect(() => {
    const asked = params.get('symbol')
    if (!asked) return
    cameFor.current = true
    setSymbol(asked)
    setParams((p) => { p.delete('symbol'); return p }, { replace: true })
  }, [params])
  const layouts = useLayouts({ symbol, interval, type, scale, look, indicators, compare, whole, split, cells, active, drawings }, { cameFor, setDrawingsNow, put: (k, drawnThen) => {
    const one: Cell = { ...plain(k.symbol ?? symbol, k.interval ?? interval), compare: k.compare ?? [], whole: !!k.whole }
    const several = k.cells?.length && k.split && SPLITS[k.split] ? { split: k.split, cells: k.cells.map((c) => ({ ...plain(c.symbol, c.interval), ...c })), active: Math.min(k.active ?? 0, k.cells.length - 1) } : null
    setGrid(() => several ?? { split: 'one', cells: [one], active: 0 })
    if (k.type) setSetting('markets.type', k.type)
    if (k.scale) setSetting('markets.scale', k.scale)
    if (k.look) setSetting('markets.look', k.look)
    const on = k.indicators ?? (k.on && fromIds(k.on))
    if (on) setIndicators(on)
    setSpan(null)
    if (drawnThen) setDrawings(drawnThen)
  } })

  return {
    symbols, stocks, remember, symbol, sym, setSymbol, next, interval, intervals, setTimeframe, setInterval, tf: { label: longOf(interval), minutes: interval },
    split, setSplit, cells, active, setActive, setCell, has, symbolOf: (id: string) => symbols.find((s) => s.id === id),
    type, setType: (t: ChartType) => setSetting('markets.type', t), scale, setScale: (to: PriceScale) => setSetting('markets.scale', to), look, setLook: (to: Partial<Look>) => setSetting('markets.look', { ...look, ...to }), colours,
    series, here, data, candles, times, problem, readFresh, asking, last: candles[candles.length - 1], moved: change(candles),
    live, isLive, isFollowed: (c: Pick<Cell, 'symbol' | 'interval'>) => follows(live, c.symbol, c.interval),
    histories, readHistories, kept, whole, setWhole, overHistory, chart, span, setSpan, showSpan, goTo, replay,
    ...lists, order, setOrder: (o: Order) => setSetting('markets.watch_order', o === 'own' ? undefined : o), quotes,
    alerts, readAlerts, changeAlert, removeAlert,
    compare, setCompare,
    builtIn, scripts, indicators, add, setInputs, hide, remove, offAsk, hideEditor,
    dock, setDock, source, setSource, replaceSource, script, setScript, runAsk, setRunAsk, editor, setEditor, test, marks, focus, showTrade,
    tool, setTool, hideDrawings, setHideDrawings, mine, drawnOn: (id: string) => drawings[id] ?? NO_DRAWINGS, placedOn, drawOn, setDrawing, putDrawing: (id: string, d: Omit<Drawing, 'id'>, on: number[], minutes: number) => drawOn(id, [...placedOn(id, on, minutes), { id: Date.now(), ...d }], on, minutes), clear: () => putDrawings([]), undo: (id?: string) => step('back', id), redo: () => step('forth'), canUndo: steps.back.length > 0, canRedo: steps.forth.length > 0,
    layouts,
  }
}
