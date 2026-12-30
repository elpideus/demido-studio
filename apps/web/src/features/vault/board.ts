/* A canvas file (`.canvas`), as JSON Canvas 1.0 says (jsoncanvas.org), Obsidian's own open format: cards with words, files,
   addresses and groups on an endless board, and lines between them. Read and written so that what this window does not know of
   stays in the file, and so that a file nobody changed is written as it was. */

export type Side = 'top' | 'right' | 'bottom' | 'left'
export interface Card {
  id: string; type: 'text' | 'file' | 'link' | 'group'; x: number; y: number; width: number; height: number
  /** "1" to "6", or a colour as `#rrggbb`. */
  color?: string
  text?: string; file?: string; subpath?: string; url?: string; label?: string
  [more: string]: unknown
}
export interface Line {
  id: string; fromNode: string; fromSide?: Side; fromEnd?: 'none' | 'arrow'; toNode: string; toSide?: Side; toEnd?: 'none' | 'arrow'; color?: string; label?: string
  [more: string]: unknown
}
export interface Board { nodes: Card[]; edges: Line[]; rest: Record<string, unknown> }

const TYPES = new Set(['text', 'file', 'link', 'group'])
const number = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : null)
/** Reads a canvas. An empty file is an empty board. Throws, in words, for what is none. */
export function readBoard(text: string): Board {
  if (!text.trim()) return { nodes: [], edges: [], rest: {} }
  let is: unknown
  try { is = JSON.parse(text) } catch { throw new Error('It is not written as a canvas is.') }
  if (typeof is !== 'object' || is === null || Array.isArray(is)) throw new Error('It is not written as a canvas is.')
  const { nodes = [], edges = [], ...rest } = is as Record<string, unknown>
  if (!Array.isArray(nodes) || !Array.isArray(edges)) throw new Error('It is not written as a canvas is.')
  const seen = new Set<string>()
  const cards = (nodes as Card[]).filter((n) => n && typeof n === 'object')
  for (const n of cards) {
    if (typeof n.id !== 'string' || seen.has(n.id) || !TYPES.has(n.type) || [n.x, n.y, n.width, n.height].some((v) => number(v) === null)) throw new Error('A card of it has no place, no name of its own, or is of a kind this window does not know. It is left as it is.')
    seen.add(n.id)
  }
  return { nodes: cards, edges: (edges as Line[]).filter((e) => e && typeof e === 'object').map((e) => (typeof e.id === 'string' ? e : { ...e, id: newId() })), rest }
}
/** Writes it as Obsidian does, a card in a line, so that two versions of a file can be compared. */
export function writeBoard({ nodes, edges, rest }: Board): string {
  const list = (all: object[]) => (all.length ? `[\n${all.map((o) => `\t\t${JSON.stringify(o)}`).join(',\n')}\n\t]` : '[]')
  return `{\n${[`\t"nodes":${list(nodes)}`, `\t"edges":${list(edges)}`, ...Object.entries(rest).map(([k, v]) => `\t${JSON.stringify(k)}:${JSON.stringify(v)}`)].join(',\n')}\n}`
}

export const newId = () => Array.from(crypto.getRandomValues(new Uint8Array(8)), (b) => b.toString(16).padStart(2, '0')).join('')
/** The board's lines are this far apart, and what is moved keeps to them. */
export const GRID = 20
export const even = (n: number) => Math.round(n / GRID) * GRID
export const LEAST = { width: 80, height: 40 }

export interface Box { x: number; y: number; width: number; height: number }
export const within = (inner: Box, outer: Box) => inner.x >= outer.x && inner.y >= outer.y && inner.x + inner.width <= outer.x + outer.width && inner.y + inner.height <= outer.y + outer.height
export const touches = (a: Box, b: Box) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
export function around(all: Box[]): Box | null {
  if (!all.length) return null
  const x = Math.min(...all.map((b) => b.x)), y = Math.min(...all.map((b) => b.y))
  return { x, y, width: Math.max(...all.map((b) => b.x + b.width)) - x, height: Math.max(...all.map((b) => b.y + b.height)) - y }
}
/** What goes along when these are moved: all that lies wholly in a group. */
export function goingAlong(nodes: Card[], ids: ReadonlySet<string>): Set<string> {
  const out = new Set(ids)
  for (const g of nodes) if (ids.has(g.id) && g.type === 'group') for (const n of nodes) if (n.id !== g.id && within(n, g)) out.add(n.id)
  return out
}

