/* What stands still on the chart while the pointer moves over it: the candles, the indicators' lines and panes, a
   strategy's orders, and the axes. Drawn at its real size in plain SVG, so lines stay one pixel wide; many candles are one
   path, not an element each. */
import { memo } from 'react'
import type { ChartType, Look } from './kept'
import { fmt } from './kept'
import type { Candle, Drawer, Line, Plot } from './plot'
import { TIME, timeTicks, type Prices, type Scale } from './scale'

/** An indicator on the chart. */
export interface Shown { key: string; name: string; hidden: boolean; drawer: Drawer; /** Why it is not worked out. */ wrong?: string | null }
export type Plotted = Shown & { plot: Plot }
/** A strategy's order on the chart (M26): an arrow under or over the candle it filled in, as TradingView marks them. */
export interface Mark { i: number; long: boolean; exit: boolean; label: string; title: string }
/** Another symbol drawn over this one (M30), its closes put on this chart's candles; rebased at the first one shown. */
export interface Compared { key: string; name: string; color: string; values: (number | null)[] }
export type Rebased = Compared & { line: Line }

/** Everything's place, worked out once for each view (chart.tsx). */
export interface Space { /** Of its own for each chart, for what is cut to size. */ id: string; w: number; h: number; W: number; mainH: number; paneH: number; start: number; step: number; first: number; last: number; X: Scale; prices: Prices; axis: (v: number) => string }

const n = (v: number) => v.toFixed(1)

/** `foot`: where nothing is, for a line that is filled down to it. */
function Series({ line, s, Y, foot }: { line: Line; s: Space; Y: Scale; foot: number }) {
  if (line.colorAt) {
    const parts = []
    for (let i = s.first + 1; i < s.last; i++) {
      const a = line.values[i - 1], b = line.values[i]
      if (a == null || b == null) continue
      parts.push(<line key={i} x1={s.X(i - 1)} y1={Y(a)} x2={s.X(i)} y2={Y(b)} style={{ stroke: line.colorAt(i) }} />)
    }
    return <g className="mk__line">{parts}</g>
  }
  if (line.style === 'dots') {
    const r = Math.max(1, Math.min(2.5, s.step * 0.22))
    let d = ''
    for (let i = s.first; i < s.last; i++) { const v = line.values[i]; if (v != null) d += `M${n(s.X(i) - r)} ${n(Y(v))}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0` }
    return <path d={d} style={{ fill: line.color }} />
  }
  let d = '', under = '', pen = false, from = '', to = ''
  // From one before the first to one after the last, so a line does not end at the chart's edge.
  for (let i = Math.max(0, s.first - 1); i < Math.min(line.values.length, s.last + 1); i++) {
    const p = line.values[i]
    if (p == null) { if (pen) under += `L${to} ${foot}L${from} ${foot}Z`; pen = false; continue }
    const x = n(s.X(i)), y = n(Y(p)), put = !pen ? `M${x} ${y}` : line.style === 'step' ? `H${x}V${y}` : `L${x} ${y}`
    d += put
    under += put
    if (!pen) from = x
    to = x
    pen = true
  }
  if (pen) under += `L${to} ${foot}L${from} ${foot}Z`
  return <>{line.style === 'area' && <path className="mk__under" d={under} style={{ fill: line.color }} />}<path className="mk__line" d={d} style={{ stroke: line.color, strokeWidth: (line.width ?? 1) > 1 ? line.width! + 0.5 : undefined }} strokeDasharray={line.dash ? '4 4' : undefined} /></>
}

function Band({ band, s, Y }: { band: NonNullable<Plot['band']>; s: Space; Y: Scale }) {
  const parts = []
  for (let i = s.first + 1; i < s.last; i++) {
    const u0 = band.upper[i - 1], u1 = band.upper[i], l0 = band.lower[i - 1], l1 = band.lower[i]
    if (u0 == null || u1 == null || l0 == null || l1 == null) continue
    parts.push(<polygon key={i} points={`${s.X(i - 1)},${Y(u0)} ${s.X(i)},${Y(u1)} ${s.X(i)},${Y(l1)} ${s.X(i - 1)},${Y(l0)}`} style={{ fill: band.colorAt ? band.colorAt(i) : band.color }} />)
  }
  return <g className="mk__band">{parts}</g>
}

