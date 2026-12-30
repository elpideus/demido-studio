/* What the person draws on the chart: each kind of drawing, how it looks, and where it can be taken hold of. */
import { AlignJustify, ArrowUpRight, Baseline, Brush, ChevronsLeftRight, Circle, Eraser, Minus, MousePointer2, MoveRight, MoveUpRight, RectangleHorizontal, Ruler, SeparatorVertical, Slash, TrendingDown, TrendingUp, Type } from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import type { CSSProperties } from 'react'
import { fmt, percent } from './kept'
import type { Scale } from './scale'

export interface Point { i: number; p: number }
export type Shape = 'trend' | 'ray' | 'extended' | 'hline' | 'hray' | 'vline' | 'channel' | 'rect' | 'ellipse' | 'arrow' | 'brush' | 'fib' | 'long' | 'short' | 'text'
/** How one looks, where the person set it. */
export interface Style { colour?: string; width?: number; dash?: boolean }
/** What every drawing has beside its places. */
export interface Extras { text?: string; style?: Style; locked?: boolean }
/** `c`: a third place, of the channel's other line and of a position's stop. `more`: the rest of a line drawn by hand. */
export interface Drawing extends Extras { id: number; type: Shape; a: Point; b: Point; c?: Point; more?: Point[] }
export type Tool = 'cursor' | Shape | 'measure' | 'erase' | 'replay'
export type Part = 'a' | 'b' | 'c' | 'all'

/** `key`: with Alt, as in TradingView. */
export interface ToolOf { value: Exclude<Tool, 'replay'>; label: string; how: string; icon: LucideIcon; key?: string }
export const TOOLS: ToolOf[] = [
  { value: 'cursor', label: 'Move and zoom', how: 'Escape', icon: MousePointer2 },
  { value: 'trend', label: 'Trend line', how: 'drag', icon: Slash, key: 'T' },
  { value: 'ray', label: 'Ray, that goes on to the right', how: 'drag', icon: MoveUpRight, key: 'R' },
  { value: 'extended', label: 'Line that goes on both ways', how: 'drag', icon: ChevronsLeftRight, key: 'E' },
  { value: 'hline', label: 'Horizontal line', how: 'press', icon: Minus, key: 'H' },
  { value: 'hray', label: 'Horizontal ray', how: 'press', icon: MoveRight, key: 'J' },
  { value: 'vline', label: 'Vertical line', how: 'press', icon: SeparatorVertical, key: 'V' },
  { value: 'channel', label: 'Parallel channel', how: 'drag', icon: Baseline, key: 'C' },
  { value: 'rect', label: 'Rectangle', how: 'drag', icon: RectangleHorizontal, key: 'B' },
  { value: 'ellipse', label: 'Ellipse', how: 'drag', icon: Circle },
  { value: 'arrow', label: 'Arrow', how: 'drag', icon: ArrowUpRight },
  { value: 'brush', label: 'Draw by hand', how: 'drag', icon: Brush },
  { value: 'text', label: 'Text', how: 'press', icon: Type, key: 'N' },
  { value: 'fib', label: 'Fibonacci levels', how: 'drag', icon: AlignJustify, key: 'F' },
  { value: 'long', label: 'Bought here: target and stop', how: 'drag', icon: TrendingUp },
  { value: 'short', label: 'Sold here: target and stop', how: 'drag', icon: TrendingDown },
  { value: 'measure', label: 'Measure', how: 'drag', icon: Ruler, key: 'M' },
  { value: 'erase', label: 'Erase', how: 'press a drawing', icon: Eraser },
]
/** Those that share a button: the one used last is on it, the others behind it. */
export const GROUPS: { label: string; tools: ToolOf['value'][] }[] = [
  { label: 'Move', tools: ['cursor'] },
  { label: 'Lines', tools: ['trend', 'ray', 'extended', 'channel'] },
  { label: 'Levels', tools: ['hline', 'hray', 'vline'] },
  { label: 'Shapes', tools: ['rect', 'ellipse', 'arrow', 'brush'] },
  { label: 'Text', tools: ['text'] },
  { label: 'Plans', tools: ['fib', 'long', 'short'] },
  { label: 'Measure', tools: ['measure'] },
  { label: 'Erase', tools: ['erase'] },
]
/** Drawn with one press. */
export const ONCE: ReadonlySet<Tool> = new Set(['hline', 'hray', 'vline', 'text'])
const LEVELS = [0, 0.236, 0.382, 0.5, 0.618, 0.786, 1]
/** What can be chosen for one: the first is how they come. */
export const INKS: { value: string; label: string }[] = [
  { value: 'var(--mk-blue)', label: 'Blue' }, { value: 'var(--d-color-text-primary)', label: 'Plain' }, { value: 'var(--mk-amber)', label: 'Amber' }, { value: 'var(--mk-orange)', label: 'Orange' },
  { value: 'var(--mk-pink)', label: 'Pink' }, { value: 'var(--mk-purple)', label: 'Purple' }, { value: 'var(--mk-teal)', label: 'Teal' }, { value: 'var(--mk-lime)', label: 'Green' },
]
export const nameOfShape = (type: Shape) => TOOLS.find((t) => t.value === type)?.label.split(/[,:]/)[0] ?? 'Drawing'

