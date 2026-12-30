/* The watchlists: which symbols, under which headings, in which order; and what each symbol's day and months were. */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { coreGet } from '@/data/core'
import { setSetting, useSetting } from '@/data/settings'
import { candlesPath, closeBefore, DAY, type Candle, type Candles } from './kept'

/* ───────── what a symbol did ───────── */
export type Period = 'week' | 'month' | 'quarter' | 'half' | 'thisYear' | 'year'
export const PERIODS: { id: Period; label: string; since: (now: number) => number }[] = [
  { id: 'week', label: '1 week', since: (n) => n - 7 * DAY }, { id: 'month', label: '1 month', since: (n) => n - 30 * DAY }, { id: 'quarter', label: '3 months', since: (n) => n - 91 * DAY },
  { id: 'half', label: '6 months', since: (n) => n - 182 * DAY }, { id: 'thisYear', label: 'This year', since: (n) => Date.UTC(new Date(n).getUTCFullYear(), 0, 1) - 1 }, { id: 'year', label: '1 year', since: (n) => n - 365 * DAY },
]
/** A symbol's last price, its day, and what it closed at before. `why`: it could not be asked. */
export interface Quote {
  last: number; was: number | null; open: number; high: number; low: number; volume: number
  /** What is usually traded in a day: the mean of the last thirty. */
  usual: number
  /** The highest and the lowest of a year. */
  top: number; bottom: number
  closes: Partial<Record<Period, number>>
  why?: string
}
const EMPTY: Quote = { last: NaN, was: null, open: NaN, high: NaN, low: NaN, volume: 0, usual: 0, top: NaN, bottom: NaN, closes: {} }

/** From its daily candles. */
export function quoteOf(c: Candle[], now = Date.now()): Quote {
  const d = c[c.length - 1]!, year = c.filter((k) => k.t > now - 366 * DAY), days = c.slice(-31, -1)
  const closes: Quote['closes'] = {}
  for (const p of PERIODS) { const was = closeBefore(c, p.since(now)); if (was) closes[p.id] = was }
  return {
    last: d.c, was: c[c.length - 2]?.c ?? null, open: d.o, high: d.h, low: d.l, volume: d.v, usual: days.length ? days.reduce((sum, k) => sum + k.v, 0) / days.length : 0,
    top: Math.max(...year.map((k) => k.h)), bottom: Math.min(...year.map((k) => k.l)), closes,
  }
}
/** The same day, a price later. */
const at = (q: Quote, price: number): Quote => (q.last === price || Number.isNaN(q.last) ? q : { ...q, last: price, high: Math.max(q.high, price), low: Math.min(q.low, price), top: Math.max(q.top, price), bottom: Math.min(q.bottom, price) })
export const changeOf = (q: Quote | undefined) => (q?.was ? ((q.last - q.was) / q.was) * 100 : 0)
export const since = (q: Quote | undefined, p: Period) => { const was = q?.closes[p]; return was ? ((q!.last - was) / was) * 100 : null }

/** The quotes of these symbols, from their daily candles, kept by the core; `price` puts one right between. `live`: those whose price comes by itself. */
export function useQuotes(ids: string[], live: string[]) {
  const [quotes, setQuotes] = useState<Record<string, Quote>>({})
  const followed = useRef(live)
  followed.current = live
  const all = ids.join('|')
  useEffect(() => {
    let alive = true, round = 0
    const ask = (id: string) => void coreGet<Candles>(candlesPath(id, 1440)).then((d) => { if (alive && d.candles.length) setQuotes((q) => ({ ...q, [id]: quoteOf(d.candles) })) },
      (e: Error) => { if (alive) setQuotes((q) => (q[id] && !Number.isNaN(q[id].last) ? q : { ...q, [id]: { ...EMPTY, why: e.message } })) })
    ids.forEach(ask)
    // Those that come by themselves are only asked for so that a new day begins.
    const every = setInterval(() => { round++; ids.filter((id) => !followed.current.includes(id) || round % 5 === 0).forEach(ask) }, 60_000)
    return () => { alive = false; clearInterval(every) }
  }, [all])
  const price = useCallback((id: string, p: number) => setQuotes((q) => { const was = q[id]; if (!was) return q; const now = at(was, p); return now === was ? q : { ...q, [id]: now } }), [])
  return { quotes, price }
}

/* ───────── the lists ───────── */
export interface WatchList { id: string; name: string; items: string[] }
const WATCH_FIRST = ['BTC/EUR', 'ETH/EUR', 'SOL/EUR', 'XRP/EUR', 'EUR/USD', 'GBP/USD']
const NO_LISTS: WatchList[] = []
/** The list there always is. */
const FIRST = 'first'
/** A heading in a list: what stands under it, up to the next, is its group. */
export const isHeading = (item: string) => item.startsWith('#')

