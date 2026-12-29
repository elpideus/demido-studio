/* A chart written in Mermaid, drawn (DECISIONS L34): the core's picture, its text one press away, larger in a view of
   its own that can be moved and zoomed, saved as a file. It is shown as a picture (`<img>`), so nothing in it can run,
   load anything, or touch the page around it. Where there is no core, and when it cannot be drawn, its text is shown. */
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { Check, ChartNetwork, Code as CodeIcon, Copy, Ellipsis, ImageDown, Maximize2, Minus, PenLine, Plus, Scan } from 'lucide-react'
import { Button, ContextMenu, Dialog, Icon, Menu, Tip, type MenuEntry } from '@/ui'
import { drawChart, saveAsPng, saveAsSvg, useChartLook, watchChartLook, type Chart as Drawn, type ChartLook } from '@/data/charts'
import { toast } from '@/data/toasts'
import { writeClipboard } from './clipboard'

const KINDS: Record<string, string> = {
  graph: 'Flowchart', flowchart: 'Flowchart', sequenceDiagram: 'Sequence diagram', classDiagram: 'Class diagram', stateDiagram: 'State diagram', 'stateDiagram-v2': 'State diagram', erDiagram: 'Entity diagram',
  pie: 'Pie chart', gantt: 'Plan', mindmap: 'Mind map', timeline: 'Timeline', xychart: 'Chart', 'xychart-beta': 'Chart', journey: 'Journey', gitGraph: 'Git graph', quadrantChart: 'Quadrant chart',
}
const kindOf = (kind: string) => KINDS[kind] ?? 'Chart'

/** The picture's address, for as long as it is shown. */
function usePicture(svg: string | undefined) {
  const [url, setUrl] = useState<string | null>(null)
  useEffect(() => {
    if (!svg) { setUrl(null); return }
    const made = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }))
    setUrl(made)
    return () => URL.revokeObjectURL(made)
  }, [svg])
  return url
}

/** A chart by its text. `code`: its text as a block of code, shown until it is drawn and where it cannot be. `onWrite`:
    where it can be written in place (a note), goes into its text; a double press then does that. */