/** A new one from where the press began and ended. `range`: how much price is shown, for what the drag does not say. */
export function madeOf(type: Shape, a: Point, b: Point, range: number): Omit<Drawing, 'id'> {
  if (type === 'channel') return { type, a, b, c: { i: a.i, p: a.p - range * 0.12 } }
  if (type === 'long' || type === 'short') {
    // The target is on the side the position wins, however it was dragged; the stop half as far, to be moved.
    const far = Math.abs(b.p - a.p) * (type === 'long' ? 1 : -1), [left, right] = a.i < b.i ? [a, b] : [b, a]
    return { type, a: { i: left.i, p: a.p }, b: { i: right.i, p: a.p + far }, c: { i: left.i, p: a.p - far / 2 } }
  }
  return { type, a, b }
}

/** Where a line from one place through another leaves the chart. */
function farOf(x1: number, y1: number, x2: number, y2: number, w: number, h: number) {
  if (x2 === x1) return { x: x1, y: y2 >= y1 ? h : 0 }
  const x = x2 > x1 ? w + 10 : -10
  return { x, y: y1 + ((x - x1) * (y2 - y1)) / (x2 - x1) }
}

/** `held`: chosen, so its ends can be taken hold of. `data-part` says what a press takes: an end, or all of it. */
export function DrawingShape({ d, X, Y, w, h, held, axis = fmt }: { d: Omit<Drawing, 'id'>; X: Scale; Y: Scale; w: number; h: number; held?: boolean; axis?: (v: number) => string }) {
  const x1 = X(d.a.i), y1 = Y(d.a.p), x2 = X(d.b.i), y2 = Y(d.b.p)
  const dash = d.style?.dash ? '6 4' : undefined
  const end = (part: Part, x: number, y: number) => <circle data-part={part} cx={x} cy={y} r={5} />
  const ends = held && !d.locked && <>{end('a', x1, y1)}{!ONCE.has(d.type) && end('b', x2, y2)}</>
  const line = (ax: number, ay: number, bx: number, by: number) => <><line x1={ax} y1={ay} x2={bx} y2={by} strokeDasharray={dash} /><line className="mk__hit" x1={ax} y1={ay} x2={bx} y2={by} /></>
  switch (d.type) {
    case 'hline': return <>{line(0, y1, w, y1)}{ends}</>
    case 'hray': return <>{line(x1, y1, w, y1)}{ends}</>
    case 'vline': return <>{line(x1, 0, x1, h)}{ends}</>
    case 'trend': return <>{line(x1, y1, x2, y2)}{ends}</>
    case 'ray': { const far = farOf(x1, y1, x2, y2, w, h); return <>{line(x1, y1, far.x, far.y)}{ends}</> }
    case 'extended': { const far = farOf(x1, y1, x2, y2, w, h), back = farOf(x2, y2, x1, y1, w, h); return <>{line(back.x, back.y, far.x, far.y)}{ends}</> }
    case 'arrow': {
      const turn = Math.atan2(y2 - y1, x2 - x1), wing = (by: number) => `${(x2 - 11 * Math.cos(turn + by)).toFixed(1)},${(y2 - 11 * Math.sin(turn + by)).toFixed(1)}`
      return <>{line(x1, y1, x2, y2)}<polyline points={`${wing(0.45)} ${x2},${y2} ${wing(-0.45)}`} />{ends}</>
    }
    case 'channel': {
      const by = (d.c?.p ?? d.a.p) - d.a.p, u1 = Y(d.a.p + by), u2 = Y(d.b.p + by)
      return <><polygon className="mk__fill" points={`${x1},${y1} ${x2},${y2} ${x2},${u2} ${x1},${u1}`} />{line(x1, y1, x2, y2)}{line(x1, u1, x2, u2)}<line className="mk__guide" x1={x1} y1={(y1 + u1) / 2} x2={x2} y2={(y2 + u2) / 2} />{ends}{held && !d.locked && end('c', x1, u1)}</>
    }
    case 'rect': return <><rect x={Math.min(x1, x2)} y={Math.min(y1, y2)} width={Math.abs(x2 - x1)} height={Math.abs(y2 - y1)} strokeDasharray={dash} />{ends}</>
    case 'ellipse': return <><ellipse cx={(x1 + x2) / 2} cy={(y1 + y2) / 2} rx={Math.abs(x2 - x1) / 2} ry={Math.abs(y2 - y1) / 2} strokeDasharray={dash} />{ends}</>
    case 'brush': { const points = [d.a, ...(d.more ?? []), d.b].map((p) => `${X(p.i).toFixed(1)},${Y(p.p).toFixed(1)}`).join(' '); return <><polyline points={points} strokeDasharray={dash} /><polyline className="mk__hit" points={points} /></> }
    case 'text': {
      const lines = (d.text ?? '').split('\n'), wide = Math.max(...lines.map((l) => l.length)) * 7 + 12
      return <><rect className="mk__words" x={x1 - 6} y={y1 - 14} width={wide} height={lines.length * 16 + 6} rx={4} data-held={held ? '' : undefined} />{lines.map((l, k) => <text key={k} className="mk__text" x={x1} y={y1 + k * 16}>{l}</text>)}</>
    }
    case 'long':
    case 'short': {
      const stop = d.c?.p ?? d.a.p, ys = Y(stop), left = Math.min(x1, x2), wide = Math.abs(x2 - x1), off = (p: number) => percent((p / d.a.p - 1) * 100)
      const pays = Math.abs(d.b.p - d.a.p) / (Math.abs(stop - d.a.p) || 1)
      const said = (p: number, y: number, over: boolean, what: string) => <text x={left + 4} y={over ? y - 4 : y + 12}>{`${what} ${axis(p)} (${off(p)})`}</text>
      return (
        <>
          <rect className="mk__wins" x={left} y={Math.min(y1, y2)} width={wide} height={Math.abs(y2 - y1)} />
          <rect className="mk__loses" x={left} y={Math.min(y1, ys)} width={wide} height={Math.abs(ys - y1)} />
          {line(left, y1, left + wide, y1)}
          {said(d.b.p, y2, y2 < y1, 'Target')}{said(stop, ys, ys < y1, 'Stop')}
          <text x={left + 4} y={y1 - 4}>{`${axis(d.a.p)}, wins ${pays.toFixed(1)} for each 1 at risk`}</text>
          {ends}{held && !d.locked && end('c', x1, ys)}
        </>
      )
    }
    case 'fib': {
      const left = Math.min(x1, x2), right = Math.max(x1, x2)
      return (
        <>
          <line className="mk__guide" x1={x1} y1={y1} x2={x2} y2={y2} />
          {LEVELS.map((l) => {
            // 0 is where the move ended, 1 where it began, as everybody reads these.
            const p = d.b.p + (d.a.p - d.b.p) * l, y = Y(p)
            return <g key={l} className="mk__level">{line(left, y, right, y)}<text x={left + 4} y={y - 3}>{`${l} · ${axis(p)}`}</text></g>
          })}
          {ends}
        </>
      )
    }
  }
}

/** What a drawing's group is given, so that it has the look the person chose. */
export const looksOf = (s: Style | undefined): CSSProperties | undefined => (s?.colour || s?.width ? { ...(s.colour ? { '--mk-ink': s.colour } : null), ...(s.width ? { '--mk-thick': `${s.width}px` } : null) } as CSSProperties : undefined)

/** The drawing with what was taken hold of at another place. */
export function moved(d: Drawing, part: Part, by: Point): Drawing {
  const go = (p: Point): Point => ({ i: p.i + by.i, p: p.p + by.p })
  const once = ONCE.has(d.type)
  if (part === 'c') return { ...d, c: d.c && { i: d.c.i, p: d.c.p + by.p } }
  return {
    ...d,
    a: part === 'b' ? d.a : go(d.a), b: part === 'a' && !once ? d.b : go(d.b),
    ...(d.c ? { c: part === 'all' ? go(d.c) : part === 'a' ? { i: d.c.i + by.i, p: d.type === 'channel' ? d.c.p + by.p : d.c.p } : d.c } : null),
    ...(d.more ? { more: part === 'all' ? d.more.map(go) : d.more } : null),
  }
}
