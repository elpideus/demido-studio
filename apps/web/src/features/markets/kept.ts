/* What Markets reads from the core and keeps in this browser, and how it is written in few letters. */
import { coreGet } from '@/data/core'
import { count, fullDay } from '@/ui/format'
import type { Drawn, Moment } from './drawings'

/* ───────── what the core gives ───────── */
export interface Symbol { id: string; name: string; kind: string; /** Where it is traded, or who publishes it. */ exchange?: string; /** Who gives its prices. */ from: string; intervals: number[] }
export interface Candle { t: number; o: number; h: number; l: number; c: number; v: number }
export interface Candles { symbol: string; interval: number; from: string; candles: Candle[]; age_ms: number }
/** A page of what is before a chart's first candle (M35). `first`: there is nothing before it; `note` says why, when there should be. */
export interface Older { symbol: string; interval: number; candles: Candle[]; from: string; first: boolean; note: string | null }
/** What a search found (M34): `total` counts those not given too; `problem` says why something may be missing. */
export interface Found { symbols: Symbol[]; total: number; kinds: string[]; exchanges: string[]; problem: string | null }
/** Stocks (M21): the person's Tiingo token (never its value), and this hour's requests of its free plan's 50. */
export interface Stocks { key: { ends_with: string } | null; asked_this_hour: number; per_hour: number }
export interface History { symbol: string; interval: number; source: string; count: number; first: number | null; last: number | null; updated_at: number; asked: number; stopped_at_limit: boolean; missing: number; whole_from: number | null }
export type AlertKind = 'price' | 'line' | 'percent' | 'volume' | 'indicator'
/** What an alert is on, beside its level (M38). */
export interface AlertAbout {
  /** `percent`: over so many minutes; 1440 is since the last day's close. */
  over?: number
  /** `volume`, `indicator`: the candles it is of. */
  interval?: number
  /** `volume`: the level is so many times what is usual. */
  usual?: boolean
  /** `indicator`: which one, its settings, which of its lines, and what that crosses: `price`, another line, or the level. */
  script?: string; inputs?: Inputs; line?: string; against?: string
  /** Only once the candle has closed. */
  at_close?: boolean
  /** `line`: two points of it. */
  points?: [Moment, Moment]
}
export interface Alert {
  id: string; symbol: string; kind: AlertKind; about: AlertAbout; price: number; direction: 'up' | 'down' | 'cross'; every_time: boolean; message: string; state: 'on' | 'fired' | 'ended' | 'off'
  ends_at: number | null; note: string | null; last_price: number | null; last_value: number | null; checked_at: number | null; fired_at: number | null; fired: number; created_at: number
}
export type NewAlert = Pick<Alert, 'symbol' | 'kind' | 'about' | 'price' | 'direction' | 'every_time' | 'message' | 'ends_at'>
export interface Layout { id: string; name: string; layout: unknown; updated_at: number }
/** An indicator of Demido's own, or a script the person kept. */
export interface BuiltIn { id: string; name: string; /** `trend`, `momentum`, `spread` or `volume`. */ kind?: string; /** What it tells, in a sentence. */ about?: string; source: string }
/** What a script's inputs are set to, by their names. */
export type Inputs = Record<string, string | number | boolean>
export interface Script { id: string; name: string; source: string; updated_at: number }

