/* The indicators on the charts (M37): each a script of Demido's engine with what the person set, worked out by the core
   over the chart's candles. What came is kept with what the candles are, and shown only over the same ones. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { create } from 'zustand'
import { coreSend } from '@/data/core'
import { inOrder } from '@/data/read'
import type { BuiltIn, Indicator, Inputs, Script } from './kept'
import type { OnChart, PineRan } from './pine-run'
import type { Series } from './series'

/** The candle being made changes a few times a second: what is drawn from it follows it this often, the longer the chart the less. */
const EVERY_MS = 2_000
const LONG_EVERY_MS = 10_000
const LONG = 2_000

interface Worked extends OnChart { /** What it was worked out from. */ of: string; error: string | null }
const useWorkedOut = create<Record<string, Worked>>(() => ({}))
/** What was asked for last, and by how many charts each candles are shown. */
const newest = new Map<string, string>()
const looked = new Map<string, number>()
/** Over which candles, and set how, each was last asked for: setting one does not have the others worked out again. */
const done = new Map<string, string>()
/** For tests. */
export const forgetWorked = () => { useWorkedOut.setState({}, true); newest.clear(); looked.clear(); done.clear() }

/** The source and the name of an indicator, a built-in one or a script the person kept. */
export function scriptOf(of: string, builtIn: BuiltIn[], scripts: Script[]): { name: string; source: string } | null {
  if (of.startsWith('own:')) return scripts.find((s) => s.id === of.slice(4)) ?? null
  return builtIn.find((b) => b.id === of) ?? null
}
/** What tells one from another of the same kind: "EMA 20", "MACD 12 26 9". */
export function nameOf(name: string, ran: OnChart['ran'] | undefined): string {
  const short = /\(([^)]+)\)$/.exec(name)?.[1] ?? name
  const numbers = (ran?.inputs ?? []).filter((i) => i.kind === 'int' || i.kind === 'float').slice(0, 4).map((i) => i.value)
  return numbers.length ? `${short} ${numbers.join(' ')}` : short
}
/** A key no other has. */
export function newKey(of: string, all: Indicator[]): string {
  let n = 1, key = of
  while (all.some((i) => i.key === key)) key = `${of}#${++n}`
  return key
}
/** What is set, without what is as the script has it. */
export const changedFrom = (inputs: Inputs, ran: OnChart['ran']): Inputs | undefined => {
  const left = Object.entries(inputs).filter(([name, v]) => { const i = ran.inputs?.find((x) => x.name === name); return i && i.default !== v })
  return left.length ? Object.fromEntries(left) : undefined
}

export const runScript = (source: string, symbol: string, interval: number, more: { history?: boolean; since?: number; inputs?: Inputs }) => coreSend<PineRan>('POST', '/markets/pine/run', { source, symbol, interval, ...more })

/** Follows what changes often, but not more often than this. */
export function useEvery<T>(value: T, ms: number): T {
  const [seen, setSeen] = useState(value)
  const at = useRef(0)
  useEffect(() => {
    if (Object.is(seen, value)) return
    const timer = setTimeout(() => { at.current = Date.now(); setSeen(value) }, Math.max(0, at.current + ms - Date.now()))
    return () => clearTimeout(timer)
  }, [value, seen, ms])
  return seen
}

/** The indicators of one chart, worked out; those not there yet are left out. */
export function useWorked({ here, symbol, interval, whole, all, past }: Pick<Series, 'here' | 'symbol' | 'interval' | 'whole' | 'all' | 'past'>, on: Indicator[], builtIn: BuiltIn[], scripts: Script[]): OnChart[] {
  const last = all[all.length - 1]
  const since = past.candles[0]?.t
  const now = useEvery(last ? `${last.c}/${last.v}` : '', all.length > LONG ? LONG_EVERY_MS : EVERY_MS)
  const wanted = on.flatMap((i) => { const s = scriptOf(i.of, builtIn, scripts); return s ? [{ ...i, ...s, of: JSON.stringify([since ?? 0, i.inputs ?? {}, s.source]) }] : [] })
  const what = wanted.map((w) => w.key + w.of).join('|')
  useEffect(() => {
    if (!last) return
    for (const w of wanted) {
      const at = `${here}/${w.key}`
      const put = (ran: OnChart['ran'] | null, times: number[], error: string | null) => useWorkedOut.setState((s) => ({ [at]: { key: w.key, name: nameOf(w.name, ran ?? undefined), ran: ran ?? s[at]?.ran ?? { title: w.name, overlay: true, plots: [], hlines: [], strategy: null }, times: ran ? times : s[at]?.times ?? [], of: w.of, error } }))
      const over = `${w.of}/${last.t}/${now}`
      if (done.get(at) === over) continue
      done.set(at, over)
      newest.set(at, w.of)
      // One that was set anew meanwhile is not taken back to what it was.
      const still = () => newest.get(at) === w.of
      void inOrder(`pine/${at}/${w.of}`, () => runScript(w.source, symbol, interval, { history: whole || undefined, since: whole ? undefined : since, inputs: w.inputs }), (r) => { if (still()) put(r.ran, r.times, r.error?.message ?? null) }, (e) => { done.delete(at); if (still()) put(null, [], e.message) })
    }
  }, [here, what, last?.t, now])
  // Those of charts nobody looks at any more.
  useEffect(() => {
    looked.set(here, (looked.get(here) ?? 0) + 1)
    return () => {
      looked.set(here, looked.get(here)! - 1)
      if (looked.get(here)) return
      looked.delete(here)
      for (const k of [...newest.keys()]) if (k.startsWith(`${here}/`)) { newest.delete(k); done.delete(k) }
      useWorkedOut.setState((s) => Object.fromEntries(Object.entries(s).filter(([k]) => !k.startsWith(`${here}/`))), true)
    }
  }, [here])
  const store = useWorkedOut()
  return useMemo(() => on.map((i) => store[`${here}/${i.key}`]).filter((w): w is Worked => !!w), [store, here, on])
}
/** Why an indicator could not be worked out, by its key. */
export const useWrong = (here: string, key: string) => useWorkedOut((s) => s[`${here}/${key}`]?.error ?? null)
/** An indicator as it was last worked out on a chart. */
export const useRan = (here: string, key: string | undefined) => useWorkedOut((s) => (key ? s[`${here}/${key}`]?.ran : undefined))
