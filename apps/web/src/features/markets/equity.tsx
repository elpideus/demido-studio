/* The equity at each candle's close against buying and holding, drawn at its real size. */
import { useEffect, useRef, useState } from 'react'
import { FlaskConical } from 'lucide-react'
import { Empty } from '@/ui'
import { day, fmt } from './kept'
import type { Backtest } from './pine-run'
import { roundTicks } from './scale'

const AXIS = 72, TOP = 8, BOTTOM = 20

export function Equity({ test, times, money }: { test: Backtest; times: number[]; money: (v: number | null | undefined) => string }) {
  const box = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ w: 0, h: 0 })
  const [at, setAt] = useState<number | null>(null)
  const [hold, setHold] = useState(true)
  useEffect(() => {
    if (!box.current) return
    const ro = new ResizeObserver(([e]) => e && setSize({ w: Math.floor(e.contentRect.width), h: Math.floor(e.contentRect.height) }))
    ro.observe(box.current)
    return () => ro.disconnect()
  }, [])
  const n = test.equity.length
  if (n < 2) return <Empty compact icon={FlaskConical} title="Too few candles" text="An equity curve needs two candles at least." />
  const W = Math.max(1, size.w - AXIS), H = Math.max(1, size.h - TOP - BOTTOM)
  let lo = Infinity, hi = -Infinity
  for (const line of hold ? [test.equity, test.buy_hold] : [test.equity]) for (const v of line) { if (v < lo) lo = v; if (v > hi) hi = v }
  const pad = (hi - lo) * 0.06 || Math.abs(hi) * 0.01 || 1
  lo -= pad; hi += pad
  const X = (i: number) => (i / (n - 1)) * W
  const Y = (v: number) => TOP + ((hi - v) / (hi - lo)) * H
  // One point per half pixel is all the eye can see; years of minutes would otherwise be tens of thousands.
  const every = Math.max(1, Math.floor(n / (W * 2)))
  const path = (vs: number[]) => {
    let d = ''
    for (let i = 0; i < n; i += every) d += `${d ? 'L' : 'M'}${X(i).toFixed(1)} ${Y(vs[i]!).toFixed(1)}`
    return `${d}L${X(n - 1).toFixed(1)} ${Y(vs[n - 1]!).toFixed(1)}`
  }
  const start = test.properties.initial_capital, i = at ?? n - 1
  const from = Y(Math.max(lo, Math.min(hi, start)))
  const dateOf = (k: number) => (times[k] ? day(times[k]!) : '')
  return (
    <div className="mkt__equity">
      <div className="mkt__equity-head">
        <span className="mkt__key" data-kind="equity">Equity <b>{money(test.equity[i])}</b></span>
        <label className="mkt__key" data-kind="hold"><input type="checkbox" className="d-checkbox" checked={hold} onChange={(e) => setHold(e.target.checked)} />Buy and hold {hold && <b>{money(test.buy_hold[i])}</b>}</label>
        <span className="mkt__when">{dateOf(i)}</span>
      </div>
      <div className="mkt__equity-box" ref={box} onPointerMove={(e) => { const x = e.clientX - e.currentTarget.getBoundingClientRect().left; setAt(x <= W ? Math.max(0, Math.min(n - 1, Math.round((x / W) * (n - 1)))) : null) }} onPointerLeave={() => setAt(null)}>
        {size.w > 0 && size.h > 40 && (
          <svg width={size.w} height={size.h} role="img" aria-label={`Equity from ${money(start)} to ${money(test.equity[n - 1])}${hold ? `, against buying and holding to ${money(test.buy_hold[n - 1])}` : ''}`}>
            {roundTicks(lo, hi, Math.max(2, H / 44)).map((t) => <g key={t}><line className="mk__grid" x1={0} x2={W} y1={Y(t)} y2={Y(t)} /><text className="mk__tick" x={W + 8} y={Y(t) + 4}>{fmt(t)}</text></g>)}
            {start > lo && start < hi && <line className="mkt__start" x1={0} x2={W} y1={from} y2={from} />}
            <path className="mkt__fill" d={`${path(test.equity)}L${W} ${from}L0 ${from}Z`} />
            {hold && <path className="mkt__line" data-kind="hold" d={path(test.buy_hold)} />}
            <path className="mkt__line" data-kind="equity" d={path(test.equity)} />
            {[0, Math.floor((n - 1) / 2), n - 1].map((k) => <text key={k} className="mk__tick" x={Math.max(36, Math.min(W - 36, X(k)))} y={size.h - 5} textAnchor="middle">{dateOf(k)}</text>)}
            {at != null && <line className="mkt__cross" x1={X(at)} x2={X(at)} y1={TOP} y2={TOP + H} />}
          </svg>
        )}
      </div>
    </div>
  )
}
