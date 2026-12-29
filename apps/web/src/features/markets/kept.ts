/* What Markets reads from the core and keeps in this browser, and how it is written in few letters. */
import { coreGet } from '@/data/core'
import type { Drawn } from './drawings'

/* ───────── what the core gives ───────── */
export interface Symbol { id: string; name: string; kind: string; from: string; intervals: number[] }
export interface Candle { t: number; o: number; h: number; l: number; c: number; v: number }
export interface Candles { symbol: string; interval: number; from: string; candles: Candle[]; age_ms: number }
/** Stocks (M21): the person's Tiingo token (never its value), and this hour's requests of its free plan's 50. */
export interface Stocks { key: { ends_with: string } | null; asked_this_hour: number; per_hour: number }
export interface History { symbol: string; interval: number; source: string; count: number; first: number | null; last: number | null; updated_at: number; asked: number; stopped_at_limit: boolean; missing: number; whole_from: number | null }
export interface Alert { id: string; symbol: string; price: number; direction: 'up' | 'down' | 'cross'; every_time: boolean; message: string; state: 'on' | 'fired' | 'off'; last_price: number | null; checked_at: number | null; fired_at: number | null; fired: number; created_at: number }
export interface Layout { id: string; name: string; layout: unknown; updated_at: number }
/** An indicator of Demido's own, or a script the person kept. */
export interface BuiltIn { id: string; name: string; source: string }
export interface Script { id: string; name: string; source: string; updated_at: number }

export type ChartType = 'candles' | 'bars' | 'line' | 'area' | 'heikin'
/** What a saved layout holds (M30). */
export interface Kept { symbol: string; interval: number; type: ChartType; on: string[]; compare: string[]; whole: boolean; drawings: Record<string, Drawn[]> }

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
export const SOURCE_KEY = 'demido.markets.source'
const STOCKS_KEY = 'demido.markets.stocks'
export const stored = <T,>(key: string, none: T): T => { try { const v = localStorage.getItem(key); return v == null ? none : (JSON.parse(v) as T) } catch { return none } }
export const store = (key: string, value: unknown) => { try { if (value == null) localStorage.removeItem(key); else localStorage.setItem(key, JSON.stringify(value)) } catch { /* no storage: kept for now only */ } }
/** The symbol open last. Kept as it is, not as JSON: that is how it was from the start. */
export const lastSymbol = () => { try { return localStorage.getItem(SYMBOL_KEY) ?? 'BTC/EUR' } catch { return 'BTC/EUR' } }
export const keepSymbol = (id: string) => { try { localStorage.setItem(SYMBOL_KEY, id) } catch { /* no storage: it is chosen for now only */ } }
/** The stocks the person opened or watched: Demido's own list has none (M22). */
export const keptStocks = () => stored<Symbol[]>(STOCKS_KEY, [])
export const keepStock = (s: Symbol) => store(STOCKS_KEY, [s, ...keptStocks().filter((x) => x.id !== s.id)].slice(0, 200))

/* ───────── in words ───────── */
export const KIND: Record<string, string> = { crypto: 'Crypto', currency: 'Currency', stock: 'Stock' }
export const LABEL: Record<number, string> = { 1: '1m', 5: '5m', 15: '15m', 30: '30m', 60: '1h', 240: '4h', 1440: '1D', 10080: '1W' }
export const LONG: Record<number, string> = { 1: '1 minute', 5: '5 minutes', 15: '15 minutes', 30: '30 minutes', 60: '1 hour', 240: '4 hours', 1440: '1 day', 10080: '1 week' }
export const labelOf = (minutes: number) => LABEL[minutes] ?? `${minutes}m`
export const longOf = (minutes: number) => LONG[minutes] ?? `${minutes} minutes`
export const TYPES: { value: ChartType; label: string }[] = [
  { value: 'candles', label: 'Candles' }, { value: 'bars', label: 'Bars' }, { value: 'line', label: 'Line' }, { value: 'area', label: 'Area' }, { value: 'heikin', label: 'Heikin Ashi' },
]
export const DAY = 86_400_000

/** A price: as many figures as tell it from the next, however small it is. */
export const fmt = (v: number) => {
  const a = Math.abs(v)
  if (a > 0 && a < 0.01) return v.toFixed(Math.min(12, 3 - Math.floor(Math.log10(a))))
  return a < 10 ? v.toFixed(4) : a < 1000 ? v.toFixed(2) : v.toLocaleString(undefined, { maximumFractionDigits: 0 })
}
/** How far something moved: "+1.20%". The sign says it, not the colour alone. */
export const percent = (v: number | null | undefined, digits = 2) => (v == null || !Number.isFinite(v) ? '–' : `${v > 0 ? '+' : v < 0 ? '−' : ''}${Math.abs(v).toLocaleString(undefined, { minimumFractionDigits: digits, maximumFractionDigits: digits })}%`)
/** How much was traded: "1.2M". */
export const volume = (v: number) => { const a = Math.abs(v); return a >= 1e9 ? `${(v / 1e9).toFixed(2)}B` : a >= 1e6 ? `${(v / 1e6).toFixed(2)}M` : a >= 1e4 ? `${(v / 1e3).toFixed(1)}K` : fmt(v) }
export const change = (c: { c: number }[]) => (c.length > 1 ? ((c[c.length - 1]!.c - c[c.length - 2]!.c) / c[c.length - 2]!.c) * 100 : 0)
export const day = (t: number | null) => (t == null ? '–' : new Date(t).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric' }))
/** When a candle began, for a table: its time of day only where candles are shorter than a day. */
export const moment = (t: number, minutes: number) => (minutes >= 1440 ? day(t) : `${day(t)}, ${new Date(t).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })}`)
/** The currency a symbol's prices are in: what follows the slash, and dollars for a stock. */
export const currencyOf = (symbol: string) => (symbol.includes('/') ? symbol.split('/')[1]! : 'USD')

/** How far a symbol moved since some days ago, from its daily candles; nothing where they do not go back that far. */
export function movedSince(candles: Candle[], from: number): number | null {
  const last = candles[candles.length - 1]
  if (!last || candles[0]!.t > from + DAY) return null
  let was: Candle | undefined
  for (const c of candles) { if (c.t > from) break; was = c }
  return was ? ((last.c - was.c) / was.c) * 100 : null
}