export type ChartType = 'candles' | 'hollow' | 'bars' | 'highlow' | 'line' | 'step' | 'area' | 'baseline' | 'columns' | 'heikin'
/** How the price axis goes: even prices, even percents (`log`), or how far it moved since the first candle shown, as percents or from 100. */
export type PriceScale = 'normal' | 'log' | 'percent' | 'indexed'
/** What else is drawn on the chart. */
export interface Look { grid: boolean; volume: boolean; extremes: boolean; countdown: boolean; before: boolean }
export const LOOK: Look = { grid: true, volume: true, extremes: false, countdown: true, before: false }
/** An indicator on the chart. `of`: a built-in one's id, or `own:` and a kept script's; `key` tells two of the same apart. */
export interface Indicator { key: string; of: string; inputs?: Inputs; hidden?: boolean }
/** One of the charts of the window. */
export interface Cell { symbol: string; interval: number; compare: string[]; /** Over the history kept on this computer. */ whole: boolean }
/** How the charts share the window: one, two or three beside one another, two over one another, or four. */
export type Split = 'one' | 'beside' | 'over' | 'three' | 'four'
export const SPLITS: Record<Split, { label: string; n: number }> = { one: { label: 'One chart', n: 1 }, beside: { label: 'Two, side by side', n: 2 }, over: { label: 'Two, one over the other', n: 2 }, three: { label: 'Three: one large, two small', n: 3 }, four: { label: 'Four', n: 4 } }
/** What a saved layout holds (M30, M39). Those from before have `on` in place of `indicators`, and one chart. */
export interface Kept { symbol: string; interval: number; type: ChartType; scale: PriceScale; look: Look; indicators: Indicator[]; compare: string[]; whole: boolean; split: Split; cells: Cell[]; active: number; drawings: Record<string, Drawn[]> }
/** The indicators as they were kept before they had settings: by their ids alone. */
export const fromIds = (on: string[]): Indicator[] => on.map((id) => ({ key: id, of: id }))

/* ───────── asking for candles ───────── */
/** The candles something was worked out on: it is never shown on others. */
export const candlesAt = (symbol: string, interval: number, whole: boolean) => `${symbol}@${interval}${whole ? '@kept' : ''}`
export const candlesPath = (symbol: string, interval: number, more = '') => `/markets/candles?symbol=${encodeURIComponent(symbol)}&interval=${interval}${more}`
export const readCandles = (symbol: string, interval: number, whole = false) => coreGet<Candles>(candlesPath(symbol, interval, whole ? '&history=true' : ''))
export const csvHref = (symbol: string, interval: number) => `/api/v1/markets/history/csv?symbol=${encodeURIComponent(symbol)}&interval=${interval}`

/* ───────── in this browser ───────── */
export const SYMBOL_KEY = 'demido.markets.symbol'
export const LAYOUT_KEY = 'demido.markets.layout'
export const INTERVAL_KEY = 'demido.markets.interval'
export const DRAWINGS_KEY = 'demido.markets.drawn'
/** Where they were kept by position, before they were kept by time. */
export const OLD_DRAWINGS_KEY = 'demido.markets.drawings'
export const COMPARE_KEY = 'demido.markets.compare'
export const CELLS_KEY = 'demido.markets.cells'
export const SOURCE_KEY = 'demido.markets.source'
const STOCKS_KEY = 'demido.markets.stocks'
export const stored = <T,>(key: string, none: T): T => { try { const v = localStorage.getItem(key); return v == null ? none : (JSON.parse(v) as T) } catch { return none } }
export const store = (key: string, value: unknown) => { try { if (value == null) localStorage.removeItem(key); else localStorage.setItem(key, JSON.stringify(value)) } catch { /* no storage: kept for now only */ } }
/** The symbol open last. Kept as it is, not as JSON: that is how it was from the start. */
export const lastSymbol = () => { try { return localStorage.getItem(SYMBOL_KEY) ?? 'BTC/EUR' } catch { return 'BTC/EUR' } }
export const keepSymbol = (id: string) => { try { localStorage.setItem(SYMBOL_KEY, id) } catch { /* no storage: it is chosen for now only */ } }
/** The symbols the person opened or watched that are not among those Demido begins with (M22, M34). */
export const keptStocks = () => stored<Symbol[]>(STOCKS_KEY, [])
export const keepStock = (s: Symbol) => store(STOCKS_KEY, [s, ...keptStocks().filter((x) => x.id !== s.id)].slice(0, 200))

