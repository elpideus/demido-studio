/* A chart's candles: those the core gives, those before them that were read by scrolling back (M35), and the newest ones
   as they come over the stream (M36). Everything that shows the same symbol at the same timeframe shares them.

   What was once shown stays: a later answer that begins later does not take the first candles away, so nothing on the
   chart moves. Only when the two do not meet, or the prices were put on another scale (a dividend, a split), what was
   before is let go and read again. */
import { useMemo } from 'react'
import { create } from 'zustand'
import { coreGet } from '@/data/core'
import { known, useRead } from '@/data/read'
import { candlesAt, candlesPath, type Candle, type Candles, type Older } from './kept'

interface Past { candles: Candle[]; /** There is nothing before them. */ first: boolean; note: string | null; from: string | null; loading: boolean; failed: string | null }
const NONE: Past = { candles: [], first: false, note: null, from: null, loading: false, failed: null }
const usePast = create<Record<string, Past>>(() => ({}))
/** The newest candles as the stream told them, with when. */
const useTail = create<Record<string, { candles: Candle[]; at: number }>>(() => ({}))
const NO_CANDLES: Candle[] = []
/** What was read of so many charts is kept. */
const MOST = 12

const setPast = (here: string, past: Past) => {
  const { [here]: _, ...others } = usePast.getState()
  usePast.setState(Object.fromEntries([...Object.entries(others).slice(1 - MOST), [here, past]]), true)
}

/** The first place whose candle is not before a time. */
export function placeFrom(candles: Candle[], t: number): number {
  let low = 0, high = candles.length
  while (low < high) { const mid = (low + high) >> 1; if (candles[mid]!.t < t) low = mid + 1; else high = mid }
  return low
}

/** What was there, the core's own, and what came since, each candle once. */
export function joined(past: Candle[], now: Candle[], tail: Candle[]): Candle[] {
  if (!now.length) return now
  const before = past.length && past[past.length - 1]!.t >= now[0]!.t ? past.slice(0, placeFrom(past, now[0]!.t)) : past
  const last = now[now.length - 1]!.t, since = tail.filter((c) => c.t >= last)
  if (!before.length && !since.length) return now
  return [...before, ...(since.length ? now.slice(0, placeFrom(now, since[0]!.t)) : now), ...since]
}

/** What of the candles shown before is still before the new ones: `null` when the two do not meet, or not on one scale. */
export function stillBefore(was: Candle[], now: Candle[]): Candle[] | null {
  if (!was.length || !now.length) return []
  const at = placeFrom(was, now[0]!.t), same = was[at]
  if (!same || same.t !== now[0]!.t || Math.abs(same.c / now[0]!.c - 1) > 0.001 && was.length - at > 1) return at === 0 && same ? [] : null
  return was.slice(0, at)
}

/** Asks for a chart's candles, and keeps what they no longer begin with. */
async function ask(here: string, symbol: string, interval: number, whole: boolean): Promise<Candles> {
  const from = Date.now(), got = await coreGet<Candles>(candlesPath(symbol, interval, whole ? '&history=true' : ''))
  const was = known<Candles>(`candles/${here}`)?.candles, past = usePast.getState()[here]
  if (was && got.candles.length) {
    const slid = stillBefore(was, got.candles)
    if (slid === null) setPast(here, NONE)
    else if (slid.length) setPast(here, { ...(past ?? NONE), candles: [...(past?.candles ?? []), ...slid] })
  }
  // The core has what the stream told before it answered.
  if ((useTail.getState()[here]?.at ?? Infinity) < from) useTail.setState(({ [here]: _, ...rest }) => rest, true)
  return got
}

