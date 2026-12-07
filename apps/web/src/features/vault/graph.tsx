/* A vault's graph (DECISIONS I9, research note 46): its notes and the links between them, drawn on a canvas and laid
   out by forces (force-graph, MIT), from the core's index. The whole vault, or around one note (one or two links
   away); the files notes link to, the notes linked to that are not there yet, and the tags, each shown when asked.
   A note pressed opens; the one hovered shows its links and its neighbours, the rest fades. Loaded when first shown. */
import { useEffect, useMemo, useRef, useState } from 'react'
import ForceGraph from 'force-graph'
import { forceX, forceY } from 'd3-force'
import { useFolderTicks } from '@/data/session-files'
import { vaultGraph, type GraphEdge, type GraphNode } from '@/data/places'
import { Glyph, Segmented, Toggle } from '@/ui'

interface Drawn { id: string; title: string; kind: 'note' | 'file' | 'missing' | 'tag'; degree: number; x?: number; y?: number }
interface Joined { source: string | Drawn; target: string | Drawn }

const idOf = (end: string | Drawn) => (typeof end === 'string' ? end : end.id)

/** The graph's colours, from Demido's own tokens as the theme in use gives them. */
function colours(el: HTMLElement) {
  const css = getComputedStyle(el)
  const v = (name: string, or: string) => css.getPropertyValue(name).trim() || or
  return {
    note: v('--d-color-text-secondary', '#aaa'),
    current: v('--d-color-accent-base', '#68efaf'),
    file: v('--d-color-text-tertiary', '#777'),
    missing: v('--d-color-border-strong', '#555'),
    tag: v('--d-color-caution-base', '#e6b450'),
    link: v('--d-color-border-default', '#333'),
    linkLit: v('--d-color-text-secondary', '#aaa'),
    text: v('--d-color-text-primary', '#eee'),
    font: v('--d-font-family-sans', 'sans-serif'),
  }
}

