/* Marks on a page in a session's browser (DECISIONS Z14): point at something, draw round it, box it, or leave a note. The
   page itself says what is there (what it is, its words, where it leads, a selector to find it again), and that goes into
   the message box as words, for the model, which reads text and not pictures. */
import { useEffect, useRef, useState } from 'react'
import { MessageSquarePlus, MousePointer2, Pencil, Square, SquareDashedMousePointer, Trash2, Type, type LucideIcon } from 'lucide-react'
import type { TabFacts } from '@/data/browser'
import { toast } from '@/data/toasts'
import { insert } from '@/features/sessions/draft'
import { flat } from '@/features/sessions/said'
import { Icon, Tip } from '@/ui'
import { plural } from '@/ui/format'
import type { Box, Described, Live, Point } from './live'

type Tool = 'browse' | 'pick' | 'pen' | 'box' | 'note'
/** A mark, where it is on the page (scroll included), and what the page says is there. */
export interface Mark { n: number; kind: Exclude<Tool, 'browse'>; box: Box; path?: Point[]; note?: string; element: Described | null }

const TOOLS: { tool: Tool; icon: LucideIcon; label: string }[] = [
  { tool: 'browse', icon: MousePointer2, label: 'Use the page' },
  { tool: 'pick', icon: SquareDashedMousePointer, label: 'Point at something' },
  { tool: 'pen', icon: Pencil, label: 'Draw round it' },
  { tool: 'box', icon: Square, label: 'Box it' },
  { tool: 'note', icon: Type, label: 'A note' },
]
const NAMES: Record<string, string> = {
  p: 'paragraph', a: 'link', img: 'picture', svg: 'picture', picture: 'picture', video: 'video', canvas: 'drawing', button: 'button',
  input: 'field', textarea: 'field', select: 'choice', label: 'label', form: 'form', li: 'list item', ul: 'list', ol: 'list',
  table: 'table', tr: 'table row', td: 'table cell', th: 'table heading', figure: 'figure', nav: 'menu', header: 'top of the page',
  footer: 'foot of the page', article: 'article', main: 'main part', aside: 'side part', code: 'code', pre: 'code', span: 'text',
}

/** An element, in a few words a model can find it by. */
function inWords(el: Described | null): string {
  if (!el) return 'nothing there'
  const what = el.role && el.role !== 'generic' ? el.role : /^h[1-6]$/.test(el.tag) ? 'heading' : NAMES[el.tag] ?? 'part of the page'
  const said = el.label || el.text
  return `the ${what}${said ? ` "${flat(said, 120)}"` : ''}${el.href ? ` → ${el.href}` : ''} (\`${el.selector}\`)`
}
export function asText(marks: Mark[], tab: TabFacts | undefined): string {
  const lead = { pick: 'Pointed at', pen: 'Drawn round', box: 'Boxed' } as const
  const lines = marks.map((m) => `${m.n}. ${m.kind === 'note' ? `A note, "${m.note ?? ''}", on` : lead[m.kind]} ${inWords(m.element)}`)
  return `On ${tab?.title ? `"${tab.title}"` : 'the page'} (${tab?.address ?? ''}), I marked:\n${lines.join('\n')}`
}

export type Marks = ReturnType<typeof useMarks>

export function useMarks(live: Live) {
  const { tab, front, scroll } = live
  const [tool, setTool] = useState<Tool>('browse')
  const [marks, setMarks] = useState<Mark[]>([])
  const [hover, setHover] = useState<Box | null>(null)
  const [drawing, setDrawing] = useState<{ from: Point; to: Point; path: Point[] } | null>(null)
  const [noting, setNoting] = useState<{ at: Point; element: Described | null } | null>(null)
  const looked = useRef(0)
  // Marks are of one page: another page, or another tab, starts with none.
  useEffect(() => { setMarks([]); setHover(null); setNoting(null) }, [tab?.address, front])
  const add = (m: Omit<Mark, 'n'>) => setMarks((all) => [...all, { ...m, n: (all.at(-1)?.n ?? 0) + 1 }])
  const onPage = ([x, y]: Point): Point => [x + scroll[0], y + scroll[1]]
  const choose = (t: Tool) => { setTool(t); setHover(null); setNoting(null); setDrawing(null) }

  return {
    tool, marks, hover, drawing, noting, choose,
    clear: () => setMarks([]),
    leave: () => setHover(null),
    note: (text: string) => { if (text && noting) add({ kind: 'note', box: [...noting.at, 0, 0], note: text, element: noting.element }); setNoting(null) },
    down: (at: Point) => { if (tool === 'pen' || tool === 'box') setDrawing({ from: at, to: at, path: [at] }) },
    move: (at: Point) => {
      if (drawing) return setDrawing({ ...drawing, to: at, path: [...drawing.path, at] })
      if ((tool !== 'pick' && tool !== 'note') || Date.now() - looked.current < 120) return
      looked.current = Date.now()
      void live.describe(...at).then((d) => setHover(d?.box ?? null))
    },
    up: async (at: Point) => {
      if (tool === 'note') { const element = await live.describe(...at); setNoting({ at: onPage(at), element }) }
      if (tool === 'pick') { const d = await live.describe(...at); if (d) add({ kind: 'pick', box: [...onPage([d.box[0], d.box[1]]), d.box[2], d.box[3]], element: d }) }
      if (!drawing || (tool !== 'pen' && tool !== 'box')) return
      const xs = [...drawing.path.map((p) => p[0]), drawing.to[0]], ys = [...drawing.path.map((p) => p[1]), drawing.to[1]]
      const [x, y] = [Math.min(...xs), Math.min(...ys)], [w, h] = [Math.max(...xs) - x, Math.max(...ys) - y]
      setDrawing(null)
      if (w < 4 && h < 4) return
      const element = await live.describe(x, y, w, h)
      add({ kind: tool, box: [...onPage([x, y]), w, h], path: tool === 'pen' ? drawing.path.map(onPage) : undefined, element })
    },
  }
}

