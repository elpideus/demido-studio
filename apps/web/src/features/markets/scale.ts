/* Where everything is on the chart: which candles are shown, how high a price stands, and what is written on the axes. */
import { clock, shortMonth } from '@/ui/format'
import type { Candle } from './plot'

/** What is shown: up to which place among the candles, and how many places. There may be none at either end. */
export interface View { end: number; count: number }
/** The lowest and highest price shown, where the person set them; otherwise they follow the candles. */
export interface Range { lo: number; hi: number }
export type Scale = (v: number) => number

export const TIME = 22
/** The fewest candles shown, and the most: more are not useful to look at, and slow to draw. */
export const FEWEST = 16
export const MOST = 2000
/** Room after the newest candle. */
export const AFTER = 6

export const holdView = (end: number, count: number, all: number): View => {
  const c = Math.round(Math.max(FEWEST, Math.min(Math.min(MOST, Math.max(FEWEST, all + AFTER)), count)))
  return { count: c, end: Math.round(Math.max(Math.min(c, FEWEST), Math.min(all + Math.round(c * 0.4), end))) }
}

/** Round steps, 1, 2 or 5 times a power of ten, about as many as there is room for. */
export function roundTicks(lo: number, hi: number, about: number): number[] {
  if (!(hi > lo) || !Number.isFinite(hi - lo)) return []
  const raw = (hi - lo) / Math.max(1, about), power = 10 ** Math.floor(Math.log10(raw)), f = raw / power
  const step = power * (f <= 1 ? 1 : f <= 2 ? 2 : f <= 5 ? 5 : 10)
  const out: number[] = []
  for (let k = Math.ceil(lo / step); k * step <= hi && out.length < 60; k++) out.push(Number((k * step).toPrecision(12)))
  return out
}
/** On a logarithmic axis: round steps while the prices are near one another; else evenly far apart to look at, each rounded
    as far as that leaves them apart. */
function logTicks(lo: number, hi: number, about: number): number[] {
  if (hi / lo < 2) return roundTicks(lo, hi, about)
  const out = new Set<number>(), n = Math.max(2, about)
  for (let k = 0; k < n; k++) {
    const at = lo * (hi / lo) ** ((k + 0.5) / n), gap = at * ((hi / lo) ** (1 / n) - 1)
    const step = 10 ** Math.floor(Math.log10(gap))
    const v = Math.round(at / step) * step
    if (v > lo && v < hi) out.add(Number(v.toPrecision(12)))
  }
  return [...out]
}

export interface Prices { lo: number; hi: number; log: boolean; Y: Scale; P: Scale; ticks: number[] }
/** The price axis over a height. `base`: the price that is 0% (or 100, with `from`) where the axis says how far things moved,
    so that its numbers are round. */
export function pricesOf({ lo, hi, high, log: wanted, base, from = 0 }: { lo: number; hi: number; high: number; log: boolean; base?: number; from?: number }): Prices {
  const moved = () => roundTicks((lo / base! - 1) * 100 + from, (hi / base! - 1) * 100 + from, about).map((p) => base! * (1 + (p - from) / 100))
  const log = wanted && lo > 0
  const about = Math.max(2, Math.round(high / 56))
  if (log) {
    const a = Math.log(lo), b = Math.log(hi)
    const Y: Scale = (v) => ((b - Math.log(Math.max(v, 1e-12))) / (b - a)) * high
    return { lo, hi, log, Y, P: (y) => Math.exp(b - (y / high) * (b - a)), ticks: base ? moved() : logTicks(lo, hi, about) }
  }
  return {
    lo, hi, log, Y: (v) => ((hi - v) / (hi - lo)) * high, P: (y) => hi - (y / high) * (hi - lo),
    ticks: base ? moved() : roundTicks(lo, hi, about),
  }
}

/** The lowest and highest of what is shown, with a little room over and under. `over`: the indicators' lines, which are kept in
    sight too, but never make the candles less than about half as high as the chart. */
export function rangeOf(data: Candle[], first: number, last: number, others: (number | null)[][], log: boolean, over: (number | null)[][] = []): Range {
  let lo = Infinity, hi = -Infinity
  for (let i = first; i < last; i++) {
    const d = data[i]
    if (d) { if (d.l < lo) lo = d.l; if (d.h > hi) hi = d.h }
    for (const s of others) { const v = s[i]; if (v != null) { if (v < lo) lo = v; if (v > hi) hi = v } }
  }
  if (!Number.isFinite(lo)) return { lo: 0, hi: 1 }
  const room = (hi - lo) * 0.45, least = lo > 0 ? Math.max(lo - room, lo * 0.5) : lo - room, most = hi + room
  for (const s of over) for (let i = first; i < last; i++) {
    const v = s[i]
    if (v == null) continue
    if (v < lo) lo = Math.max(v, least)
    if (v > hi) hi = Math.min(v, most)
  }
  if (log && lo > 0) { const k = (hi / lo) ** 0.08 || 1.01; return { lo: lo / (k === 1 ? 1.01 : k), hi: hi * (k === 1 ? 1.01 : k) } }
  const pad = (hi - lo) * 0.08 || Math.abs(hi) * 0.01 || 1
  return { lo: lo - pad, hi: hi + pad }
}

/* ───────── time ───────── */
/** How much a candle begins: a year, a month, a day, a round hour. The more it does, the sooner its label has room. */
function weight(t: number, before: number | undefined): { rank: number; text: string } {
  const d = new Date(t), b = before === undefined ? null : new Date(before)
  if (b && d.getFullYear() !== b.getFullYear()) return { rank: 9, text: String(d.getFullYear()) }
  if (b && d.getMonth() !== b.getMonth()) return { rank: 8, text: shortMonth(t) }
  if (!b || d.getDate() !== b.getDate()) return { rank: 7, text: String(d.getDate()) }
  const h = d.getHours(), m = d.getMinutes()
  return { rank: m === 0 ? (h % 12 === 0 ? 6 : h % 6 === 0 ? 5 : h % 3 === 0 ? 4 : 3) : m % 30 === 0 ? 2 : m % 15 === 0 ? 1 : 0, text: clock(t) }
}
export interface TimeTick { i: number; text: string; strong: boolean }
/** What is written under the candles from `first` to `last`, no two nearer than `gap` pixels. */
export function timeTicks(times: number[], first: number, last: number, step: number, gap = 58): TimeTick[] {
  const all: { i: number; rank: number; text: string }[] = []
  for (let i = first; i < last; i++) all.push({ i, ...weight(times[i]!, times[i - 1]) })
  const taken: number[] = [], out: TimeTick[] = []
  const apart = gap / step
  for (const c of all.sort((a, b) => b.rank - a.rank || a.i - b.i)) {
    if (taken.some((i) => Math.abs(i - c.i) < apart)) continue
    taken.push(c.i)
    out.push({ i: c.i, text: c.text, strong: c.rank >= 8 })
  }
  return out
}
