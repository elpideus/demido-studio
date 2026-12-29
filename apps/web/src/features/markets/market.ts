/* Everything the Markets screen knows and does: what is open, its candles and what is worked out from them, the watchlist,
   the alerts, and what is drawn. The screen's parts only show it.

   What is worked out from candles is kept with what those candles are, and shown only over the same ones: an answer about
   the symbol that was open before is never put under this one's name. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { useSearchParams } from 'react-router'
import { CoreProblem, coreGet, coreSend, onCoreEvent } from '@/data/core'
import { change as changeKept, inOrder, readNow, refresh, useRead } from '@/data/read'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { count } from '@/ui/format'
import type { ChartHandle, Compared, Mark, Shown } from './chart'
import { COMPARE_COLOURS, useCandleColours } from './colours'
import { byTime, onCandles, type Drawn } from './drawings'
import {
  candlesAt, candlesPath, change, COMPARE_KEY, DAY, DRAWINGS_KEY, fmt, INTERVAL_KEY, keepStock, keepSymbol, keptStocks, lastSymbol, longOf, movedSince, percent, SOURCE_KEY, store, stored,
  type Alert, type BuiltIn, type Candle, type Candles, type ChartType, type History, type Script, type Stocks, type Symbol,
} from './kept'
import { useLayouts } from './layouts'
import { drawerOf, FIRST_SCRIPT, type OnChart, type PineRan } from './pine-run'
import type { Drawing, Tool } from './shapes'

/** A symbol's last price, how far it moved since the day before, and over longer. `why`: it could not be asked. */
export interface Quote { last: number; change: number; week: number | null; month: number | null; year: number | null; why?: string }
export type Dock = 'pine' | 'tester' | null
/** How the watchlist is ordered. */
export type Order = 'own' | 'name' | 'change'

const WATCH_FIRST = ['BTC/EUR', 'ETH/EUR', 'SOL/EUR', 'XRP/EUR', 'EUR/USD', 'GBP/USD']
const NO_SYMBOLS: Symbol[] = []
const NO_HISTORIES: History[] = []
const NO_ALERTS: Alert[] = []
const NO_BUILT_IN: BuiltIn[] = []
const NO_RESULTS: Record<string, OnChart> = {}
const NO_CANDLES: Candle[] = []
const NO_DRAWINGS: Drawn[] = []

/** How far back the chart shows, and the candles it takes for that: about as many as the feeds give (720). */
export const SPANS: { id: string; label: string; days: number | null; every: number }[] = [
  { id: '1d', label: '1 day', days: 1, every: 5 }, { id: '5d', label: '5 days', days: 5, every: 15 }, { id: '1m', label: '1 month', days: 30, every: 60 }, { id: '3m', label: '3 months', days: 91, every: 240 },
  { id: '6m', label: '6 months', days: 182, every: 1440 }, { id: '1y', label: '1 year', days: 365, every: 1440 }, { id: '5y', label: '5 years', days: 1826, every: 10080 }, { id: 'all', label: 'All', days: null, every: 10080 },
]

export type Market = ReturnType<typeof useMarket>