function Candles({ data, s, type }: { data: Candle[]; s: Space; type: ChartType }) {
  const { Y } = s.prices, wide = Math.max(1, s.step * 0.64)
  if (type === 'line' || type === 'step' || type === 'area' || type === 'baseline') {
    let d = ''
    const from = Math.max(0, s.first - 1), to = Math.min(data.length, s.last + 1)
    for (let i = from; i < to; i++) { const x = n(s.X(i)), y = n(Y(data[i]!.c)); d += !d ? `M${x} ${y}` : type === 'step' ? `H${x}V${y}` : `L${x} ${y}` }
    if (type === 'baseline') {
      // Over and under the middle of what is shown, each side in its own colour.
      const mid = Math.round(s.mainH / 2), under = d && `${d}L${n(s.X(to - 1))} ${mid}L${n(s.X(from))} ${mid}Z`
      return (
        <>
          {(['up', 'down'] as const).map((way) => (
            <g key={way} className="mk__side" data-up={way === 'up' ? '' : undefined}>
              <clipPath id={`${s.id}-${way}`}><rect width={s.W} height={way === 'up' ? mid : Math.max(0, s.mainH - mid)} y={way === 'up' ? 0 : mid} /></clipPath>
              <g clipPath={`url(#${s.id}-${way})`}><path className="mk__under" d={under} /><path className="mk__line" d={d} /></g>
            </g>
          ))}
          <line className="mk__middle" x1={0} x2={s.W} y1={mid} y2={mid} />
        </>
      )
    }
    return (
      <g className="mk__close">
        {type === 'area' && d && <path d={`${d}L${n(s.X(to - 1))} ${s.mainH}L${n(s.X(from))} ${s.mainH}Z`} fill={`url(#${s.id}-area)`} stroke="none" />}
        <path className="mk__line" d={d} />
      </g>
    )
  }
  const wick = { up: '', down: '' }, body = { up: '', down: '' }, empty = { up: '', down: '' }
  for (let i = s.first; i < s.last; i++) {
    const c = data[i]
    if (!c) continue
    const rose = c.c >= c.o
    // Hollow candles say two things: by their shape whether the price rose in it, by their colour whether it closed over the one before.
    const way = (type === 'hollow' || type === 'columns' ? c.c >= (data[i - 1]?.c ?? c.o) : rose) ? 'up' : 'down'
    const x = s.X(i), left = n(x - wide / 2)
    if (type === 'columns') { const y = Y(c.c); body[way] += `M${left} ${n(y)}h${n(wide)}V${n(s.mainH)}h${n(-wide)}z`; continue }
    if (type === 'highlow') { body[way] += `M${left} ${n(Y(c.h))}h${n(wide)}v${n(Math.max(1, Y(c.l) - Y(c.h)))}h${n(-wide)}z`; continue }
    if (type === 'bars') { wick[way] += `M${n(x)} ${n(Y(c.h))}V${n(Y(c.l))}M${left} ${n(Y(c.o))}H${n(x)}M${n(x)} ${n(Y(c.c))}H${n(x + wide / 2)}`; continue }
    const top = Y(Math.max(c.o, c.c)), high = Math.max(1, Math.abs(Y(c.o) - Y(c.c))), box = `M${left} ${n(top)}h${n(wide)}v${n(high)}h${n(-wide)}z`
    wick[way] += `M${n(x)} ${n(Y(c.h))}V${n(top)}M${n(x)} ${n(top + high)}V${n(Y(c.l))}`
    if (type === 'hollow' && rose) empty[way] += box
    else body[way] += box
  }
  const thin = { strokeWidth: Math.max(0.6, Math.min(1.25, s.step * 0.35)) }
  return <>{(['down', 'up'] as const).map((way) => <g key={way} className="mk__candle" data-up={way === 'up' ? '' : undefined}><path className="mk__wick" d={wick[way]} style={thin} /><path className="mk__body" d={body[way]} />{empty[way] && <path className="mk__empty" d={empty[way]} style={thin} />}</g>)}</>
}

