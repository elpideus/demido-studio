/* Markets (DECISIONS M2, M3, M7, M9, M15 to M20; research note 33), laid out as TradingView lays a
   chart out (M20): the symbol search and the timeframes along the top, the drawing tools down the left, the chart
   in the middle, the watchlist down the right with the symbol's details under it, and the Pine editor below.

   Under the chart, the Pine editor and the strategy tester (M25, M26); along the top, saved layouts, comparing
   symbols, and the history kept on this computer (M24, M30); alerts in the side column, checked by the core (M29).

   Prices from public feeds through the core (Kraken, Coinbase when Kraken does not answer, the ECB's daily
   rates), and stocks from Tiingo with the person's own token (M21 to M23), drawn by Demido's own chart. Every
   indicator is a script of Demido's own Pine-compatible engine, run by the core, the built-in ones too; the
   person's scripts are kept on this computer, and "Write with Demido" has a session's model write one, run it, and
   mend it from the engine's error. Nothing here places an order, and nothing reads TradingView. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { useNavigate, useSearchParams } from 'react-router'
import { Bell, ChartCandlestick, ChevronDown, CirclePlus, Code, Copy, Eye, EyeOff, FlaskConical, History as HistoryIcon, LineChart, MessagesSquare, PanelRight, PanelRightClose, Play, Plus, RefreshCw, Save, Search, Sparkles, Star, Trash2, X } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { CoreProblem, coreGet, coreSend, onCoreEvent } from '@/data/core'
import { change as changeKept, inOrder, known, readNow, refresh, useRead } from '@/data/read'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { Brief, Button, ContextMenu, Dialog, Empty, Facts, Glyph, Icon, Menu, Segmented, Signal, Skeleton, Tip, cx, useOwnDocument, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { isSend } from '@/ui/keys'
import { AskBeside } from '@/features/sessions/ask-beside'
import { CANDLE_OPTIONS, Chart, TOOLS, TYPES, fmt, useCandleColours } from './chart'
import type { ChartType, Compared, Mark, Shown, Tool } from './chart'
import { byTime, mended, onCandles, type Drawn, type Old } from './drawings'
import { Tester, type Backtest } from './tester'
import { AlertDialog, AlertsList, COMPARE_COLOURS, ComparePicker, HistoryDialog, LABEL, LONG, LayoutMenu, type Alert, type History, type Layout, type Symbol } from './extras'
import type { Drawer, Timeframe } from './plot'

interface Candle { t: number; o: number; h: number; l: number; c: number; v: number }
/** Stocks (M21): the person's Tiingo token (never its value), and this hour's requests of its free plan's 50. */
interface Stocks { key: { ends_with: string } | null; asked_this_hour: number; per_hour: number }
const KIND: Record<string, string> = { crypto: 'Crypto', currency: 'Currency', stock: 'Stock' }

/** The stocks the person opened or watched, kept on this device: Demido's own list has none (M22). */
function keptStocks(): Symbol[] {
  try { return JSON.parse(localStorage.getItem('demido.markets.stocks') ?? '[]') as Symbol[] } catch { return [] }
}
function keepStock(s: Symbol) {
  if (s.kind !== 'stock') return
  const all = [s, ...keptStocks().filter((x) => x.id !== s.id)].slice(0, 200)
  try { localStorage.setItem('demido.markets.stocks', JSON.stringify(all)) } catch { /* no storage: shown for now only */ }
}

/** The person's Tiingo token, for stocks: given once, kept in the vault (M21). */
function StocksKey({ onClose, onKept }: { onClose: () => void; onKept: (s: Stocks) => void }) {
  const [value, setValue] = useState('')
  const [busy, setBusy] = useState(false)
  const keep = async () => {
    setBusy(true)
    try { onKept(await coreSend<Stocks>('PUT', '/markets/stocks/key', { value: value.trim() })); toast('Stocks and ETFs can be found now.', undefined, 'task-done'); onClose() } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
    setBusy(false)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Stocks, with your Tiingo token"
      text={<>No stock prices come without a key. Tiingo gives a token for free, for your own use: its free plan lets you see its prices yourself, not show them to others, and answers 50 requests an hour, so Demido keeps a stock’s prices 5 to 30 minutes. Daily and weekly prices are adjusted for splits and dividends. The token is kept in Demido’s vault and sent only to Tiingo.</>}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || value.trim().length < 8} onClick={() => void keep()}>{busy ? 'A moment…' : 'Keep the token'}</Button></>}>
      <form className="app-stack" style={{ marginBlockStart: 'var(--d-space-16)' }} onSubmit={(e) => { e.preventDefault(); void keep() }}>
        <label className="d-field">
          <span className="d-field__label">Tiingo API token</span>
          <input className="d-input d-input--mono" type="password" autoComplete="off" spellCheck={false} autoFocus placeholder="Paste the token" value={value} onChange={(e) => setValue(e.target.value)} />
          <span className="d-field__help">At <a href="https://www.tiingo.com/account/api/token" target="_blank" rel="noreferrer noopener">tiingo.com</a>, once signed up: Account, API Token.</span>
        </label>
      </form>
    </Dialog>
  )
}
interface Candles { symbol: string; interval: number; from: string; candles: Candle[]; age_ms: number }
interface Plot { title: string; color: string; values: (number | null)[] }
interface Hline { price: number; title: string; color: string }
interface Ran { title: string; overlay: boolean; plots: Plot[]; hlines: Hline[]; strategy: Backtest | null }
interface PineError { line: number; col: number; message: string }
interface PineRan { ran: Ran | null; error: PineError | null; times: number[] }
interface BuiltIn { id: string; name: string; source: string }
interface Script { id: string; name: string; source: string; updated_at: number }
interface Written { session: string; source: string; tries: number; ran: Ran | null; error: string | null; mended: string[] }
/** A symbol's last price, and how far it moved since the day before. */
interface Quote { last: number; change: number }
/** A script on the chart: a built-in, a kept one, or the one in the editor. */
interface OnChart { key: string; name: string; ran: Ran; times: number[] }
/** The candles something was worked out on: it is never shown on others. */
const candlesAt = (symbol: string, interval: number, whole: boolean) => `${symbol}@${interval}${whole ? '@kept' : ''}`

const QUICK = [5, 15, 60, 240, 1440, 10080]
const WATCH_FIRST = ['BTC/EUR', 'ETH/EUR', 'SOL/EUR', 'XRP/EUR', 'EUR/USD', 'GBP/USD']
const FIRST_SCRIPT = '//@version=6\nindicator("My script", overlay=true)\nlen = input.int(10, "Length")\nplot(ta.ema(close, len), "EMA", color=color.green)'

const timeframe = (minutes: number): Timeframe => ({ label: LONG[minutes] ?? `${minutes} minutes`, minutes })
const change = (c: Candle[]) => (c.length > 1 ? ((c[c.length - 1].c - c[c.length - 2].c) / c[c.length - 2].c) * 100 : 0)