const OUT: Record<Side, [number, number]> = { top: [0, -1], right: [1, 0], bottom: [0, 1], left: [-1, 0] }
export const spot = (b: Box, side: Side): [number, number] => (side === 'top' ? [b.x + b.width / 2, b.y] : side === 'bottom' ? [b.x + b.width / 2, b.y + b.height] : side === 'left' ? [b.x, b.y + b.height / 2] : [b.x + b.width, b.y + b.height / 2])
/** The side of a card that looks to a point. */
export function facing(b: Box, [x, y]: [number, number]): Side {
  const dx = (x - b.x - b.width / 2) / Math.max(1, b.width), dy = (y - b.y - b.height / 2) / Math.max(1, b.height)
  return Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? 'right' : 'left') : dy > 0 ? 'bottom' : 'top'
}
const middle = (b: Box): [number, number] => [b.x + b.width / 2, b.y + b.height / 2]
export interface Drawn { d: string; from: [number, number]; to: [number, number]; fromOut: [number, number]; toOut: [number, number]; mid: [number, number] }
/** The line between two spots: out of the side it leaves, into the side it comes to. */
export function curve(from: [number, number], fromSide: Side, to: [number, number], toSide: Side): Drawn {
  const far = Math.hypot(to[0] - from[0], to[1] - from[1]), pull = Math.max(24, Math.min(240, far / 2)), a = OUT[fromSide], b = OUT[toSide]
  const c1: [number, number] = [from[0] + a[0] * pull, from[1] + a[1] * pull], c2: [number, number] = [to[0] + b[0] * pull, to[1] + b[1] * pull]
  const at = (i: 0 | 1) => (from[i] + 3 * c1[i] + 3 * c2[i] + to[i]) / 8
  return { d: `M ${from.join(' ')} C ${c1.join(' ')} ${c2.join(' ')} ${to.join(' ')}`, from, to, fromOut: a, toOut: b, mid: [at(0), at(1)] }
}
export function lineOf(e: Line, cards: ReadonlyMap<string, Card>): Drawn | null {
  const a = cards.get(e.fromNode), b = cards.get(e.toNode)
  if (!a || !b) return null
  const from = e.fromSide && OUT[e.fromSide] ? e.fromSide : facing(a, middle(b)), to = e.toSide && OUT[e.toSide] ? e.toSide : facing(b, middle(a))
  return curve(spot(a, from), from, spot(b, to), to)
}
/** An arrow's head at the end of a line, by the way it comes in. */
export function head([x, y]: [number, number], [ox, oy]: [number, number]): string {
  const back = 11, wide = 6
  return `M ${x} ${y} L ${x + ox * back - oy * wide} ${y + oy * back + ox * wide} L ${x + ox * back + oy * wide} ${y + oy * back - ox * wide} Z`
}

/** Obsidian's six colours, by where they stand in the circle of colours. */
export const COLOURS: [id: string, name: string, hue: number][] = [['1', 'Red', 25], ['2', 'Orange', 55], ['3', 'Yellow', 95], ['4', 'Green', 150], ['5', 'Cyan', 210], ['6', 'Purple', 305]]
/** What a card is drawn in; none for one without a colour, or with one that is no colour. */
export const colourOf = (color: unknown): string | undefined => {
  const known = COLOURS.find(([id]) => id === color)
  return known ? `oklch(0.66 0.15 ${known[2]})` : typeof color === 'string' && /^#[0-9a-f]{3,8}$/i.test(color) ? color : undefined
}

/** The steps back and forward: boards as they were, the last last. */
export interface Past { back: Board[]; on: Board[] }
export const step = (p: Past, was: Board): Past => ({ back: [...p.back, was].slice(-200), on: [] })