export type Column = 'last' | 'change' | 'amount' | 'volume' | 'high' | 'low' | Period
export const COLUMNS: { id: Column; label: string; short: string }[] = [
  { id: 'last', label: 'Price', short: 'Price' }, { id: 'change', label: 'Change today, in percent', short: 'Today' }, { id: 'amount', label: 'Change today', short: 'Change' }, { id: 'volume', label: 'Traded today', short: 'Volume' },
  { id: 'high', label: 'Highest today', short: 'High' }, { id: 'low', label: 'Lowest today', short: 'Low' }, ...PERIODS.map((p) => ({ id: p.id, label: `Change over ${p.id === 'thisYear' ? 'this year' : p.label}`, short: p.label })),
]
/** How a list is ordered: as the person put it, by name, or by a column, the largest first. */
export type Order = 'own' | 'name' | Column
export function valueOf(q: Quote | undefined, column: Column): number | null {
  if (!q || Number.isNaN(q.last)) return null
  switch (column) {
    case 'last': return q.last
    case 'change': return changeOf(q)
    case 'amount': return q.was === null ? null : q.last - q.was
    case 'volume': return q.volume || null
    case 'high': return q.high
    case 'low': return q.low
    default: return since(q, column)
  }
}

export interface Section { /** Its place in the list; -1 for what stands before the first heading. */ at: number; name: string | null; ids: string[] }
/** The list in its groups, each in the order asked for. */
export function sectionsOf(items: string[], order: Order, quotes: Record<string, Quote>): Section[] {
  const out: Section[] = [{ at: -1, name: null, ids: [] }]
  items.forEach((item, at) => { if (isHeading(item)) out.push({ at, name: item.slice(1), ids: [] }); else out[out.length - 1]!.ids.push(item) })
  if (order === 'name') for (const s of out) s.ids.sort((a, b) => a.localeCompare(b))
  else if (order !== 'own') for (const s of out) s.ids.sort((a, b) => (valueOf(quotes[b], order) ?? -Infinity) - (valueOf(quotes[a], order) ?? -Infinity))
  return out.filter((s) => s.name !== null || s.ids.length)
}

export function useLists() {
  const first = useSetting<string[]>('markets.watch', WATCH_FIRST), firstName = useSetting<string>('markets.watch_name', 'Watchlist')
  const more = useSetting<WatchList[]>('markets.lists', NO_LISTS)
  const open = useSetting<string>('markets.list', FIRST)
  const lists: WatchList[] = useMemo(() => [{ id: FIRST, name: firstName, items: first }, ...more], [first, firstName, more])
  const list = lists.find((l) => l.id === open) ?? lists[0]!
  const watch = useMemo(() => list.items.filter((i) => !isHeading(i)), [list])
  const put = (items: string[]) => (list.id === FIRST ? setSetting('markets.watch', items) : setSetting('markets.lists', more.map((l) => (l.id === list.id ? { ...l, items } : l))))
  const items = list.items
  const star = (id: string) => put(items.includes(id) ? items.filter((x) => x !== id) : [...items, id])
  const move = (item: string, by: number) => {
    const at = items.indexOf(item), to = at + by
    if (at < 0 || to < 0 || to >= items.length) return
    const next = [...items]
    next.splice(to, 0, ...next.splice(at, 1))
    put(next)
  }
  return {
    lists, list, watch, star, move,
    openList: (id: string) => setSetting('markets.list', id === FIRST ? undefined : id),
    newList: (name: string) => { const id = Math.random().toString(36).slice(2, 10); setSetting('markets.lists', [...more, { id, name, items: [] }]); setSetting('markets.list', id) },
    renameList: (name: string) => (list.id === FIRST ? setSetting('markets.watch_name', name) : setSetting('markets.lists', more.map((l) => (l.id === list.id ? { ...l, name } : l)))),
    removable: list.id !== FIRST,
    removeList: () => { const was = more; setSetting('markets.lists', more.filter((l) => l.id !== list.id)); setSetting('markets.list', undefined); return () => { setSetting('markets.lists', was); setSetting('markets.list', list.id) } },
    /** A heading, before a symbol or at the end; and what can be done with one. */
    addHeading: (name: string, before?: string) => { const at = before ? items.indexOf(before) : items.length; put([...items.slice(0, at), `#${name}`, ...items.slice(at)]) },
    renameHeading: (at: number, name: string) => put(items.map((x, i) => (i === at ? `#${name}` : x))),
    removeHeading: (at: number) => put(items.filter((_, i) => i !== at)),
    /** Puts a symbol at the end of a group. */
    moveUnder: (id: string, heading: number) => {
      const left = items.filter((x) => x !== id), name = items[heading], from = name === undefined ? -1 : left.indexOf(name), next = left.findIndex((x, i) => i > from && isHeading(x)), to = next < 0 ? left.length : next
      put([...left.slice(0, to), id, ...left.slice(to)])
    },
  }
}
export type Lists = ReturnType<typeof useLists>