export function useMarket() {
  const { data: own = NO_SYMBOLS } = useRead<Symbol[]>('/markets/symbols')
  const { data: stocks = null } = useRead<Stocks>('/markets/stocks')
  const [opened, setOpened] = useState<Symbol[]>(keptStocks)
  const symbols = useMemo(() => [...own, ...opened.filter((s) => !own.some((o) => o.id === s.id))], [own, opened])
  const remember = (s: Symbol) => { if (s.kind === 'stock') { keepStock(s); setOpened(keptStocks()) } }

  const [symbol, setSymbolNow] = useState(lastSymbol)
  const [interval, setIntervalNow] = useState(() => stored(INTERVAL_KEY, 1440))
  const setInterval = (minutes: number) => { setIntervalNow(minutes); store(INTERVAL_KEY, minutes) }
  const sym = symbols.find((s) => s.id === symbol)
  const intervals = sym?.intervals ?? [1440]
  const type = useSetting<ChartType>('markets.type', 'candles')
  const log = useSetting<boolean>('markets.log', false)
  const colours = useCandleColours()

  /* ───────── the candles ───────── */
  // The history kept on this computer (M24): shown on the chart, and what scripts run over, when asked.
  const { data: histories = NO_HISTORIES } = useRead<History[]>('/markets/history')
  const [whole, setWhole] = useState(false)
  const kept = histories.find((h) => h.symbol === symbol && h.interval === interval)
  const overHistory = whole && !!kept
  const here = candlesAt(symbol, interval, overHistory)
  const hereNow = useRef(here)
  hereNow.current = here
  const { data = null, error: problem, again: read } = useRead<Candles>(`candles/${here}`, () => coreGet<Candles>(candlesPath(symbol, interval, overHistory ? '&history=true' : '')))
  /** Has the core ask the feed itself, and then reads what it gave. */
  const [asking, setAsking] = useState(false)
  const readFresh = async () => {
    setAsking(true)
    await (overHistory ? read() : coreGet(candlesPath(symbol, interval, '&fresh=true')).then(read, (e: Error) => toast(`The feed was not read. ${e.message}`, undefined, 'task-failed')))
    setAsking(false)
  }
  const candles = data?.candles ?? NO_CANDLES
  const times = useMemo(() => candles.map((c) => c.t), [candles])
  const index = useMemo(() => new Map(candles.map((c, i) => [c.t, i])), [candles])
  useEffect(() => {
    // Asked again while the screen is open: the core keeps an answer a quarter of its interval, 15 s at least.
    const every = window.setInterval(() => void readNow(`candles/${here}`), 30_000)
    return () => window.clearInterval(every)
  }, [here])

  /* ───────── how much of it is shown ───────── */
  const chart = useRef<ChartHandle | null>(null)
  const [span, setSpan] = useState<{ id: string; since: number | null } | null>(null)
  const setSymbol = (id: string) => {
    setSymbolNow(id)
    keepSymbol(id)
    const s = symbols.find((x) => x.id === id)
    if (s && !s.intervals.includes(interval)) setInterval(s.intervals.includes(1440) ? 1440 : s.intervals[0]!)
  }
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

  /* ───────── the watchlist ───────── */
  const watch = useSetting<string[]>('markets.watch', WATCH_FIRST)
  const order = useSetting<Order>('markets.watch_order', 'own')
  const star = (id: string) => setSetting('markets.watch', watch.includes(id) ? watch.filter((x) => x !== id) : [...watch, id])
  const moveWatch = (id: string, by: number) => {
    const at = watch.indexOf(id), to = at + by
    if (at < 0 || to < 0 || to >= watch.length) return
    const next = [...watch]
    next.splice(to, 0, ...next.splice(at, 1))
    setSetting('markets.watch', next)
  }
  const [quotes, setQuotes] = useState<Record<string, Quote>>({})
  // Each symbol's daily candles, from the same feeds, kept by the core. A stock that is only looked at is not asked for as
  // well: its feed answers few requests.
  const quoted = watch.includes(symbol) || !sym || sym.kind === 'stock' ? watch : [...watch, symbol]
  useEffect(() => {
    let alive = true
    const quote = () => quoted.forEach((id) => void coreGet<Candles>(candlesPath(id, 1440)).then((d) => {
      const c = d.candles, now = Date.now()
      if (alive && c.length) setQuotes((q) => ({ ...q, [id]: { last: c[c.length - 1]!.c, change: change(c), week: movedSince(c, now - 7 * DAY), month: movedSince(c, now - 30 * DAY), year: movedSince(c, now - 365 * DAY) } }))
    }, (e: Error) => { if (alive) setQuotes((q) => (q[id] && !Number.isNaN(q[id].last) ? q : { ...q, [id]: { last: NaN, change: 0, week: null, month: null, year: null, why: e.message } })) }))
    quote()
    const every = window.setInterval(quote, 60_000)
    return () => { alive = false; window.clearInterval(every) }
  }, [quoted.join(',')])
  const watched = useMemo(() => {
    const put = [...watch]
    if (order === 'name') put.sort((a, b) => a.localeCompare(b))
    if (order === 'change') put.sort((a, b) => (quotes[b]?.change ?? -Infinity) - (quotes[a]?.change ?? -Infinity))
    return put
  }, [watch, order, quotes])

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
      const again = () => void coreSend('POST', '/markets/alerts', { symbol: a.symbol, price: a.price, direction: a.direction, every_time: a.every_time, message: a.message }).then(readAlerts, (e: Error) => toast(`Not set again. ${e.message}`, undefined, 'task-failed'))
      toast(`Removed the alert on ${a.symbol} at ${fmt(a.price)}.`, { label: 'Set it again', run: again })
    } catch (e) { toast(`Not removed. ${(e as Error).message}`, undefined, 'task-failed') }
  }

  /* ───────── other symbols over this one ───────── */
  const [compare, setCompareNow] = useState<string[]>(() => stored(COMPARE_KEY, []))
  const setCompare = (next: string[] | ((was: string[]) => string[])) => setCompareNow((was) => { const c = typeof next === 'function' ? next(was) : next; store(COMPARE_KEY, c); return c })
  const [compared, setCompared] = useState<Record<string, Candle[]>>({})
  // At this one's timeframe: their kept history too when the chart shows this one's.
  useEffect(() => {
    let alive = true
    const ask = () => compare.forEach((id) => {
      const has = histories.some((h) => h.symbol === id && h.interval === interval)
      void coreGet<Candles>(candlesPath(id, interval, overHistory && has ? '&history=true' : '')).then((d) => { if (alive) setCompared((c) => ({ ...c, [candlesAt(id, interval, overHistory)]: d.candles })) }, (e: Error) => {
        // Not asked at all (the network, the core starting again): it stays chosen, and is asked again.
        if (!alive || !(e instanceof CoreProblem) || !e.status || e.status >= 500) return
        toast(`${id} cannot be compared at this timeframe. ${e.message}`, undefined, 'task-failed')
        setCompare((was) => was.filter((x) => x !== id))
      })
    })
    ask()
    const every = window.setInterval(ask, 60_000)
    return () => { alive = false; window.clearInterval(every) }
  }, [compare.join(','), interval, overHistory, histories.length])
  const comparedLines: Compared[] = useMemo(() => compare.map((id, k) => {
    const values: (number | null)[] = candles.map(() => null)
    const by = new Map((compared[candlesAt(id, interval, overHistory)] ?? []).map((c) => [c.t, c.c]))
    // A market closed at weekends keeps its last close, so the line goes on as TradingView's does.
    let lastSeen: number | null = null
    candles.forEach((c, i) => { const v = by.get(c.t); if (v != null) lastSeen = v; values[i] = v ?? lastSeen })
    return { key: id, name: id, color: COMPARE_COLOURS[k % COMPARE_COLOURS.length]!, values }
  }), [compare, compared, candles, interval, overHistory])

  /* ───────── indicators and scripts ───────── */
  const { data: builtIn = NO_BUILT_IN } = useRead<BuiltIn[]>('/markets/built-in')
  const on = useSetting<string[]>('markets.on', ['ema20'])
  const [worked, setWorked] = useState<{ at: string; all: Record<string, OnChart> } | null>(null)
  const [edited, setEditor] = useState<{ at: string; on: OnChart } | null>(null)
  const [hidden, setHidden] = useState<string[]>([])
  const results = worked?.at === here ? worked.all : NO_RESULTS
  const editor = edited?.at === here ? edited.on : null
  // The built-in ones, worked out by the engine each time the candles change.
  useEffect(() => {
    if (!data) return
    for (const id of on) {
      const b = builtIn.find((x) => x.id === id)
      if (b) void inOrder(`pine/${here}/${id}`, () => coreSend<PineRan>('POST', '/markets/pine/run', { source: b.source, symbol, interval, history: overHistory }), (r) => {
        if (r.ran && hereNow.current === here) setWorked((w) => ({ at: here, all: { ...(w?.at === here ? w.all : {}), [id]: { key: id, name: b.name, ran: r.ran!, times: r.times } } }))
      }, () => {})
    }
  }, [data, on.join(','), builtIn.length])
  const shown: Shown[] = useMemo(() => {
    const all = [...on.map((id) => results[id]).filter((r): r is OnChart => !!r), ...(editor ? [editor] : [])]
    return all.map((o) => ({ key: o.key, name: o.name, hidden: hidden.includes(o.key), drawer: drawerOf(o, candles) }))
  }, [on, results, editor, hidden, candles])
  const turn = (id: string) => setSetting('markets.on', on.includes(id) ? on.filter((x) => x !== id) : [...on, id])
  const [offAsk, setOffAsk] = useState(0)
  const remove = (key: string) => (key === 'editor' ? setOffAsk((n) => n + 1) : turn(key))
  const hide = (key: string) => setHidden((h) => (h.includes(key) ? h.filter((x) => x !== key) : [...h, key]))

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
    if (!test || hidden.includes('editor')) return []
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
  }, [test, index, hidden])
  const [focus, setFocus] = useState<{ i: number; at: number } | null>(null)
  const showTrade = (time: number) => {
    const i = index.get(time)
    if (i === undefined) { toast(kept && !overHistory ? 'That trade is before the chart’s first candle: show the kept history on the chart to see it.' : 'That trade is before the chart’s first candle.'); return }
    setFocus({ i, at: Date.now() })
  }

  /* ───────── drawings ───────── */
  const [tool, setTool] = useState<Tool>('cursor')
  const [hideDrawings, setHideDrawings] = useState(false)
  const [drawings, setDrawingsNow] = useState<Record<string, Drawn[]>>(() => stored(DRAWINGS_KEY, {}))
  const setDrawings = (d: Record<string, Drawn[]>) => { setDrawingsNow(d); store(DRAWINGS_KEY, d) }
  const mine = drawings[symbol] ?? NO_DRAWINGS
  const placed = useMemo(() => onCandles(mine, times, interval), [mine, times, interval])
  /** What was drawn on each symbol before, and what was taken back. */
  const past = useRef<Record<string, { back: Drawn[][]; forth: Drawn[][] }>>({})
  const steps = (past.current[symbol] ??= { back: [], forth: [] })
  const live = useRef({ drawings, symbol })
  live.current = { drawings, symbol }
  const putDrawings = (next: Drawn[]) => { steps.back = [...steps.back.slice(-49), mine]; steps.forth = []; setDrawings({ ...drawings, [symbol]: next }); if (hideDrawings) setHideDrawings(false) }
  const draw = (now: Drawing[]) => putDrawings(byTime(now, mine, times, interval))
  /** One step back or forth, on the symbol open now or on the one named (a notice is pressed later). */
  const step = (from: 'back' | 'forth', id = live.current.symbol) => {
    const on = past.current[id], was = on?.[from].pop(), all = live.current.drawings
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
  const layouts = useLayouts({ symbol, interval, type, on, compare, whole, drawings }, { cameFor, setDrawingsNow, put: (k, drawn) => {
    if (k.symbol) { setSymbolNow(k.symbol); keepSymbol(k.symbol) }
    if (k.interval) setInterval(k.interval)
    if (k.type) setSetting('markets.type', k.type)
    if (k.on) setSetting('markets.on', k.on)
    setCompare(k.compare ?? [])
    setWhole(!!k.whole)
    setSpan(null)
    if (drawn) setDrawings(drawn)
  } })

  return {
    symbols, stocks, remember, symbol, sym, setSymbol, interval, intervals, setTimeframe, setInterval, tf: { label: longOf(interval), minutes: interval },
    type, setType: (t: ChartType) => setSetting('markets.type', t), log, setLog: (l: boolean) => setSetting('markets.log', l), colours,
    here, data, candles, times, problem, readFresh, asking, last: candles[candles.length - 1], moved: change(candles),
    histories, readHistories, kept, whole, setWhole, overHistory, chart, span, setSpan, showSpan,
    watch, watched, order, setOrder: (o: Order) => setSetting('markets.watch_order', o === 'own' ? undefined : o), star, moveWatch, quotes,
    alerts, readAlerts, changeAlert, removeAlert,
    compare, setCompare, comparedLines,
    builtIn, on, turn, shown, hide, remove, offAsk,
    dock, setDock, source, setSource, replaceSource, script, setScript, runAsk, setRunAsk, editor, setEditor, test, marks, focus, showTrade,
    tool, setTool, hideDrawings, setHideDrawings, mine, placed, draw, clear: () => putDrawings([]), undo: (id?: string) => step('back', id), redo: () => step('forth'), canUndo: steps.back.length > 0, canRedo: steps.forth.length > 0,
    layouts,
  }
}