/** How much was traded, along the foot of the prices. */
function Volume({ data, s }: { data: Candle[]; s: Space }) {
  let most = 0
  for (let i = s.first; i < s.last; i++) most = Math.max(most, data[i]?.v ?? 0)
  if (!most) return null
  const wide = Math.max(1, s.step * 0.64), high = s.mainH * 0.18, d = { up: '', down: '' }
  for (let i = s.first; i < s.last; i++) { const c = data[i]!, h = (c.v / most) * high; if (h > 0) d[c.c >= c.o ? 'up' : 'down'] += `M${n(s.X(i) - wide / 2)} ${n(s.mainH - h)}h${n(wide)}V${s.mainH}h${n(-wide)}z` }
  return <g className="mk__volume"><path d={d.down} /><path data-up="" d={d.up} /></g>
}

/** The highest and the lowest price of what is shown, written beside it. */
function Extremes({ data, s }: { data: Candle[]; s: Space }) {
  let high = s.first, low = s.first
  for (let i = s.first; i < s.last; i++) { if (data[i]!.h > data[high]!.h) high = i; if (data[i]!.l < data[low]!.l) low = i }
  return <g className="mk__extremes">{([[high, data[high]!.h, -6], [low, data[low]!.l, 14]] as const).map(([i, p, by]) => {
    const x = s.X(i), right = x < s.W / 2, y = s.prices.Y(p) + by
    return <text key={by} x={x + (right ? 4 : -4)} y={y} textAnchor={right ? 'start' : 'end'}>{fmt(p)}</text>
  })}</g>
}

/** Entries in blue (long) or red (short), exits in purple; under the candle when buying, over it when selling. */
function Marks({ marks, data, s }: { marks: Mark[]; data: Candle[]; s: Space }) {
  const stack = new Map<string, number>(), { Y } = s.prices
  return marks.filter((m) => m.i >= s.first && m.i < s.last).map((m, k) => {
    const under = m.long !== m.exit
    const key = `${m.i}${under ? 'u' : 'o'}`, over = stack.get(key) ?? 0
    stack.set(key, over + 1)
    const x = s.X(m.i), y = under ? Y(data[m.i]!.l) + 6 + over * 26 : Y(data[m.i]!.h) - 6 - over * 26, r = 5
    return (
      <g key={k} className="mk__mark" data-kind={m.exit ? 'exit' : m.long ? 'long' : 'short'}>
        <title>{m.title}</title>
        <path d={under ? `M${x} ${y}l${r} ${r * 1.6}h${-2 * r}z` : `M${x} ${y}l${r} ${-r * 1.6}h${-2 * r}z`} />
        {s.step > 5 && <text x={x} y={under ? y + r * 1.6 + 11 : y - r * 1.6 - 4} textAnchor="middle">{m.label}</text>}
      </g>
    )
  })
}

function Pane({ p, s, top }: { p: Plotted; s: Space; top: number }) {
  const bars = p.plot.bars ?? [], lines = p.plot.lines ?? []
  let min = p.plot.range?.[0] ?? (bars.length ? 0 : Infinity), max = p.plot.range?.[1] ?? (bars.length ? 0 : -Infinity)
  if (!p.plot.range) {
    const see = (v: number | null | undefined) => { if (v != null) { if (v < min) min = v; if (v > max) max = v } }
    for (let i = s.first; i < s.last; i++) { for (const l of lines) see(l.values[i]); for (const b of bars) see(b.values[i]) }
    if (!Number.isFinite(min) || !Number.isFinite(max)) { min = 0; max = 1 }
    const g = (max - min) * 0.1 || 1
    max += g
    if (min < 0 || !bars.length) min -= g
  }
  const Y: Scale = (v) => top + 22 + ((max - v) / (max - min)) * (s.paneH - 28)
  const wide = Math.max(1, s.step * 0.64), foot = Y(Math.max(min, Math.min(max, 0)))
  return (
    <g>
      <line className="mk__rule" x1={0} x2={s.w} y1={top} y2={top} />
      {(p.plot.guides ?? []).filter((g) => g >= min && g <= max).map((g) => (
        <g key={g}><line className="mk__grid" x1={0} x2={s.W} y1={Y(g)} y2={Y(g)} strokeDasharray="3 4" /><text className="mk__tick" x={s.W + 8} y={Y(g) + 4}>{g}</text></g>
      ))}
      {bars.map((b, k) => Array.from({ length: s.last - s.first }, (_, j) => {
        const i = s.first + j, v = b.values[i]
        return v == null ? null : <rect key={`${k}-${i}`} className="mk__column" x={s.X(i) - wide / 2} width={wide} y={Y(Math.max(v, 0))} height={Math.max(1, Math.abs(Y(v) - Y(0)))} style={{ fill: b.colorAt(i) }} />
      }))}
      {p.plot.band && <Band band={p.plot.band} s={s} Y={Y} />}
      <g clipPath={`url(#${s.id}-wide)`}>{lines.map((l, j) => <Series key={j} line={l} s={s} Y={Y} foot={foot} />)}</g>
    </g>
  )
}