/** What the engine drew, as the chart draws it: its values put on the candles they belong to, by time. */
function drawerOf(on: OnChart, candles: Candle[]): Drawer {
  const index = new Map(candles.map((c, i) => [c.t, i]))
  const placed = on.ran.plots.map((p) => {
    const values: (number | null)[] = candles.map(() => null)
    on.times.forEach((t, k) => { const i = index.get(t); if (i !== undefined) values[i] = p.values[k] ?? null })
    return { ...p, values }
  })
  return {
    where: on.ran.overlay ? 'price' : 'pane',
    plot: () => ({
      lines: placed.map((p) => ({ values: p.values, color: p.color })),
      guides: on.ran.hlines.map((h) => h.price),
      read: (i) => placed.map((p) => (p.values[i] == null ? '–' : fmt(p.values[i] as number))).join(' · '),
    }),
  }
}

/** The search along the top: a symbol by its name, as you type; the star puts it in the watchlist. */
function Find({ symbols, watch, stocks, onOpen, onStar, onStocks }: { symbols: Symbol[]; watch: string[]; stocks: Stocks | null; onOpen: (s: Symbol) => void; onStar: (s: Symbol) => void; onStocks: () => void }) {
  const [q, setQ] = useState('')
  const [open, setOpen] = useState(false)
  const [at, setAt] = useState(0)
  const [found, setFound] = useState<Symbol[]>([])
  const [finding, setFinding] = useState(false)
  const box = useRef<HTMLDivElement>(null)
  const doc = useOwnDocument()
  const needle = q.trim().toLowerCase()
  // Stocks and ETFs from Tiingo's search (M22), asked a moment after typing stops: its free plan counts each search.
  useEffect(() => {
    if (!stocks?.key || needle.length < 2) { setFound([]); return }
    let alive = true
    setFinding(true)
    const timer = window.setTimeout(() => {
      void coreGet<Symbol[]>(`/markets/search?q=${encodeURIComponent(needle)}`).then((all) => { if (alive) setFound(all.filter((s) => s.kind === 'stock')) }, () => { if (alive) setFound([]) }).finally(() => { if (alive) setFinding(false) })
    }, 450)
    return () => { alive = false; window.clearTimeout(timer); setFinding(false) }
  }, [needle, stocks?.key])
  const own = symbols.filter((s) => !needle || `${s.id} ${s.name} ${s.kind}`.toLowerCase().includes(needle))
  const hits = [...own, ...found.filter((f) => !own.some((o) => o.id === f.id))].slice(0, 12)
  useEffect(() => {
    const away = (e: PointerEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false) }
    doc.addEventListener('pointerdown', away)
    return () => doc.removeEventListener('pointerdown', away)
  }, [doc])
  const go = (s: Symbol) => { onOpen(s); setQ(''); setOpen(false); (doc.activeElement as HTMLElement | null)?.blur() }
  return (
    <div className="mkr__find" ref={box}>
      <label className="d-input-wrap">
        <Icon icon={Search} />
        <input className="d-input" type="search" placeholder="Symbol or name" aria-label="Find a symbol" role="combobox" aria-expanded={open} aria-controls="mkr-hits" value={q}
          onFocus={() => setOpen(true)} onChange={(e) => { setQ(e.target.value); setAt(0); setOpen(true) }}
          onKeyDown={(e) => {
            if (e.key === 'ArrowDown') { e.preventDefault(); setAt((a) => Math.min(hits.length - 1, a + 1)) }
            else if (e.key === 'ArrowUp') { e.preventDefault(); setAt((a) => Math.max(0, a - 1)) }
            else if (isSend(e) && hits[at]) go(hits[at])
            else if (e.key === 'Escape' && !e.nativeEvent.isComposing) { setOpen(false); e.currentTarget.blur() }
          }} />
      </label>
      {open && (
        <ul className="d-menu app-pop mkr__hits" id="mkr-hits" role="listbox" aria-label="Symbols">
          {hits.map((s, i) => (
            <li key={s.id} role="option" aria-selected={i === at} className="mkr__hit" data-at={i === at ? '' : undefined} onPointerEnter={() => setAt(i)}>
              <button type="button" className="mkr__hit-name" onClick={() => go(s)}>
                <span className="d-mono">{s.id}</span><span className="d-text-tertiary">{s.name}</span>
                <span className="d-badge d-badge--outline">{KIND[s.kind] ?? s.kind}</span>
              </button>
              <Tip label={watch.includes(s.id) ? 'In the watchlist' : 'Add to the watchlist'}>
                <Button size="sm" variant="ghost" iconOnly pressed={watch.includes(s.id)} aria-label={`Watch ${s.id}`} onClick={() => onStar(s)}><Icon icon={Star} size="sm" /></Button>
              </Tip>
            </li>
          ))}
          {finding && <li className="mkr__none"><Glyph name="task-running" busy /> Asking Tiingo for stocks…</li>}
          {!hits.length && !finding && <li className="mkr__none">No symbol matches{stocks?.key ? ', here or at Tiingo' : ''}.</li>}
          {stocks && !stocks.key && (
            <li className="mkr__none"><button type="button" className="d-button d-button--sm d-button--ghost" onClick={() => { setOpen(false); onStocks() }}>Stocks and ETFs: add your Tiingo token…</button></li>
          )}
          {stocks?.key && !needle && <li className="mkr__none d-type-caption d-text-tertiary">Stocks from Tiingo, with your token: {stocks.asked_this_hour} of its {stocks.per_hour} requests this hour.</li>}
        </ul>
      )}
    </div>
  )
}

const EXAMPLE_STRATEGY = `//@version=6
strategy("EMA cross", overlay=true, initial_capital=10000, default_qty_type=strategy.percent_of_equity, default_qty_value=100, commission_value=0.1)
fast = ta.ema(close, input.int(9, "Fast"))
slow = ta.ema(close, input.int(21, "Slow"))
plot(fast, "Fast", color=color.green)
plot(slow, "Slow", color=color.red)
if ta.crossover(fast, slow)
    strategy.entry("Long", strategy.long)
if ta.crossunder(fast, slow)
    strategy.close("Long")`
const SOURCE_KEY = 'demido.markets.source'

/** The Pine editor, under the chart: the script, run it, keep it, or have a model write it. It stays while the
    tester is in front, so that what is on the chart runs again on each new candle, symbol or timeframe. */