/* ───────── in words ───────── */
export const KIND: Record<string, string> = { crypto: 'Crypto', currency: 'Currency', metal: 'Metal', token: 'Share token', stock: 'Stock' }
/** The same, of many: what a search can be kept to. */
export const KINDS: Record<string, string> = { crypto: 'Crypto', currency: 'Currencies', metal: 'Metals', token: 'Share tokens', stock: 'Stocks' }
export const LABEL: Record<number, string> = { 1: '1m', 5: '5m', 15: '15m', 30: '30m', 60: '1h', 240: '4h', 1440: '1D', 10080: '1W' }
export const LONG: Record<number, string> = { 1: '1 minute', 5: '5 minutes', 15: '15 minutes', 30: '30 minutes', 60: '1 hour', 240: '4 hours', 1440: '1 day', 10080: '1 week' }
export const labelOf = (minutes: number) => LABEL[minutes] ?? `${minutes}m`
export const longOf = (minutes: number) => LONG[minutes] ?? `${minutes} minutes`
/** A timeframe as it is typed: "5", "15m", "4h", "D", "1w". */
export function minutesOf(text: string): number | null {
  const [, n, unit] = /^(\d{0,5})\s*(m|min|minutes?|h|hours?|d|days?|w|weeks?)?$/i.exec(text.trim()) ?? []
  if (!n && !unit) return null
  return (n ? Number(n) : 1) * { m: 1, h: 60, d: 1440, w: 10080 }[(unit?.[0]?.toLowerCase() ?? 'm') as 'm' | 'h' | 'd' | 'w']
}
export const TYPES: { value: ChartType; label: string }[] = [
  { value: 'candles', label: 'Candles' }, { value: 'hollow', label: 'Hollow candles' }, { value: 'heikin', label: 'Heikin Ashi' }, { value: 'bars', label: 'Bars' }, { value: 'highlow', label: 'High to low' },
  { value: 'line', label: 'Line' }, { value: 'step', label: 'Stepped line' }, { value: 'area', label: 'Area' }, { value: 'baseline', label: 'Over and under the middle' }, { value: 'columns', label: 'Columns' },
]
export const DAY = 86_400_000

/** A price: as many figures as tell it from the next, however small it is. */
export const fmt = (v: number) => {
  const a = Math.abs(v)
  if (a > 0 && a < 0.01) return v.toFixed(Math.min(12, 3 - Math.floor(Math.log10(a))))
  return a < 10 ? v.toFixed(4) : a < 1000 ? v.toFixed(2) : count(v, 0, 0)
}
/** How far something moved: "+1.20%". The sign says it, not the colour alone. */
export function percent(v: number | null | undefined, digits = 2): string {
  if (v == null || !Number.isFinite(v)) return '–'
  const said = count(Math.abs(v), digits, digits)
  // What rounds to nothing has not moved: no sign before a zero.
  return `${/[1-9]/.test(said) ? (v > 0 ? '+' : '−') : ''}${said}%`
}
/** Which way it moved, for its colour: neither where its percent is a plain zero. */
export const wayOf = (v: number) => (Math.abs(v) < 0.005 ? undefined : v > 0 ? 'up' : 'down')
/** How much was traded: "1.2M". */
export const volume = (v: number) => { const a = Math.abs(v); return a >= 1e9 ? `${(v / 1e9).toFixed(2)}B` : a >= 1e6 ? `${(v / 1e6).toFixed(2)}M` : a >= 1e4 ? `${(v / 1e3).toFixed(1)}K` : fmt(v) }
export const change = (c: { c: number }[]) => (c.length > 1 ? ((c[c.length - 1]!.c - c[c.length - 2]!.c) / c[c.length - 2]!.c) * 100 : 0)
export const day = (t: number | null) => (t == null ? '–' : fullDay(t))
/** The currency a symbol's prices are in: what follows the slash, and dollars for a stock. */
export const currencyOf = (symbol: string) => (symbol.includes('/') ? symbol.split('/')[1]! : 'USD')

/** What a symbol closed at last before a moment, from its daily candles; nothing where they do not go back that far. */
export function closeBefore(candles: Candle[], from: number): number | null {
  if (!candles.length || candles[0]!.t > from + DAY) return null
  let was: Candle | undefined
  for (const c of candles) { if (c.t > from) break; was = c }
  return was?.c ?? null
}