export const Scene = memo(function Scene({ s, look, tags, data, times, type, overlays, panes, rebased, marks }: { s: Space; look: Look; tags: number[]; data: Candle[]; times: number[]; type: ChartType; overlays: Plotted[]; panes: Plotted[]; rebased: Rebased[]; marks: Mark[] }) {
  const { Y, ticks } = s.prices
  const under = timeTicks(times, s.first, s.last, s.step).filter((t) => s.X(t.i) > 12 && s.X(t.i) < s.W - 12)
  return (
    <>
      <defs>
        <clipPath id={`${s.id}-main`}><rect width={s.W} height={s.mainH} /></clipPath>
        <clipPath id={`${s.id}-wide`}><rect width={s.W} height={s.h} /></clipPath>
        <linearGradient id={`${s.id}-area`} x1="0" x2="0" y1="0" y2="1"><stop offset="0" stopColor="currentColor" stopOpacity="0.28" /><stop offset="1" stopColor="currentColor" stopOpacity="0" /></linearGradient>
      </defs>
      {ticks.map((t) => <g key={t}>{look.grid && <line className="mk__grid" x1={0} x2={s.W} y1={Y(t)} y2={Y(t)} />}{Y(t) > 8 && Y(t) < s.mainH - 6 && !tags.some((p) => Math.abs(Y(p) - Y(t)) < 15) && <text className="mk__tick" x={s.W + 8} y={Y(t) + 4}>{s.axis(t)}</text>}</g>)}
      {look.grid && under.map((t) => <line key={t.i} className="mk__grid" x1={s.X(t.i)} x2={s.X(t.i)} y1={0} y2={s.h - TIME} />)}
      <g clipPath={`url(#${s.id}-main)`}>
        {look.volume && <Volume data={data} s={s} />}
        {overlays.filter((p) => p.plot.band).map((p) => <Band key={p.key} band={p.plot.band!} s={s} Y={Y} />)}
        <Candles data={data} s={s} type={type} />
        {overlays.flatMap((p) => (p.plot.lines ?? []).map((l, k) => <Series key={`${p.key}-${k}`} line={l} s={s} Y={Y} foot={s.mainH} />))}
        {rebased.map((c) => <Series key={`cmp-${c.key}`} line={c.line} s={s} Y={Y} foot={s.mainH} />)}
        {look.extremes && <Extremes data={data} s={s} />}
        <Marks marks={marks} data={data} s={s} />
      </g>
      {panes.map((p, k) => <Pane key={p.key} p={p} s={s} top={s.mainH + k * s.paneH} />)}
      <line className="mk__rule" x1={0} x2={s.w} y1={s.h - TIME} y2={s.h - TIME} />
      {under.map((t) => <text key={t.i} className="mk__tick" data-strong={t.strong ? '' : undefined} x={s.X(t.i)} y={s.h - 7} textAnchor="middle">{t.text}</text>)}
    </>
  )
})
/** A value written on the price axis, over the numbers there; `under` it, how long the candle still lasts. */
export function Tag({ s, y, text, under, kind, up }: { s: Space; y: number; text: string; under?: string; kind?: 'last' | 'alert' | 'line'; up?: boolean }) {
  return <g><rect className={kind === 'last' ? 'mk__last' : `mk__tag${kind ? ` mk__tag--${kind}` : ''}`} x={s.W + 1} y={y - 9} width={s.w - s.W - 1} height={under ? 32 : 18} rx={3} data-up={up ? '' : undefined} /><text className={`mk__tick ${kind ? 'mk__tick--last' : 'mk__tick--tag'}`} x={s.W + 8} y={y + 4}>{text}</text>{under && <text className="mk__tick mk__tick--last" x={s.W + 8} y={y + 18}>{under}</text>}</g>
}