/** A candle came over the stream. `false`: one between is missing, and the candles are to be read. */
export function came(symbol: string, interval: number, candle: Candle): boolean {
  let whole = true
  for (const kept of [false, true]) {
    const here = candlesAt(symbol, interval, kept), was = known<Candles>(`candles/${here}`)?.candles
    if (!was?.length) continue
    const tail = useTail.getState()[here]?.candles ?? NO_CANDLES, last = (tail[tail.length - 1] ?? was[was.length - 1]!).t
    if (candle.t < last) continue
    if (candle.t > last + 3 * interval * 60_000) whole = false
    useTail.setState({ [here]: { candles: [...tail.filter((c) => c.t < candle.t).slice(-50), candle], at: Date.now() } })
  }
  return whole
}

const asking = new Map<string, Promise<boolean>>()
/** Reads a page of what is before a chart's first candle. `false`: nothing came. */
export function loadOlder(symbol: string, interval: number, whole: boolean): Promise<boolean> {
  const here = candlesAt(symbol, interval, whole), at = asking.get(here)
  if (at) return at
  const past = usePast.getState()[here] ?? NONE, now = known<Candles>(`candles/${here}`)?.candles
  const first = past.candles[0] ?? now?.[0]
  if (!first || past.first) return Promise.resolve(false)
  setPast(here, { ...past, loading: true, failed: null })
  const mine = coreGet<Older>(`/markets/candles/older?symbol=${encodeURIComponent(symbol)}&interval=${interval}&before=${first.t}`).then((o) => {
    const was = usePast.getState()[here] ?? NONE
    // What was shown was let go meanwhile: this page is before something else.
    if ((was.candles[0] ?? known<Candles>(`candles/${here}`)?.candles[0])?.t !== first.t) { setPast(here, { ...was, loading: false }); return false }
    const more = o.candles.slice(0, placeFrom(o.candles, first.t))
    setPast(here, { candles: more.length ? [...more, ...was.candles] : was.candles, first: o.first || !more.length, note: o.note, from: o.from || was.from, loading: false, failed: null })
    return more.length > 0
  }).catch((e: Error) => { setPast(here, { ...(usePast.getState()[here] ?? NONE), loading: false, failed: e.message }); return false }).finally(() => asking.delete(here))
  asking.set(here, mine)
  return mine
}

/** What was read before a chart's first candle, as it is now. */
export const pastOf = (here: string): Readonly<Past> => usePast.getState()[here] ?? NONE

/** For tests: what was read by scrolling back, and what came over the stream, is let go. */
export const forgetSeries = () => { usePast.setState({}, true); useTail.setState({}, true); asking.clear() }

export interface Series {
  symbol: string; interval: number; whole: boolean
  /** Which candles these are: nothing worked out on them is shown on others. */
  here: string
  data: Candles | null; problem: string | null; again: () => Promise<void>
  past: Readonly<Past>
  /** Every candle there is; `candles` are those shown. */
  all: Candle[]; candles: Candle[]; times: number[]
  older: () => Promise<boolean>
}
/** The candles of a symbol at a timeframe, all that are known. `until`: only those up to a moment, for looking back as if it
    were then. `given`: they are read already, and not asked for again. */
export function useSeries(symbol: string, interval: number, whole: boolean, until: number | null = null, given: Series | null = null): Series {
  const here = candlesAt(symbol, interval, whole)
  const { data = null, error: problem, again } = useRead<Candles>(given ? null : `candles/${here}`, () => ask(here, symbol, interval, whole))
  const past = usePast((s) => s[here]) ?? NONE
  const tail = useTail((s) => s[here]?.candles) ?? NO_CANDLES
  const all = useMemo(() => joined(past.candles, data?.candles ?? NO_CANDLES, tail), [past.candles, data, tail])
  const candles = useMemo(() => (until === null ? all : all.slice(0, Math.max(1, placeFrom(all, until + 1)))), [all, until])
  const times = useMemo(() => candles.map((c) => c.t), [candles])
  return given ?? { symbol, interval, whole, here, data, problem, again, past, all, candles, times, older: () => loadOlder(symbol, interval, whole) }
}