/** The marks, drawn over the page where they are on it. */
export function MarksDrawn({ live, marks: m }: { live: Live; marks: Marks }) {
  const { scroll } = live
  const wide = live.meta.current?.deviceWidth ?? 1280, high = live.meta.current?.deviceHeight ?? 800
  const line = (path: Point[], [x, y]: Point) => path.map(([px, py]) => `${px - x},${py - y}`).join(' ')
  return (
    <>
      <svg className="br-marks" viewBox={`0 0 ${wide} ${high}`} preserveAspectRatio="none" aria-hidden="true">
        {m.hover && <rect className="br-marks__hover" x={m.hover[0]} y={m.hover[1]} width={m.hover[2]} height={m.hover[3]} />}
        {m.marks.map((k) => {
          const x = k.box[0] - scroll[0], y = k.box[1] - scroll[1], note = k.kind === 'note'
          const [bx, by] = note ? [x + 12, y - 12] : [x, y]
          return (
            <g key={k.n} className="br-marks__mark" data-kind={k.kind}>
              {k.path ? <polyline points={line(k.path, scroll)} /> : note ? <circle cx={x} cy={y} r={6} /> : <rect x={x} y={y} width={k.box[2]} height={k.box[3]} rx={3} />}
              <circle cx={bx} cy={by} r={10} />
              <text x={bx} y={by + 4}>{k.n}</text>
            </g>
          )
        })}
        {m.drawing && (m.tool === 'pen' ? <polyline className="br-marks__drawing" points={line(m.drawing.path, [0, 0])} />
          : <rect className="br-marks__drawing" x={Math.min(m.drawing.from[0], m.drawing.to[0])} y={Math.min(m.drawing.from[1], m.drawing.to[1])} width={Math.abs(m.drawing.to[0] - m.drawing.from[0])} height={Math.abs(m.drawing.to[1] - m.drawing.from[1])} />)}
      </svg>
      {m.noting && (
        <form className="br-marks__noting" style={{ left: `${((m.noting.at[0] - scroll[0]) / wide) * 100}%`, top: `${((m.noting.at[1] - scroll[1]) / high) * 100}%` }}
          onSubmit={(e) => { e.preventDefault(); m.note(String(new FormData(e.currentTarget).get('note') ?? '').trim()) }}>
          <input name="note" className="d-input" autoFocus placeholder="A note" aria-label="A note" onKeyDown={(e) => { if (e.key === 'Escape') { e.preventDefault(); m.note('') } }} />
        </form>
      )}
    </>
  )
}

export function MarksTools({ live, marks: m }: { live: Live; marks: Marks }) {
  const n = m.marks.length
  const put = () => { insert(live.owner, asText(m.marks, live.tab)); toast(`${plural(n, 'mark')} in the message box.`) }
  return (
    <div className="br-marks__tools" role="toolbar" aria-label="Marks">
      {TOOLS.map((t) => (
        <Tip key={t.tool} label={t.label}><button type="button" className="br-marks__tool" aria-pressed={m.tool === t.tool} aria-label={t.label} onClick={() => m.choose(t.tool)}><Icon icon={t.icon} size="sm" /></button></Tip>
      ))}
      {n > 0 && <>
        <span className="br-marks__sep" />
        <Tip label="Into the message box, as words"><button type="button" className="br-marks__tool br-marks__tool--send" aria-label="Put the marks into the message box" onClick={put}><Icon icon={MessageSquarePlus} size="sm" /><span>{n}</span></button></Tip>
        <Tip label="Clear the marks"><button type="button" className="br-marks__tool" aria-label="Clear the marks" onClick={m.clear}><Icon icon={Trash2} size="sm" /></button></Tip>
      </>}
    </div>
  )
}