export function Chart({ source, code, onWrite }: { source: string; code?: ReactNode; onWrite?: () => void }) {
  useEffect(watchChartLook, [])
  const look = useChartLook((s) => s.look)
  const [chart, setChart] = useState<{ source: string; drawn: Drawn; look: ChartLook } | null>(null)
  const [problem, setProblem] = useState<{ source: string; why: string } | null>(null)
  const [asText, setAsText] = useState(false)
  const [large, setLarge] = useState(false)
  const [copied, setCopied] = useState(false)
  useEffect(() => {
    if (!look || !source.trim()) return
    let wanted = true
    drawChart(source, look).then((drawn) => { if (wanted) { setChart({ source, drawn, look }); setProblem(null) } }, (e: Error) => { if (wanted) setProblem({ source, why: e.message }) })
    return () => { wanted = false }
  }, [source, look])
  // While a chart is being edited, the last one that could be drawn stays until the next can.
  const url = usePicture(chart?.drawn.svg)
  const failed = problem?.source === source ? problem.why : null
  const text = code ?? <pre className="d-code"><code>{source}</code></pre>
  if (!chart || !url || (failed && chart.source !== source)) {
    // A core that cannot be reached is no fault of the chart's: its text says enough.
    return failed && /chart/i.test(failed) ? <div className="chart__failed">{text}<p className="chart__why">{failed}</p></div> : <>{text}</>
  }
  const { drawn } = chart
  const kind = kindOf(drawn.kind)
  const copy = () => writeClipboard(source).then(() => { setCopied(true); setTimeout(() => setCopied(false), 1400) }, () => toast('Not copied.', undefined, 'task-failed'))
  const png = () => saveAsPng(drawn, chart.look).catch((e: Error) => toast(`Not saved. ${e.message}`, undefined, 'task-failed'))
  const items: MenuEntry[] = [
    ...(onWrite ? [{ label: 'Write in it', lead: <Icon icon={PenLine} size="sm" />, onSelect: onWrite }] : []),
    { label: 'Look at it larger', lead: <Icon icon={Maximize2} size="sm" />, onSelect: () => setLarge(true) },
    { label: asText ? 'Show it drawn' : 'Show its text', lead: <Icon icon={asText ? ChartNetwork : CodeIcon} size="sm" />, onSelect: () => setAsText(!asText) },
    { label: 'Copy its text', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copy() },
    { kind: 'sep' },
    { label: 'Save as a picture (PNG)', lead: <Icon icon={ImageDown} size="sm" />, onSelect: () => void png() },
    { label: 'Save as a drawing (SVG)', lead: <Icon icon={ImageDown} size="sm" />, onSelect: () => saveAsSvg(drawn, chart.look) },
  ]
  return (
    <ContextMenu items={items}>
      <figure className="chart">
        <figcaption>
          <span>{drawn.title ? `${kind}: ${drawn.title}` : kind}</span>
          {drawn.mended.length > 0 && <Tip label={`Not as it was written: ${drawn.mended.join('; ')}. Its words are the same.`}><span className="d-badge d-badge--outline" tabIndex={0}>Mended</span></Tip>}
          <span className="app-spacer" />
          <Tip label={asText ? 'Show it drawn' : 'Show its text'}><Button variant="ghost" size="sm" iconOnly aria-label="Its text" pressed={asText} onClick={() => setAsText(!asText)}><Icon icon={CodeIcon} size="sm" /></Button></Tip>
          {asText
            ? <Tip label="Copy"><Button variant="ghost" size="sm" iconOnly aria-label="Copy its text" onClick={() => void copy()}><Icon icon={copied ? Check : Copy} size="sm" /></Button></Tip>
            : <Tip label="Larger"><Button variant="ghost" size="sm" iconOnly aria-label="Look at it larger" onClick={() => setLarge(true)}><Icon icon={Maximize2} size="sm" /></Button></Tip>}
          <Menu align="end" trigger={<Button variant="ghost" size="sm" iconOnly aria-label="More for this chart"><Icon icon={Ellipsis} size="sm" /></Button>} items={items} />
        </figcaption>
        {asText ? <pre className="d-code"><code>{source}</code></pre> : (
          <div className="chart__view" tabIndex={0} role="group" aria-label={`${kind}${drawn.title ? `, ${drawn.title}` : ''}`}>
            {/* As wide as there is room for, down to where its words can still be read; then it is scrolled. */}
            <img src={url} width={Math.ceil(drawn.width)} height={Math.ceil(drawn.height)} style={{ minWidth: `${Math.min(drawn.width, Math.max(240, drawn.width * 0.55))}px` }} alt={`${kind}${drawn.title ? `: ${drawn.title}` : ''}. Its text: ${source.replace(/\s+/g, ' ').slice(0, 400)}`}
              draggable={false} onDoubleClick={onWrite ?? (() => setLarge(true))} />
          </div>
        )}
        {failed && <p className="chart__why">{failed} The last one that could be is shown.</p>}
        {large && <Large chart={drawn} url={url} title={drawn.title ?? kind} onClose={() => setLarge(false)} actions={<><Button onClick={() => saveAsSvg(drawn, chart.look)}>Save as SVG</Button><Button onClick={() => void png()}>Save as PNG</Button></>} />}
      </figure>
    </ContextMenu>
  )
}