export default function GraphView({ placeId, focus, onOpen }: { placeId: string; focus: string | null; onOpen: (path: string, newWindow: boolean) => void }) {
  const holder = useRef<HTMLDivElement>(null)
  const graph = useRef<ForceGraph<Drawn, Joined> | null>(null)
  const tick = useFolderTicks((s) => s.ticks[`place:${placeId}`] ?? 0)
  const [data, setData] = useState<{ nodes: GraphNode[]; links: GraphEdge[] } | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [depth, setDepth] = useState<'1' | '2' | 'all'>(focus ? '1' : 'all')
  const [files, setFiles] = useState(false)
  const [missing, setMissing] = useState(true)
  const [tagsShown, setTagsShown] = useState(false)
  const hovered = useRef<string | null>(null)
  useEffect(() => {
    let alive = true
    // Read again a moment after the vault changes: a program writing many notes is one new graph.
    const later = window.setTimeout(() => { vaultGraph(placeId).then((g) => { if (alive) { setData(g); setProblem(null) } }, (e: Error) => { if (alive) setProblem(e.message) }) }, data ? 600 : 0)
    return () => { alive = false; window.clearTimeout(later) }
  }, [placeId, tick])
  useEffect(() => { setDepth(focus ? '1' : 'all') }, [focus])

  const shown = useMemo(() => {
    if (!data) return null
    let nodes: Drawn[] = data.nodes.filter((n) => (files || n.kind !== 'file') && (missing || n.kind !== 'missing')).map((n) => ({ id: n.id, title: n.title, kind: n.kind, degree: n.degree }))
    let links: Joined[] = data.links.map((l) => ({ source: l.source, target: l.target }))
    if (tagsShown) {
      const tags = new Map<string, Drawn>()
      for (const n of data.nodes) for (const t of n.tags) {
        const id = `#${t.toLowerCase()}`
        if (!tags.has(id)) tags.set(id, { id, title: `#${t}`, kind: 'tag', degree: 0 })
        tags.get(id)!.degree += 1
        links.push({ source: n.id, target: id })
      }
      nodes = nodes.concat([...tags.values()])
    }
    const ids = new Set(nodes.map((n) => n.id))
    links = links.filter((l) => ids.has(idOf(l.source)) && ids.has(idOf(l.target)))
    // Around one note: what is within the links asked for, both ways.
    if (focus && depth !== 'all') {
      let near = new Set([focus])
      for (let step = 0; step < Number(depth); step++) {
        // One link further each step: from what was near before it, not from what it adds.
        const next = new Set(near)
        for (const l of links) {
          const [a, b] = [idOf(l.source), idOf(l.target)]
          if (near.has(a)) next.add(b)
          if (near.has(b)) next.add(a)
        }
        near = next
      }
      nodes = nodes.filter((n) => near.has(n.id))
      links = links.filter((l) => near.has(idOf(l.source)) && near.has(idOf(l.target)))
    }
    return { nodes, links }
  }, [data, files, missing, tagsShown, focus, depth])

  useEffect(() => {
    const el = holder.current
    if (!el || !shown) return
    const c = colours(el)
    const neighbours = new Map<string, Set<string>>()
    for (const l of shown.links) {
      const [a, b] = [idOf(l.source), idOf(l.target)]
      if (!neighbours.has(a)) neighbours.set(a, new Set())
      if (!neighbours.has(b)) neighbours.set(b, new Set())
      neighbours.get(a)!.add(b)
      neighbours.get(b)!.add(a)
    }
    const lit = (id: string) => !hovered.current || hovered.current === id || neighbours.get(hovered.current)?.has(id)
    let g = graph.current
    if (!g) {
      g = new ForceGraph<Drawn, Joined>(el)
      graph.current = g
      // Never nearer than names read at: a graph of two notes is not drawn the size of the window.
      g.backgroundColor('rgba(0,0,0,0)').nodeRelSize(4).cooldownTicks(300).warmupTicks(30).linkWidth(1).maxZoom(3).minZoom(0.05)
      // A gentle pull to the middle: notes linked to nothing else stay near the rest, not pushed off the edge.
      g.d3Force('x', forceX(0).strength(0.06) as never).d3Force('y', forceY(0).strength(0.06) as never)
      let fitted = false
      g.onEngineStop(() => { if (!fitted) { fitted = true; g!.zoomToFit(400, 40) } })
    }
    g.nodeVal((n) => 1 + Math.sqrt(n.degree))
      .nodeLabel((n) => (n.kind === 'missing' ? `${n.title}: not there yet` : n.title))
      .linkColor((l) => (hovered.current && (idOf(l.source) === hovered.current || idOf(l.target) === hovered.current) ? c.linkLit : c.link))
      .nodeCanvasObject((n, ctx, scale) => {
        const r = 4 * Math.sqrt(1 + Math.sqrt(n.degree))
        const on = lit(n.id)
        ctx.globalAlpha = on ? 1 : 0.15
        ctx.beginPath()
        ctx.arc(n.x ?? 0, n.y ?? 0, r, 0, 2 * Math.PI)
        const colour = n.id === focus ? c.current : n.kind === 'note' ? c.note : n.kind === 'file' ? c.file : n.kind === 'tag' ? c.tag : c.missing
        if (n.kind === 'missing') {
          ctx.strokeStyle = colour
          ctx.lineWidth = 1.5 / scale
          ctx.setLineDash([2 / scale, 2 / scale])
          ctx.stroke()
          ctx.setLineDash([])
        } else {
          ctx.fillStyle = colour
          ctx.fill()
        }
        // Names when near enough to read, and always for the note in front and the one hovered.
        if (scale > 1.4 || n.id === focus || n.id === hovered.current) {
          const size = Math.max(10 / scale, 3)
          ctx.font = `${size}px ${c.font}`
          ctx.textAlign = 'center'
          ctx.textBaseline = 'top'
          ctx.fillStyle = c.text
          ctx.fillText(n.title, n.x ?? 0, (n.y ?? 0) + r + 2 / scale)
        }
        ctx.globalAlpha = 1
      })
      .nodePointerAreaPaint((n, colour, ctx) => {
        ctx.fillStyle = colour
        ctx.beginPath()
        ctx.arc(n.x ?? 0, n.y ?? 0, 4 * Math.sqrt(1 + Math.sqrt(n.degree)) + 2, 0, 2 * Math.PI)
        ctx.fill()
      })
      .onNodeHover((n) => { hovered.current = n?.id ?? null; el.style.cursor = n ? 'pointer' : '' })
      .onNodeClick((n, e) => { if (n.kind === 'note' || n.kind === 'file') onOpen(n.id, e.ctrlKey || e.metaKey) })
      .graphData({ nodes: shown.nodes, links: shown.links })
    g.width(el.clientWidth).height(el.clientHeight)
    const sized = new ResizeObserver(() => g!.width(el.clientWidth).height(el.clientHeight))
    sized.observe(el)
    // Fitted once the forces have laid it out, whatever was shown before.
    const fit = window.setTimeout(() => g!.zoomToFit(400, 48), 900)
    return () => { sized.disconnect(); window.clearTimeout(fit) }
  }, [shown, focus, onOpen])
  useEffect(() => () => { graph.current?._destructor(); graph.current = null }, [])

  return (
    <section className="vault__graph" aria-label="Graph">
      <header className="files__bar vault__graph-bar">
        {focus && <Segmented label="How far" small value={depth} onChange={setDepth} options={[{ value: '1', label: 'Its links' }, { value: '2', label: 'Two away' }, { value: 'all', label: 'All' }]} />}
        <Toggle label="Files" checked={files} onChange={setFiles} />
        <Toggle label="Not there yet" checked={missing} onChange={setMissing} />
        <Toggle label="Tags" checked={tagsShown} onChange={setTagsShown} />
        <span className="app-spacer" />
        {shown && <span className="d-type-caption d-text-tertiary">{shown.nodes.length.toLocaleString()} · {shown.links.length.toLocaleString()} links</span>}
      </header>
      {problem ? <p className="app-empty">{problem}</p> : !data ? <p className="app-empty"><Glyph name="task-running" busy /> Reading the vault…</p> : null}
      <div ref={holder} className="vault__canvas" aria-hidden="true" />
    </section>
  )
}
