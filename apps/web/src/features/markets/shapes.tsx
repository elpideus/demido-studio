/* What the person draws on the chart: each kind of drawing, how it looks, and where it can be taken hold of. */
import { AlignJustify, Eraser, Minus, MousePointer2, MoveUpRight, RectangleHorizontal, Ruler, SeparatorVertical, Slash } from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import { fmt } from './kept'
import type { Scale } from './scale'

export interface Point { i: number; p: number }
export type Shape = 'trend' | 'ray' | 'hline' | 'vline' | 'rect' | 'fib'
export interface Drawing { id: number; type: Shape; a: Point; b: Point }
export type Tool = 'cursor' | Shape | 'measure' | 'erase'

/** `key`: with Alt, as in TradingView. `once`: a press is enough, nothing is dragged. */
export const TOOLS: { value: Tool; label: string; how: string; icon: LucideIcon; key?: string }[] = [
  { value: 'cursor', label: 'Move and zoom', how: 'Escape', icon: MousePointer2 },
  { value: 'trend', label: 'Trend line', how: 'drag', icon: Slash, key: 'T' },
  { value: 'ray', label: 'Ray, that goes on to the right', how: 'drag', icon: MoveUpRight, key: 'R' },
  { value: 'hline', label: 'Horizontal line', how: 'press', icon: Minus, key: 'H' },
  { value: 'vline', label: 'Vertical line', how: 'press', icon: SeparatorVertical, key: 'V' },
  { value: 'rect', label: 'Rectangle', how: 'drag', icon: RectangleHorizontal, key: 'B' },
  { value: 'fib', label: 'Fibonacci levels', how: 'drag', icon: AlignJustify, key: 'F' },
  { value: 'measure', label: 'Measure', how: 'drag', icon: Ruler, key: 'M' },
  { value: 'erase', label: 'Erase', how: 'press a drawing', icon: Eraser },
]
/** Drawn with one press. */
export const ONCE: ReadonlySet<Tool> = new Set(['hline', 'vline'])
const LEVELS = [0, 0.236, 0.382, 0.5, 0.618, 0.786, 1]

/** `held`: chosen, so its ends can be taken hold of. `data-part` says what a press takes: an end, or all of it. */
export function DrawingShape({ d, X, Y, w, h, held, axis = fmt }: { d: Pick<Drawing, 'type' | 'a' | 'b'>; X: Scale; Y: Scale; w: number; h: number; held?: boolean; axis?: (v: number) => string }) {
  const x1 = X(d.a.i), y1 = Y(d.a.p), x2 = X(d.b.i), y2 = Y(d.b.p)
  const ends = held && <><circle data-part="a" cx={x1} cy={y1} r={5} />{d.type !== 'hline' && d.type !== 'vline' && <circle data-part="b" cx={x2} cy={y2} r={5} />}</>
  const line = (ax: number, ay: number, bx: number, by: number) => <><line x1={ax} y1={ay} x2={bx} y2={by} /><line className="mk__hit" x1={ax} y1={ay} x2={bx} y2={by} /></>
  if (d.type === 'hline') return <>{line(0, y1, w, y1)}{ends}</>
  if (d.type === 'vline') return <>{line(x1, 0, x1, h)}{ends}</>
  if (d.type === 'trend') return <>{line(x1, y1, x2, y2)}{ends}</>
  if (d.type === 'ray') {
    // Past its second point, as far as the chart goes.
    const far = x2 === x1 ? { x: x1, y: y2 >= y1 ? h : 0 } : { x: x2 > x1 ? w + 10 : -10, y: 0 }
    if (x2 !== x1) far.y = y1 + ((far.x - x1) * (y2 - y1)) / (x2 - x1)
    return <>{line(x1, y1, far.x, far.y)}{ends}</>
  }
  if (d.type === 'rect') return <><rect x={Math.min(x1, x2)} y={Math.min(y1, y2)} width={Math.abs(x2 - x1)} height={Math.abs(y2 - y1)} />{ends}</>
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

/** The drawing with what was taken hold of at another place. */
export function moved(d: Drawing, part: 'a' | 'b' | 'all', by: Point): Drawing {
  const go = (p: Point): Point => ({ i: p.i + by.i, p: p.p + by.p })
  return { ...d, a: part === 'b' ? d.a : go(d.a), b: part === 'a' && d.type !== 'hline' && d.type !== 'vline' ? d.b : go(d.b) }
}