/** A chart in a view of its own: the wheel and the buttons make it larger or smaller, dragging moves it. */
function Large({ chart, url, title, actions, onClose }: { chart: Drawn; url: string; title: string; actions: ReactNode; onClose: () => void }) {
  // As state, not a ref: a dialog's contents are put on the page a moment after this is first drawn.
  const [el, setEl] = useState<HTMLDivElement | null>(null)
  // `null`: as large as fits.
  const [zoom, setZoom] = useState<number | null>(null)
  const [room, setRoom] = useState<{ w: number; h: number } | null>(null)
  const held = useRef<{ x: number; y: number; left: number; top: number } | null>(null)
  // Where the pointer was over the chart when it was zoomed, to keep that place under it.
  const about = useRef<{ x: number; y: number; px: number; py: number } | null>(null)
  useEffect(() => {
    if (!el) return
    const seen = new ResizeObserver(() => setRoom({ w: el.clientWidth, h: el.clientHeight }))
    seen.observe(el)
    return () => seen.disconnect()
  }, [el])
  const fit = useMemo(() => (room ? Math.min(2, (room.w - 32) / chart.width, (room.h - 32) / chart.height) : 1), [room, chart])
  const now = zoom ?? fit
  const to = (next: number, at?: { x: number; y: number }) => {
    if (!el) return
    const box = el.getBoundingClientRect()
    const px = at ? at.x - box.left : box.width / 2, py = at ? at.y - box.top : box.height / 2
    about.current = { x: (el.scrollLeft + px) / now, y: (el.scrollTop + py) / now, px, py }
    setZoom(Math.min(8, Math.max(0.1, next)))
  }
  useEffect(() => {
    const a = about.current
    if (el && a) { el.scrollLeft = a.x * now - a.px; el.scrollTop = a.y * now - a.py; about.current = null }
  }, [el, now])
  // The wheel zooms; React's own listener could not keep the page from scrolling under it.
  const toNow = useRef(to)
  toNow.current = to
  const scale = useRef(now)
  scale.current = now
  useEffect(() => {
    if (!el) return
    const wheel = (e: WheelEvent) => { e.preventDefault(); toNow.current(scale.current * Math.exp(-e.deltaY * (e.deltaMode === 1 ? 0.05 : 0.0015)), { x: e.clientX, y: e.clientY }) }
    el.addEventListener('wheel', wheel, { passive: false })
    return () => el.removeEventListener('wheel', wheel)
  }, [el])
  return (
    <Dialog full open onOpenChange={(o) => !o && onClose()} title={title} actions={<>{actions}<Button variant="primary" onClick={onClose}>Close</Button></>}>
      <div className="chart__large" ref={setEl} tabIndex={0} aria-label="The chart. Plus and minus change its size, the arrows move it."
        onKeyDown={(e) => { if (e.key === '+' || e.key === '=') to(now * 1.25); else if (e.key === '-') to(now / 1.25); else if (e.key === '0') setZoom(null) }}
        onPointerDown={(e) => { const at = e.currentTarget; if (e.button !== 0 || e.pointerType === 'touch') return; at.setPointerCapture(e.pointerId); held.current = { x: e.clientX, y: e.clientY, left: at.scrollLeft, top: at.scrollTop } }}
        onPointerMove={(e) => { const h = held.current; if (h) { e.currentTarget.scrollLeft = h.left - (e.clientX - h.x); e.currentTarget.scrollTop = h.top - (e.clientY - h.y) } }}
        onPointerUp={() => { held.current = null }} onPointerCancel={() => { held.current = null }}>
        <img src={url} alt={title} draggable={false} style={{ width: `${chart.width * now}px`, height: `${chart.height * now}px` }} />
      </div>
      <div className="chart__zoom" role="group" aria-label="Its size">
        <Tip label="Smaller"><Button variant="ghost" size="sm" iconOnly aria-label="Smaller" onClick={() => to(now / 1.25)}><Icon icon={Minus} size="sm" /></Button></Tip>
        <span className="chart__percent" aria-live="polite">{Math.round(now * 100)}%</span>
        <Tip label="Larger"><Button variant="ghost" size="sm" iconOnly aria-label="Larger" onClick={() => to(now * 1.25)}><Icon icon={Plus} size="sm" /></Button></Tip>
        <Tip label="Fit it in"><Button variant="ghost" size="sm" iconOnly aria-label="Fit it in" onClick={() => setZoom(null)}><Icon icon={Scan} size="sm" /></Button></Tip>
      </div>
    </Dialog>
  )
}
