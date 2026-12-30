/* Where a drawing is on a chart: at a time and a price.

   The chart draws by the position of a candle among those it has (chart.tsx), and that position means another moment
   with every timeframe, with the kept history shown, and with each new candle. So a drawing is kept by its time, and
   put on the candles of the moment when it is drawn. A time between two candles is a place between them. */
import type { Drawing, Extras, Point } from './shapes'

export interface Moment { t: number; p: number }
export interface Drawn extends Extras { id: number; type: Drawing['type']; a: Moment; b: Moment; c?: Moment; more?: Moment[] }

/** The time from one candle to the next, for places before the first and after the last: as these candles have it, with
    the nights and weekends a market is closed. */
const step = (times: number[], minutes: number) => (times.length > 1 ? (times[times.length - 1] - times[0]) / (times.length - 1) : minutes * 60_000)

/** The time at a position among the candles; 1.5 is halfway between the second and the third. */
export function timeAt(i: number, times: number[], minutes: number): number {
  const last = times.length - 1
  if (i <= 0) return times[0] + i * step(times, minutes)
  if (i >= last) return times[last] + (i - last) * step(times, minutes)
  const k = Math.floor(i)
  return times[k] + (i - k) * (times[k + 1] - times[k])
}

/** The position of a time among the candles: `timeAt`, the other way. */
export function placeOf(t: number, times: number[], minutes: number): number {
  const last = times.length - 1
  if (t <= times[0]) return (t - times[0]) / step(times, minutes)
  if (t >= times[last]) return last + (t - times[last]) / step(times, minutes)
  let [low, high] = [0, last]
  while (high - low > 1) { const mid = (low + high) >> 1; if (times[mid] <= t) low = mid; else high = mid }
  return low + (t - times[low]) / (times[high] - times[low])
}

/** The same drawing with each of its places said the other way. */
function put<A, B>(d: Extras & { id: number; type: Drawing['type']; a: A; b: A; c?: A; more?: A[] }, at: (p: A) => B) {
  const { a, b, c, more, ...rest } = d
  return { ...rest, a: at(a), b: at(b), ...(c ? { c: at(c) } : null), ...(more ? { more: more.map(at) } : null) }
}

/** The two moments of the line an alert can be set on; none for what is no line. */
export function lineOf(d: Drawn): [Moment, Moment] | null {
  return (d.type === 'trend' || d.type === 'ray' || d.type === 'extended' || d.type === 'arrow' || d.type === 'channel') && d.a.t !== d.b.t ? [d.a, d.b] : null
}

/** The drawings on these candles. */
export function onCandles(drawn: Drawn[], times: number[], minutes: number): Drawing[] {
  if (!times.length) return []
  const at = (m: Moment): Point => ({ i: placeOf(m.t, times, minutes), p: m.p })
  return drawn.map((d) => put(d, at) as Drawing)
}

/** What the chart gives back after one was drawn or erased, by time. Those that were there before stay exactly as they
    were kept. */
export function byTime(now: Drawing[], before: Drawn[], times: number[], minutes: number): Drawn[] {
  const at = (p: Point): Moment => ({ t: timeAt(p.i, times, minutes), p: p.p })
  return now.map((d) => before.find((b) => b.id === d.id) ?? (put(d, at) as Drawn))
}

/** Drawings as they were kept before: by the position of a candle, without the timeframe. */
export type Old = Record<string, (Drawing | Drawn)[]>
const isOld = (d: Drawing | Drawn): d is Drawing => !('t' in d.a)

/** The drawings kept by time, and those of the old kind, symbol by symbol. */
export function sorted(all: Old): { drawn: Record<string, Drawn[]>; old: Record<string, Drawing[]> } {
  const drawn: Record<string, Drawn[]> = {}
  const old: Record<string, Drawing[]> = {}
  for (const [symbol, list] of Object.entries(all)) {
    const right = list.filter((d): d is Drawn => !isOld(d))
    const wrong = list.filter(isOld)
    if (right.length) drawn[symbol] = right
    if (wrong.length) old[symbol] = wrong
  }
  return { drawn, old }
}

/** Old drawings, put at the times they show at now. Only a layout says which candles they were drawn on, and only for
    its own symbol: nobody can tell for the others, which are let go and counted. */
export async function mended(all: Old, layout: { symbol?: string; interval?: number; whole?: boolean } | null, timesOf: (symbol: string, interval: number, whole: boolean) => Promise<number[]>): Promise<{ drawn: Record<string, Drawn[]>; lost: number }> {
  const { drawn, old } = sorted(all)
  let lost = 0
  for (const [symbol, list] of Object.entries(old)) {
    const times = layout?.symbol === symbol && layout.interval ? await timesOf(symbol, layout.interval, !!layout.whole) : []
    if (times.length) drawn[symbol] = [...(drawn[symbol] ?? []), ...byTime(list, [], times, layout!.interval!)]
    else lost += list.length
  }
  return { drawn, lost }
}