function PinePanel({ symbol, interval, whole, stamp, source, onSource, onReplace, runAsk, offAsk, hidden, tabs, onRan, onTester, onClose }: {
  symbol: string; interval: number; whole: boolean
  /** Changes with each new candle: what is on the chart runs again. */
  stamp: string
  source: string; onSource: (s: string) => void
  /** Another script in place of the one there, which can be had back. */
  onReplace: (s: string, said: string) => void
  /** Changes when the window asks for the editor's script to run (an example put in it). */
  runAsk: number
  /** Changes when the script was taken off the chart from the chart itself. */
  offAsk: number
  hidden: boolean; tabs: React.ReactNode
  onRan: (r: { at: string; on: OnChart } | null) => void; onTester: () => void; onClose: () => void
}) {
  const navigate = useNavigate()
  const [error, setError] = useState<PineError | string | null>(null)
  const here = candlesAt(symbol, interval, whole)
  const [got, setGot] = useState<{ at: string; ran: Ran | null } | null>(null)
  const ran = got?.at === here ? got.ran : null
  const { data: scripts = [] } = useRead<Script[]>('/markets/scripts')
  const [kept, setKept] = useState<Script | null>(null)
  const [request, setRequest] = useState('')
  const [writing, setWriting] = useState(false)
  const [written, setWritten] = useState<Written | null>(null)
  // The script that is on the chart, run again as the candles change; not the one being edited since.
  const onChart = useRef<string | null>(null)
  /** Counts the runs: only the last one asked for is put on the chart. */
  const runs = useRef(0)
  const run = async (src = source) => {
    const mine = ++runs.current
    try {
      const r = await coreSend<PineRan>('POST', '/markets/pine/run', { source: src, symbol, interval, history: whole })
      if (runs.current !== mine) return
      setGot({ at: here, ran: r.ran })
      setError(r.error)
      onChart.current = r.ran ? src : null
      onRan(r.ran ? { at: here, on: { key: 'editor', name: r.ran.title, ran: r.ran, times: r.times } } : null)
    } catch (e) { if (runs.current === mine) setError((e as Error).message) }
  }
  const runNow = useRef(run)
  runNow.current = run
  const sourceNow = useRef(source)
  sourceNow.current = source
  useEffect(() => {
    if (onChart.current) void run(onChart.current)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [symbol, interval, whole, stamp])
  useEffect(() => {
    if (runAsk) void run()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [runAsk])
  const off = () => { runs.current++; setGot(null); setError(null); onChart.current = null; onRan(null) }
  useEffect(() => {
    if (offAsk) off()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [offAsk])
  const keep = async () => {
    const name = source.match(/(?:indicator|strategy)\(\s*(?:title\s*=\s*)?["']([^"']+)/)?.[1] ?? 'Script'
    try {
      const k = await coreSend<Script>('PUT', '/markets/scripts', { id: kept?.id, name, source })
      setKept(k)
      await readNow('/markets/scripts')
      toast(`Kept on this computer: ${k.name}.`, undefined, 'task-done')
    } catch (e) { toast(`Not kept. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const write = async () => {
    if (!request.trim() || writing) return
    setWriting(true); setWritten(null)
    try {
      const w = await coreSend<Written>('POST', '/markets/pine/write', { request, symbol, interval, source, session: written?.session })
      setWritten(w)
      const put = () => {
        onSource(w.source)
        setError(w.error)
        if (w.ran) void runNow.current(w.source)
      }
      // Typed in meanwhile: the person's script stays, and the model's is had by asking.
      if (sourceNow.current !== source) toast('You changed the script while Demido was writing, so yours was left as it is.', { label: 'Use what it wrote', run: put })
      else put()
    } catch (e) { toast(`Not written. ${(e as Error).message}`, undefined, 'task-failed') }
    setWriting(false)
  }
  const test = ran?.strategy
  return (
    <section className="mk__pine" aria-label="Pine editor" hidden={hidden}>
      <div className="mk__pine-bar">
        {tabs}
        {scripts.length > 0 && (
          <select className="d-input" aria-label="Kept scripts" value={kept?.id ?? ''} onChange={(e) => { const s = scripts.find((x) => x.id === e.target.value); if (s) { setKept(s); onReplace(s.source, `Opened ${s.name}.`); void run(s.source) } }}>
            <option value="">Kept scripts…</option>
            {scripts.map((s) => <option key={s.id} value={s.id}>{s.name}</option>)}
          </select>
        )}
        <Button size="sm" variant="primary" onClick={() => void run()}><Icon icon={Play} size="sm" />Run on the chart</Button>
        <Button size="sm" variant="ghost" onClick={() => void keep()}><Icon icon={Save} size="sm" />Keep</Button>
        {kept && <Button size="sm" variant="ghost" onClick={() => void coreSend('DELETE', `/markets/scripts/${kept.id}`).then(() => { setKept(null); return readNow('/markets/scripts') }, (e: Error) => toast(`Not deleted. ${e.message}`, undefined, 'task-failed'))}><Icon icon={Trash2} size="sm" />Delete</Button>}
        {ran && <Button size="sm" variant="ghost" onClick={off}>Off the chart</Button>}
        <span className="app-spacer" />
        <Tip label="Puts the script on the clipboard. Pasting it into TradingView is yours to do."><Button size="sm" variant="ghost" iconOnly aria-label="Copy for TradingView" onClick={() => void copyText(source, 'The script is on the clipboard.')}><Icon icon={Copy} size="sm" /></Button></Tip>
        <Tip label="Close the editor"><Button size="sm" variant="ghost" iconOnly aria-label="Close the editor" onClick={onClose}><Icon icon={X} size="sm" /></Button></Tip>
      </div>
      <textarea className="files__edit mk__code" spellCheck={false} aria-label="The script" value={source} onChange={(e) => onSource(e.target.value)}
        onKeyDown={(e) => { if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') { e.preventDefault(); void run() } }} />
      <div className="mk__pine-side">
        {error && <Signal level="caution">{typeof error === 'string' ? error : `Line ${error.line}, column ${error.col}: ${error.message}`}</Signal>}
        {ran && !error && !test && <p className="d-type-caption d-text-secondary">{ran.title}: {ran.plots.length} {ran.plots.length === 1 ? 'line' : 'lines'}{ran.overlay ? ', over the candles' : ', in a pane of its own'}.</p>}
        {ran && !error && test && (
          <div className="mk__summary">
            <p className="d-type-caption d-text-secondary">{ran.title}, a strategy: {test.figures.closed_trades} closed {test.figures.closed_trades === 1 ? 'trade' : 'trades'}, net <span className="d-mono" data-sign={test.figures.net_profit > 0 ? 'up' : test.figures.net_profit < 0 ? 'down' : undefined}>{test.figures.net_profit_pct >= 0 ? '+' : '−'}{Math.abs(test.figures.net_profit_pct).toFixed(2)}%</span>{test.figures.percent_profitable != null ? `, ${test.figures.percent_profitable.toFixed(1)}% profitable` : ''}.</p>
            <Button size="sm" onClick={onTester}><Icon icon={FlaskConical} size="sm" />Open the strategy tester</Button>
          </div>
        )}
        <label className="d-field">
          <span className="d-field__label">Ask Demido to write or change it</span>
          <textarea className="d-input" rows={3} placeholder="A strategy that buys when the RSI crosses above 30 and sells above 70…" value={request} onChange={(e) => setRequest(e.target.value)}
            onKeyDown={(e) => { if (isSend(e)) { e.preventDefault(); void write() } }} />
        </label>
        <Button size="sm" disabled={writing || !request.trim()} onClick={() => void write()}><Icon icon={writing ? RefreshCw : Sparkles} size="sm" />{writing ? 'Writing…' : 'Write with Demido'}</Button>
        {written && <Button size="sm" variant="ghost" onClick={() => navigate(`/sessions/${encodeURIComponent(written.session)}`)}>{written.tries} {written.tries === 1 ? 'try' : 'tries'}, in its session</Button>}
        {written && written.mended.length > 0 && <p className="d-type-caption d-text-secondary">Mended by Demido so that it runs: {written.mended.join('; ')}.</p>}
        <Brief className="d-type-caption d-text-tertiary" text={"Demido's engine reads a part of the language (research notes 33 and 63), indicators and strategies with if blocks, and is not TradingView's: a script can behave differently there. Pine Script is TradingView's trademark; Demido is not affiliated with TradingView. A model writes, Demido runs it, and hands the error back to be mended, three tries at most. Ctrl+Enter runs the script."} />
      </div>
    </section>
  )
}

/** What a saved layout holds (M30). */
interface Kept { symbol: string; interval: number; type: ChartType; on: string[]; compare: string[]; whole: boolean; drawings: Record<string, Drawn[]> }
const LAYOUT_KEY = 'demido.markets.layout'
const INTERVAL_KEY = 'demido.markets.interval'
const DRAWINGS_KEY = 'demido.markets.drawn'
/** Where they were kept by position, before they were kept by time. */
const OLD_DRAWINGS_KEY = 'demido.markets.drawings'
const COMPARE_KEY = 'demido.markets.compare'
const stored = <T,>(key: string, none: T): T => { try { const v = localStorage.getItem(key); return v == null ? none : (JSON.parse(v) as T) } catch { return none } }
const store = (key: string, value: unknown) => { try { if (value == null) localStorage.removeItem(key); else localStorage.setItem(key, JSON.stringify(value)) } catch { /* no storage: kept for now only */ } }

const candlesPath = (symbol: string, interval: number, more = '') => `/markets/candles?symbol=${encodeURIComponent(symbol)}&interval=${interval}${more}`
const timesOf = (symbol: string, interval: number, whole: boolean) => coreGet<Candles>(candlesPath(symbol, interval, whole ? '&history=true' : '')).then((d) => d.candles.map((c) => c.t))
const lostDrawings = (n: number) => { if (n) toast(`${n === 1 ? 'A drawing' : `${n} drawings`} made before this version could not be kept: ${n === 1 ? 'it did' : 'they did'} not say which candles ${n === 1 ? 'it was' : 'they were'} on. New ones stay where you draw them.`) }

const NO_SYMBOLS: Symbol[] = []
const NO_HISTORIES: History[] = []
const NO_ALERTS: Alert[] = []
const NO_LAYOUTS: Layout[] = []
const NO_BUILT_IN: BuiltIn[] = []
const NO_RESULTS: Record<string, OnChart> = {}
const NO_CANDLES: Candle[] = []
const NO_DRAWINGS: Drawn[] = []

export function Markets() {
  const { data: own = NO_SYMBOLS } = useRead<Symbol[]>('/markets/symbols')
  const { data: stocks = null } = useRead<Stocks>('/markets/stocks')
  const [askingKey, setAskingKey] = useState(false)
  const [opened, setOpened] = useState<Symbol[]>(keptStocks)
  const symbols = useMemo(() => [...own, ...opened.filter((s) => !own.some((o) => o.id === s.id))], [own, opened])
  const remember = (s: Symbol) => { if (s.kind === 'stock') { keepStock(s); setOpened(keptStocks()) } }
  const [symbol, setSymbolKept] = useState(() => { try { return localStorage.getItem('demido.markets.symbol') ?? 'BTC/EUR' } catch { return 'BTC/EUR' } })
  const [interval, setIntervalKept] = useState(() => stored(INTERVAL_KEY, 1440))
  const setInterval = (minutes: number) => { setIntervalKept(minutes); store(INTERVAL_KEY, minutes) }
  // The one ask panel (I26): in the side column while it is open.
  const [askOpen, setAskOpen] = useState(false)
  const type = useSetting<ChartType>('markets.type', 'candles')
  const watch = useSetting<string[]>('markets.watch', WATCH_FIRST)
  const [quotes, setQuotes] = useState<Record<string, Quote>>({})
  const { data: builtIn = NO_BUILT_IN } = useRead<BuiltIn[]>('/markets/built-in')
  const on = useSetting<string[]>('markets.on', ['ema20'])
  const [worked, setWorked] = useState<{ at: string; all: Record<string, OnChart> } | null>(null)
  const [edited, setEditor] = useState<{ at: string; on: OnChart } | null>(null)
  const [hidden, setHidden] = useState<string[]>([])
  const [tool, setTool] = useState<Tool>('cursor')
  const [drawings, setDrawingsNow] = useState<Record<string, Drawn[]>>(() => stored(DRAWINGS_KEY, {}))
  const setDrawings = (d: Record<string, Drawn[]>) => { setDrawingsNow(d); store(DRAWINGS_KEY, d) }
  const [hideDrawings, setHideDrawings] = useState(false)
  const [dock, setDock] = useState<'pine' | 'tester' | null>(null)
  const [source, setSourceNow] = useState(() => stored(SOURCE_KEY, FIRST_SCRIPT))
  const setSource = (s: string) => { setSourceNow(s); store(SOURCE_KEY, s) }
  const replaceSource = (s: string, said: string) => {
    if (s !== source && source.trim() && source !== FIRST_SCRIPT) toast(said, { label: 'Back to what was there', run: () => setSource(source) })
    setSource(s)
  }
  const [runAsk, setRunAsk] = useState(0)
  const [offAsk, setOffAsk] = useState(0)
  const [side, setSide] = useState(true)
  const [view, setView] = useState<'watch' | 'alerts'>('watch')
  // The history kept on this computer (M24): shown on the chart, and what scripts run over, when asked.
  const { data: histories = NO_HISTORIES } = useRead<History[]>('/markets/history')
  const [whole, setWhole] = useState(false)
  const [historyOpen, setHistoryOpen] = useState(false)
  const { data: alerts = NO_ALERTS } = useRead<Alert[]>('/markets/alerts')
  const [alertAt, setAlertAt] = useState<number | null>(null)
  const { data: saved } = useRead<Layout[]>('/markets/layouts')
  const layouts = saved ?? NO_LAYOUTS
  const [layoutId, setLayoutId] = useState<string | null>(() => stored<string | null>(LAYOUT_KEY, null))
  const [saving, setSaving] = useState(false)
  const [compare, setCompareNow] = useState<string[]>(() => stored(COMPARE_KEY, []))
  const setCompare = (next: string[] | ((was: string[]) => string[])) => setCompareNow((was) => { const c = typeof next === 'function' ? next(was) : next; store(COMPARE_KEY, c); return c })
  const [comparing, setComparing] = useState(false)
  const [compared, setCompared] = useState<Record<string, Candle[]>>({})
  const [focus, setFocus] = useState<{ i: number; at: number } | null>(null)
  const [params, setParams] = useSearchParams()
  const colours = useCandleColours()
  const sym = symbols.find((s) => s.id === symbol)
  const kept = histories.find((h) => h.symbol === symbol && h.interval === interval)
  const overHistory = whole && !!kept
  // Everything worked out from candles is kept with what those candles are, and shown only over the same ones: an
  // answer about the symbol that was open before is never put under this one's name.
  const here = candlesAt(symbol, interval, overHistory)
  const hereNow = useRef(here)
  hereNow.current = here
  const { data = null, error: problem, again: read } = useRead<Candles>(`candles/${here}`, () => coreGet<Candles>(candlesPath(symbol, interval, overHistory ? '&history=true' : '')))
  /** Has the core ask the feed itself, and then reads what it gave. */
  const readFresh = () => (overHistory ? read() : coreGet(candlesPath(symbol, interval, '&fresh=true')).then(read, (e: Error) => toast(`The feed was not read. ${e.message}`, undefined, 'task-failed')))
  const results = worked?.at === here ? worked.all : NO_RESULTS
  const editor = edited?.at === here ? edited.on : null

  const setSymbol = (id: string) => {
    setSymbolKept(id)
    try { localStorage.setItem('demido.markets.symbol', id) } catch { /* no storage: it is chosen for now only */ }
    const s = symbols.find((x) => x.id === id)
    if (s && !s.intervals.includes(interval)) setInterval(s.intervals.includes(1440) ? 1440 : s.intervals[0])
  }
  const star = (id: string) => setSetting('markets.watch', watch.includes(id) ? watch.filter((x) => x !== id) : [...watch, id])
  const readStocks = () => refresh('/markets/stocks')
  const readHistories = () => refresh('/markets/history')
  const readAlerts = () => refresh('/markets/alerts')
  const readLayouts = () => readNow('/markets/layouts')

  useEffect(() => {
    const off = [onCoreEvent('markets.alerts', readAlerts), onCoreEvent('markets.alert', readAlerts), onCoreEvent('markets.history', readHistories)]
    return () => off.forEach((f) => f())
  }, [])
  /** Opened for one symbol: that is what it shows, not the layout's. */
  const cameFor = useRef(false)
  // A notice of an alert opens its chart: #/markets?symbol=…
  useEffect(() => {
    const asked = params.get('symbol')
    if (!asked) return
    cameFor.current = true
    setSymbol(asked)
    setParams((p) => { p.delete('symbol'); return p }, { replace: true })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [params])
  useEffect(() => {
    // Asked again while the screen is open: the core keeps an answer a quarter of its interval, 15 s at least.
    const every = window.setInterval(() => void readNow(`candles/${here}`), 30_000)
    return () => window.clearInterval(every)
  }, [here])
  // The watchlist's prices: each symbol's last two days, from the same feeds, kept by the core.
  useEffect(() => {
    let alive = true
    const quote = () => watch.forEach((id) => void coreGet<Candles>(`/markets/candles?symbol=${encodeURIComponent(id)}&interval=1440`).then((d) => {
      const c = d.candles
      if (alive && c.length) setQuotes((q) => ({ ...q, [id]: { last: c[c.length - 1].c, change: change(c) } }))
    }, () => {}))
    quote()
    const every = window.setInterval(quote, 60_000)
    return () => { alive = false; window.clearInterval(every) }
  }, [watch.join(',')])
  // The symbols compared with this one, at its timeframe: their kept history too when the chart shows this one's.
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [compare.join(','), interval, overHistory, histories.length])
  // The built-in indicators on the chart, worked out by the engine each time the candles change.
  useEffect(() => {
    if (!data) return
    for (const id of on) {
      const b = builtIn.find((x) => x.id === id)
      if (b) void inOrder(`pine/${here}/${id}`, () => coreSend<PineRan>('POST', '/markets/pine/run', { source: b.source, symbol, interval, history: overHistory }), (r) => {
        if (r.ran && hereNow.current === here) setWorked((w) => ({ at: here, all: { ...(w?.at === here ? w.all : {}), [id]: { key: id, name: b.name, ran: r.ran!, times: r.times } } }))
      }, () => {})
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data, on.join(','), builtIn.length])

  const candles = data?.candles ?? NO_CANDLES
  const times = useMemo(() => candles.map((c) => c.t), [candles])
  const index = useMemo(() => new Map(candles.map((c, i) => [c.t, i])), [candles])
  const shown: Shown[] = useMemo(() => {
    const all = [...on.map((id) => results[id]).filter((r): r is OnChart => !!r), ...(editor ? [editor] : [])]
    return all.map((o) => ({ key: o.key, name: o.name, hidden: hidden.includes(o.key), drawer: drawerOf(o, candles) }))
  }, [on, results, editor, hidden, candles])
  const test = editor?.ran.strategy ?? null
  // The strategy's orders, on the candles they filled in; those older than the chart's candles are not drawn.
  const marks: Mark[] = useMemo(() => {
    if (!test || hidden.includes('editor')) return []
    const out: Mark[] = []
    const cut = (s: string) => (s.length > 14 ? `${s.slice(0, 13)}…` : s)
    for (const t of test.trades) {
      const dir = t.long ? 'long' : 'short'
      const e = index.get(t.entry.time)
      if (e !== undefined) out.push({ i: e, long: t.long, exit: false, label: cut(t.entry.signal), title: `Entry ${dir} #${t.n}: ${t.entry.signal}, ${t.qty.toLocaleString(undefined, { maximumFractionDigits: 8 })} at ${fmt(t.entry.price)}` })
      const x = t.exit ? index.get(t.exit.time) : undefined
      if (t.exit && x !== undefined) out.push({ i: x, long: t.long, exit: true, label: cut(t.exit.signal), title: `Exit ${dir} #${t.n}: ${t.exit.signal}, at ${fmt(t.exit.price)}, ${t.profit >= 0 ? '+' : '−'}${Math.abs(t.profit_pct).toFixed(2)}%` })
    }
    return out
  }, [test, index, hidden])
  const comparedLines: Compared[] = useMemo(() => compare.map((id, k) => {
    const values: (number | null)[] = candles.map(() => null)
    const by = new Map((compared[candlesAt(id, interval, overHistory)] ?? []).map((c) => [c.t, c.c]))
    // A market closed at weekends keeps its last close, so the line goes on as TradingView's does.
    let lastSeen: number | null = null
    candles.forEach((c, i) => { const v = by.get(c.t); if (v != null) lastSeen = v; values[i] = v ?? lastSeen })
    return { key: id, name: id, color: COMPARE_COLOURS[k % COMPARE_COLOURS.length], values }
  }), [compare, compared, candles, interval, overHistory])
  const last = candles[candles.length - 1]
  const moved = change(candles)
  const turn = (id: string) => setSetting('markets.on', on.includes(id) ? on.filter((x) => x !== id) : [...on, id])
  const indicators: MenuEntry[] = [
    { kind: 'label', label: "Demido's built-ins, worked out here" },
    ...builtIn.map((b) => ({ label: b.name, checked: on.includes(b.id), onSelect: () => turn(b.id) })),
    { kind: 'sep' },
    { label: 'Write or paste a script…', lead: <Icon icon={Code} size="sm" />, onSelect: () => setDock('pine') },
  ]
  const tf = timeframe(interval)
  const myDrawings = drawings[symbol] ?? NO_DRAWINGS
  const placed = useMemo(() => onCandles(myDrawings, times, interval), [myDrawings, times, interval])
  const onThis = alerts.filter((a) => a.symbol === symbol && a.state === 'on')

  // Layouts (M30): what the chart is, saved by itself a moment after it changes while a layout is open.
  const snapshot: Kept = { symbol, interval, type, on, compare, whole, drawings }
  const shot = JSON.stringify(snapshot)
  const applied = useRef<string | null>(null)
  /** Saves what was changed and is not saved yet. */
  const unsaved = useRef<(() => void) | null>(null)
  const current = layouts.find((l) => l.id === layoutId) ?? null
  const keepLayout = async (id: string | undefined, name: string, quiet = false) => {
    setSaving(true)
    try {
      const l = await coreSend<Layout>('PUT', '/markets/layouts', { id, name, layout: snapshot })
      applied.current = shot
      setLayoutId(l.id); store(LAYOUT_KEY, l.id)
      await readLayouts()
      if (!quiet) toast(`Layout saved: ${l.name}.`, undefined, 'task-done')
      return true
    } catch (e) { toast(`Not saved. ${(e as Error).message}`, undefined, 'task-failed'); return false } finally { setSaving(false) }
  }
  useEffect(() => {
    if (!current || applied.current === shot) { unsaved.current = null; return }
    if (applied.current == null) { applied.current = shot; return }
    unsaved.current = () => { unsaved.current = null; void keepLayout(current.id, current.name, true) }
    const timer = window.setTimeout(() => unsaved.current?.(), 1500)
    return () => window.clearTimeout(timer)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shot, current?.id])
  // A change made just before Markets is closed is saved too.
  useEffect(() => {
    const now = () => unsaved.current?.()
    window.addEventListener('pagehide', now)
    return () => { window.removeEventListener('pagehide', now); now() }
  }, [])
  const openings = useRef(0)
  const openLayout = async (l: Layout) => {
    // What was changed in the layout before this one is saved in that one first.
    if (l.id !== layoutId) unsaved.current?.()
    const mine = ++openings.current
    const k = l.layout as Partial<Omit<Kept, 'drawings'>> & { drawings?: Old }
    let drawn: Record<string, Drawn[]> | null = null
    if (k.drawings) {
      try {
        const got = await mended(k.drawings, k, timesOf)
        if (openings.current !== mine) return
        drawn = got.drawn
        lostDrawings(got.lost)
      } catch (e) { if (openings.current === mine) toast(`The layout was not opened: its drawings need its candles. ${(e as Error).message}`, undefined, 'task-failed'); return }
    }
    if (k.symbol) { setSymbolKept(k.symbol); try { localStorage.setItem('demido.markets.symbol', k.symbol) } catch { /* for now only */ } }
    if (k.interval) setInterval(k.interval)
    if (k.type) setSetting('markets.type', k.type)
    if (k.on) setSetting('markets.on', k.on)
    setCompare(k.compare ?? [])
    setWhole(!!k.whole)
    if (drawn) setDrawings(drawn)
    applied.current = JSON.stringify({ ...snapshot, ...k })
    setLayoutId(l.id); store(LAYOUT_KEY, l.id)
  }
  // Markets opens as the layout that was open is now: it may have been changed in another window since. Not when the
  // person did something with the chart before that was known.
  const shotNow = useRef(shot)
  shotNow.current = shot
  useEffect(() => {
    void readLayouts().then(() => {
      const kept = known<Layout[]>('/markets/layouts')?.find((l) => l.id === layoutId)
      if (kept && !cameFor.current && shotNow.current === shot) void openLayout(kept)
    })
    // Once, as Markets opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])
  // The drawings of this browser from before they were kept by time: mended once, by the layout that was open.
  const mending = useRef(false)
  useEffect(() => {
    if (!saved || mending.current) return
    const old = stored<Old | null>(OLD_DRAWINGS_KEY, null)
    if (!old) return
    mending.current = true
    mended(old, (current?.layout as Partial<Kept> | undefined) ?? null, timesOf).then(({ drawn, lost }) => {
      setDrawingsNow((now) => { const all = { ...drawn, ...now }; store(DRAWINGS_KEY, all); return all })
      store(OLD_DRAWINGS_KEY, null)
      lostDrawings(lost)
    }, () => { mending.current = false })
  }, [saved])
  const showTrade = (time: number) => {
    const i = index.get(time)
    if (i === undefined) { toast(kept && !overHistory ? 'That trade is before the chart’s first candle: show the kept history on the chart to see it.' : 'That trade is before the chart’s first candle.'); return }
    setFocus({ i, at: Date.now() })
  }
  const dockTabs = <Segmented small label="Under the chart" value={dock ?? 'pine'} onChange={(v) => setDock(v)} options={[{ value: 'pine', label: 'Pine editor' }, { value: 'tester', label: test ? 'Strategy tester •' : 'Strategy tester' }]} />

  return (
    <div className="mkr" data-side={side || askOpen ? '' : undefined} style={colours.vars}>
      <section className="chat mk" data-pine={dock ? '' : undefined} aria-label="Chart">
        <header className="mkr__top">
          <Find symbols={symbols} watch={watch} stocks={stocks} onOpen={(s) => { remember(s); setSymbol(s.id); readStocks() }} onStar={(s) => { remember(s); star(s.id) }} onStocks={() => setAskingKey(true)} />
          <span className="mkr__name"><span className="chat__title d-mono">{symbol}</span><span className="d-text-tertiary">{sym?.name}</span></span>
          {last && <span className="d-mono mkr__price">{fmt(last.c)}</span>}
          {last && <span className="d-badge mk__change" data-up={moved >= 0 ? '' : undefined}>{moved >= 0 ? '▲' : '▼'} {Math.abs(moved).toFixed(2)}%</span>}
          {data && problem && <Tip label={`These are the last prices that came. ${problem}`}><span className="d-badge d-badge--outline" tabIndex={0}>Not updated</span></Tip>}
          <span className="app-spacer" />
          <LayoutMenu layouts={layouts} current={current} saving={saving}
            onOpen={(l) => void openLayout(l)} onSave={(name) => (name == null && current ? keepLayout(current.id, current.name) : keepLayout(undefined, name ?? 'My layout'))}
            onRename={(l, name) => (l.id === current?.id ? keepLayout(l.id, name) : coreSend('PUT', '/markets/layouts', { id: l.id, name, layout: l.layout }).then(() => { void readLayouts(); return true }, (e: Error) => { toast(e.message, undefined, 'task-failed'); return false }))}
            onDelete={(l) => void coreSend('DELETE', `/markets/layouts/${l.id}`).then(() => { if (l.id === layoutId) { setLayoutId(null); store(LAYOUT_KEY, null); applied.current = null } void readLayouts(); toast(`Deleted the layout ${l.name}.`) })} />
          <Tip label="Ask about this chart, beside it"><Button size="sm" variant="ghost" pressed={askOpen} disabled={!candles.length} onClick={() => setAskOpen(!askOpen)}><Icon icon={MessagesSquare} size="sm" />Ask Demido</Button></Tip>
          <Tip label="Ask the feed again now"><Button size="sm" variant="ghost" iconOnly aria-label="Ask the feed again" onClick={() => void readFresh()}><Icon icon={RefreshCw} size="sm" /></Button></Tip>
          <Tip label={side ? 'Hide the watchlist' : 'Show the watchlist'}><Button size="sm" variant="ghost" iconOnly aria-label={side ? 'Hide the watchlist' : 'Show the watchlist'} pressed={side} onClick={() => setSide(!side)}><Icon icon={side ? PanelRightClose : PanelRight} size="sm" /></Button></Tip>
        </header>
        <div className="mk__bar">
          {/* The kit's control holds six: the common ones, and the rest in a menu, as TradingView keeps favourites. */}
          {(() => {
            const all = sym?.intervals ?? [1440]
            const quick = all.length <= 6 ? all : all.filter((i) => QUICK.includes(i))
            const rest = all.filter((i) => !quick.includes(i))
            return (
              <>
                <Segmented small label="Timeframe" value={quick.includes(interval) ? String(interval) : ''} onChange={(v) => setInterval(Number(v))} options={quick.map((i) => ({ value: String(i), label: LABEL[i] ?? `${i}m` }))} />
                {rest.length > 0 && <Menu trigger={<Button size="sm" variant="ghost" pressed={!quick.includes(interval)}>{quick.includes(interval) ? 'More' : LABEL[interval]}<Icon icon={ChevronDown} size="sm" /></Button>}
                  items={[{ kind: 'label', label: 'Timeframe' }, ...all.map((i) => ({ label: LONG[i] ?? `${i} minutes`, hint: LABEL[i], checked: i === interval, onSelect: () => setInterval(i) }))]} />}
              </>
            )
          })()}
          <Menu trigger={<Button size="sm" variant="ghost"><Icon icon={type === 'line' || type === 'area' ? LineChart : ChartCandlestick} size="sm" />{TYPES.find((t) => t.value === type)?.label}<Icon icon={ChevronDown} size="sm" /></Button>}
            items={[{ kind: 'label', label: 'Chart type' }, ...TYPES.map((t) => ({ label: t.label, checked: t.value === type, onSelect: () => setSetting('markets.type', t.value) }))]} />
          <Menu trigger={<Button size="sm" variant="ghost"><Icon icon={Plus} size="sm" />Indicators<span className="d-text-tertiary">{shown.length}</span></Button>} items={indicators} />
          <Tip label="Compare other symbols with this one, in percent"><Button size="sm" variant="ghost" pressed={compare.length > 0} onClick={() => setComparing(true)}><Icon icon={CirclePlus} size="sm" />Compare{compare.length > 0 && <span className="d-text-tertiary">{compare.length}</span>}</Button></Tip>
          <Tip label="Years of candles, kept on this computer"><Button size="sm" variant="ghost" onClick={() => setHistoryOpen(true)}><Icon icon={HistoryIcon} size="sm" />History</Button></Tip>
          {kept && <Tip label={overHistory ? 'Show the feed’s newest candles' : `Show the ${kept.count.toLocaleString()} candles kept, from ${new Date(kept.first ?? 0).toLocaleDateString()}`}><Button size="sm" variant="ghost" pressed={overHistory} onClick={() => setWhole(!overHistory)}>{overHistory ? `Kept history · ${candles.length.toLocaleString()}` : 'Kept history'}</Button></Tip>}
          <span className="app-spacer" />
          <Button size="sm" variant="ghost" pressed={dock === 'pine'} onClick={() => setDock(dock === 'pine' ? null : 'pine')}><Icon icon={Code} size="sm" />Pine editor</Button>
          <Button size="sm" variant="ghost" pressed={dock === 'tester'} onClick={() => setDock(dock === 'tester' ? null : 'tester')}><Icon icon={FlaskConical} size="sm" />Strategy tester</Button>
        </div>
        <div className="mk__stage">
          <div className="mk__tools" role="toolbar" aria-label="Drawing tools" aria-orientation="vertical">
            {TOOLS.map((t) => <Tip key={t.value} side="right" label={t.label}><Button variant="ghost" size="sm" iconOnly pressed={tool === t.value} aria-label={t.label} onClick={() => setTool(t.value)}><Icon icon={t.icon} /></Button></Tip>)}
            <hr />
            <Tip side="right" label={hideDrawings ? 'Show the drawings' : 'Hide the drawings'}><Button variant="ghost" size="sm" iconOnly pressed={hideDrawings} aria-label="Hide the drawings" onClick={() => setHideDrawings(!hideDrawings)}><Icon icon={hideDrawings ? EyeOff : Eye} /></Button></Tip>
            <Tip side="right" label="Remove every drawing on this symbol"><Button variant="ghost" size="sm" iconOnly aria-label="Remove every drawing" disabled={!myDrawings.length} onClick={() => setDrawings({ ...drawings, [symbol]: [] })}><Icon icon={Trash2} /></Button></Tip>
          </div>
          {problem && !data ? <div className="mkr__cover"><Signal level="caution">{problem}</Signal></div>
            : !data ? <div className="mkr__cover"><Skeleton rows={4} /></div>
            : candles.length === 0 ? <div className="mkr__cover"><Empty icon={ChartCandlestick} title="No candles" text="The feed gave none for this timeframe." /></div>
            : <Chart key={here} all={candles} tf={tf} type={type} hollow={colours.style === 'hollow'} shown={shown} tool={tool} onToolDone={() => setTool('cursor')}
                drawings={placed} onDrawings={(d) => setDrawings({ ...drawings, [symbol]: byTime(d, myDrawings, times, interval) })} hideDrawings={hideDrawings}
                alerts={onThis.map((a) => ({ id: a.id, price: a.price }))} onAlert={(p) => setAlertAt(p)}
                title={`${symbol}, ${tf.label}`} times={times} marks={marks} compare={comparedLines} onUncompare={(id) => setCompare(compare.filter((x) => x !== id))} focus={focus}
                onHide={(key) => setHidden((h) => (h.includes(key) ? h.filter((x) => x !== key) : [...h, key]))}
                onRemove={(key) => (key === 'editor' ? setOffAsk((n) => n + 1) : turn(key))} />}
        </div>
        <PinePanel symbol={symbol} interval={interval} whole={overHistory} stamp={`${candles.length}:${last?.t}:${last?.c}`} source={source} onSource={setSource} onReplace={replaceSource} runAsk={runAsk} offAsk={offAsk}
          hidden={dock !== 'pine'} tabs={dockTabs} onRan={setEditor} onTester={() => setDock('tester')} onClose={() => setDock(null)} />
        <Tester name={test ? editor?.name ?? null : null} test={test} times={editor?.times ?? []} symbol={symbol} interval={LABEL[interval] ?? `${interval}m`} whole={overHistory} kept={!!kept} tabs={dockTabs}
          hidden={dock !== 'tester'} onWhole={setWhole} onHistory={() => setHistoryOpen(true)} onFocus={showTrade} onClose={() => setDock(null)}
          onExample={() => { replaceSource(EXAMPLE_STRATEGY, 'The example is in the editor.'); setDock('pine'); setRunAsk(Date.now()) }} />
      </section>

      {askOpen && candles.length > 0 && <AskBeside about={{ kind: 'chart', symbol, interval }} title={`About ${symbol}, ${tf.label}`} onClose={() => setAskOpen(false)}
        suggestions={['What did it do over this range?', 'When were its highest and lowest, and what came before each?', 'Describe the last few candles.']} />}
      {side && !askOpen && (
        <aside className="mkr__side" aria-label={view === 'watch' ? 'Watchlist' : 'Alerts'} data-view={view}>
          <div className="app-side__head">
            <Segmented small label="Show" value={view} onChange={setView} options={[{ value: 'watch', label: 'Watchlist' }, { value: 'alerts', label: alerts.some((a) => a.state === 'on') ? `Alerts ${alerts.filter((a) => a.state === 'on').length}` : 'Alerts' }]} />
            {view === 'watch' && <span className="d-type-caption d-text-tertiary">1D</span>}
          </div>
          {view === 'alerts' ? (
            <AlertsList alerts={alerts} symbol={symbol} price={last?.c ?? null} onOpen={(id) => setSymbol(id)} onChanged={readAlerts} />
          ) : (
          <div className="mkr__watch">
            {watch.length === 0 && <Empty icon={Star} title="Nothing watched" text="Star a symbol in the search above." />}
            <ul className="d-list">
              {watch.map((id) => {
                const s = symbols.find((x) => x.id === id)
                const q = quotes[id]
                return (
                  <li key={id} className="mk__watch">
                    <ContextMenu items={[
                      { label: 'Open', lead: <Icon icon={ChartCandlestick} size="sm" />, onSelect: () => setSymbol(id) },
                      { label: 'Compare with this chart', lead: <Icon icon={CirclePlus} size="sm" />, disabled: id === symbol || compare.includes(id) || compare.length >= COMPARE_COLOURS.length, onSelect: () => setCompare([...compare, id]) },
                      { label: 'Alert on it…', lead: <Icon icon={Bell} size="sm" />, onSelect: () => { setSymbol(id); setView('alerts') } },
                      { label: 'Remove from the watchlist', lead: <Icon icon={X} size="sm" />, onSelect: () => star(id) },
                    ]}>
                      <button type="button" className={cx('d-row', 'mkr__row')} aria-current={id === symbol} onClick={() => setSymbol(id)}>
                        <span className="d-row__text"><span className="d-row__title d-mono">{id}{alerts.some((a) => a.symbol === id && a.state === 'on') && <Icon icon={Bell} size="sm" />}</span><span className="d-row__sub">{s?.name ?? ''}</span></span>
                        <span className="mkr__quote">
                          <span className="d-mono">{q ? fmt(q.last) : '…'}</span>
                          {q && <span className="mk__change" data-up={q.change >= 0 ? '' : undefined}>{q.change >= 0 ? '+' : '−'}{Math.abs(q.change).toFixed(2)}%</span>}
                        </span>
                      </button>
                    </ContextMenu>
                    <button type="button" className="mk__mini" aria-label={`Remove ${id} from the watchlist`} onClick={() => star(id)}><Icon icon={X} size="sm" /></button>
                  </li>
                )
              })}
            </ul>
          </div>
          )}
          {last && view === 'watch' && (
            <section className="mkr__details" aria-label={`${symbol} in detail`}>
              <p className="mkr__details-head"><span className="d-mono">{symbol}</span><span className="d-text-tertiary">{tf.label}</span></p>
              <p className="mkr__big d-mono">{fmt(last.c)} <span className="mk__change" data-up={moved >= 0 ? '' : undefined}>{moved >= 0 ? '+' : '−'}{Math.abs(moved).toFixed(2)}%</span></p>
              <Facts rows={[
                ['Open', fmt(last.o)], ['High', fmt(last.h)], ['Low', fmt(last.l)], ['Volume', last.v ? fmt(last.v) : '–'],
                [overHistory ? 'Highest kept' : 'Highest shown', fmt(Math.max(...candles.map((c) => c.h)))], [overHistory ? 'Lowest kept' : 'Lowest shown', fmt(Math.min(...candles.map((c) => c.l)))],
                sym?.kind === 'stock'
                  ? ['From', data?.from ?? '', 'Tiingo, with your token: daily and weekly prices adjusted for splits and dividends, shorter ones from its consolidated feed in regular hours. Kept 5 to 30 minutes: its free plan answers 50 requests an hour.']
                  : ['From', data?.from ?? '', overHistory ? 'The history kept on this computer, up to the candle being made now. Asked again every 30 seconds while this is open.' : 'Public feeds, read by the core: no account, no key. Asked again every 30 seconds while this is open.'],
                ...(kept ? [['Kept here', `${kept.count.toLocaleString()} candles from ${new Date(kept.first ?? 0).toLocaleDateString()}`] as [string, string]] : []),
              ]} />
              {sym?.kind === 'stock' && data && data.age_ms > 30 * 60_000 && !overHistory && <Signal level="note">Shown as kept {Math.round(data.age_ms / 60_000)} minutes ago: this hour’s requests to Tiingo are almost used.</Signal>}
              <Signal level="note">Demido charts and tests. It does not place trades and gives no investment advice.</Signal>
            </section>
          )}
        </aside>
      )}
      {askingKey && <StocksKey onClose={() => setAskingKey(false)} onKept={(s) => changeKept<Stocks>('/markets/stocks', () => s)} />}
      {historyOpen && <HistoryDialog symbol={symbol} sym={sym} interval={interval} histories={histories} onClose={() => setHistoryOpen(false)} onChanged={readHistories}
        onShow={(s, i) => { if (s !== symbol) setSymbol(s); setInterval(i); setWhole(true) }} />}
      {alertAt != null && <AlertDialog symbol={symbol} price={alertAt} onClose={() => setAlertAt(null)} onDone={() => { readAlerts(); setView('alerts') }} />}
      {comparing && (
        <Dialog open onOpenChange={(o) => !o && setComparing(false)} title={`Compare with ${symbol}`} actions={<Button onClick={() => setComparing(false)}>Done</Button>}>
          <ComparePicker symbols={symbols} symbol={symbol} compare={compare} onAdd={(id) => setCompare([...compare, id])} onRemove={(id) => setCompare(compare.filter((x) => x !== id))} />
        </Dialog>
      )}
    </div>
  )
}

/** The person's own two colours, when they chose them over the ready-made ones. */
function CandleColours() {
  const { style, up, down } = useCandleColours()
  if (style !== 'custom') return <span className="d-type-caption d-text-tertiary">Set "Candle colours" to Custom first.</span>
  return (
    <span className="app-row">
      <input className="d-colorwell" type="color" aria-label="Colour of rising candles" value={up} onChange={(e) => setSetting('markets.up', e.target.value)} />
      <input className="d-colorwell" type="color" aria-label="Colour of falling candles" value={down} onChange={(e) => setSetting('markets.down', e.target.value)} />
    </span>
  )
}

export const feature: Feature = {
  id: 'markets', title: 'Markets', icon: ChartCandlestick, group: 'connect', order: 3, path: 'markets', Page: Markets,
  settings: [
    {
      id: 'markets', title: 'Markets', order: 7,
      settings: [
        {
          id: 'markets.candles', type: 'select', label: 'Candle colours', default: 'classic', options: CANDLE_OPTIONS,
          desc: 'How rising and falling candles are drawn.',
          details: 'Default: green rises, red falls. "Hollow and solid" tells them apart by shape, for anyone who cannot tell red from green. "Custom" uses your own two colours.',
        },
        { id: 'markets.colours', type: 'custom', label: 'Custom candle colours', desc: 'Rising, then falling. Used when Candle colours is set to Custom.', Control: CandleColours },
      ],
    },
  ],
}
