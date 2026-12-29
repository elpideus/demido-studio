/* A vault's graph (DECISIONS I9, research note 46): its notes and the links between them, drawn on a canvas and laid
   out by forces (force-graph, MIT), from the core's index. The whole vault, or around one note (one or two links
   away); the files notes link to, the notes linked to that are not there yet, and the tags, each shown when asked.
   A note pressed opens; the one hovered shows its links and its neighbours, the rest fades. Loaded when first shown. */
import { useEffect, useMemo, useRef, useState } from 'react'
import ForceGraph from 'force-graph'
import { forceX, forceY } from 'd3-force'
import { useFolderTick } from '@/data/session-files'
import { vaultGraph, type GraphEdge, type GraphNode } from '@/data/places'
import { Network } from 'lucide-react'
import { Empty, Signal, Skeleton } from '@/ui'

interface Drawn { id: string; title: string; kind: 'note' | 'file' | 'missing' | 'tag'; degree: number; x?: number; y?: number }
interface Joined { source: string | Drawn; target: string | Drawn }

const idOf = (end: string | Drawn) => (typeof end === 'string' ? end : end.id)

/** The graph's colours, from Demido's own tokens as the theme in use gives them. */
function colours(el: HTMLElement) {
  const css = getComputedStyle(el)
  const v = (name: string, or: string) => css.getPropertyValue(name).trim() || or
  let on: HTMLElement | null = el
  while (on && /^(transparent|rgba\(.*, 0\))$/.test(getComputedStyle(on).backgroundColor)) on = on.parentElement
  return {
    under: on ? getComputedStyle(on).backgroundColor : '#fff',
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

export type HowFar = '1' | '2' | 'all'
export interface GraphShown { far: HowFar; files: boolean; missing: boolean; tags: boolean }

/** `small`: in the details, around the note that is open. `onCount`: how much of it there is. */
/** How large a note is drawn: by its links, never by much. */
const DOT = 2.75
const dot = (n: { degree: number }) => DOT * Math.sqrt(1 + Math.sqrt(n.degree))

export default function GraphView({ placeId, focus, shows, small, onOpen, onCount }: { placeId: string; focus: string | null; shows: GraphShown; small?: boolean; onOpen: (path: string, newWindow: boolean) => void; onCount?: (notes: number, links: number) => void }) {
  const holder = useRef<HTMLDivElement>(null)
  const graph = useRef<ForceGraph<Drawn, Joined> | null>(null)
  const tick = useFolderTick(`place:${placeId}`)
  const [data, setData] = useState<{ nodes: GraphNode[]; links: GraphEdge[] } | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const { far: depth, files, missing, tags: tagsShown } = shows
  const told = useRef({ onOpen, onCount })
  told.current = { onOpen, onCount }
  // Its colours are the theme's, also when that changes while it is shown.
  const [theme, setTheme] = useState('')
  useEffect(() => {
    const seen = new MutationObserver(() => setTheme(`${document.documentElement.dataset.theme}${document.documentElement.getAttribute('style')?.length}`))
    seen.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'style', 'class'] })
    return () => seen.disconnect()
  }, [])
  const hovered = useRef<string | null>(null)
  useEffect(() => {
    let alive = true
    // Read again a moment after the vault changes: a program writing many notes is one new graph.
    const later = window.setTimeout(() => { vaultGraph(placeId).then((g) => { if (alive) { setData(g); setProblem(null) } }, (e: Error) => { if (alive) setProblem(e.message) }) }, data ? 600 : 0)
    return () => { alive = false; window.clearTimeout(later) }
  }, [placeId, tick])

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
  useEffect(() => { if (shown) told.current.onCount?.(shown.nodes.length, shown.links.length) }, [shown])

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
      g.backgroundColor('rgba(0,0,0,0)').nodeRelSize(DOT).cooldownTicks(300).warmupTicks(30).linkWidth(1).maxZoom(small ? 2 : 3).minZoom(0.05)
      // A gentle pull to the middle: notes linked to nothing else stay near the rest, not pushed off the edge.
      g.d3Force('x', forceX(0).strength(0.06) as never).d3Force('y', forceY(0).strength(0.06) as never)
      // Room for a name under each.
      ;(g.d3Force('charge') as unknown as { strength: (n: number) => void } | undefined)?.strength(-70)
      ;(g.d3Force('link') as unknown as { distance: (n: number) => void } | undefined)?.distance(38)
      let fitted = false
      g.onEngineStop(() => { if (!fitted) { fitted = true; g!.zoomToFit(400, small ? 24 : 40) } })
    }
    g.nodeVal((n) => 1 + Math.sqrt(n.degree))
      .nodeLabel((n) => (n.kind === 'missing' ? `${n.title}: not there yet` : n.title))
      .linkColor((l) => (hovered.current && (idOf(l.source) === hovered.current || idOf(l.target) === hovered.current) ? c.linkLit : c.link))
      .nodeCanvasObject((n, ctx, scale) => {
        const r = dot(n)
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
        ctx.globalAlpha = 1
      })
      .nodePointerAreaPaint((n, colour, ctx) => {
        ctx.fillStyle = colour
        ctx.beginPath()
        ctx.arc(n.x ?? 0, n.y ?? 0, dot(n) + 2, 0, 2 * Math.PI)
        ctx.fill()
      })
      // The names, over everything drawn: the note in front and the one pointed at first, then those with the most links; one
      // that would lie on another waits until there is room (nearer by).
      .onRenderFramePost((ctx, scale) => {
        const size = Math.max(10 / scale, 2.5), gap = 2 / scale, taken: [number, number, number, number][] = []
        ctx.font = `${size}px ${c.font}`
        ctx.textAlign = 'center'
        ctx.textBaseline = 'top'
        ctx.fillStyle = c.text
        ctx.strokeStyle = c.under
        ctx.lineWidth = 3 / scale
        ctx.lineJoin = 'round'
        const first = (n: Drawn) => (n.id === hovered.current ? 2 : n.id === focus ? 1 : 0)
        for (const n of [...shown.nodes].sort((a, b) => first(b) - first(a) || b.degree - a.degree)) {
          if (scale <= (small ? 0.9 : 0.8) && !first(n) && !(hovered.current && lit(n.id))) continue
          const words = n.title.length > 32 ? `${n.title.slice(0, 31)}…` : n.title
          const w = ctx.measureText(words).width / 2 + gap, x = n.x ?? 0, y = (n.y ?? 0) + dot(n) + gap
          if (!first(n) && taken.some(([l, t, r, b]) => x - w < r && x + w > l && y < b && y + size + gap > t)) continue
          taken.push([x - w, y, x + w, y + size + gap])
          ctx.globalAlpha = lit(n.id) ? 1 : 0.2
          ctx.strokeText(words, x, y)
          ctx.fillText(words, x, y)
        }
        ctx.globalAlpha = 1
      })
      .onNodeHover((n) => { hovered.current = n?.id ?? null; el.style.cursor = n ? 'pointer' : '' })
      .onNodeClick((n, e) => { if (n.kind === 'note' || n.kind === 'file') told.current.onOpen(n.id, e.ctrlKey || e.metaKey) })
      .graphData({ nodes: shown.nodes, links: shown.links })
    g.width(el.clientWidth).height(el.clientHeight)
    const sized = new ResizeObserver(() => g!.width(el.clientWidth).height(el.clientHeight))
    sized.observe(el)
    // Fitted once the forces have laid it out, whatever was shown before.
    const fit = window.setTimeout(() => g!.zoomToFit(400, small ? 24 : 48), 900)
    return () => { sized.disconnect(); window.clearTimeout(fit) }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shown, focus, theme])
  useEffect(() => () => { graph.current?._destructor(); graph.current = null }, [])

  return (
    <div className="vault__graph" data-small={small ? '' : undefined}>
      {problem ? <div className="files__said"><Signal level="caution">The graph could not be drawn. {problem}</Signal></div> : !data ? <Skeleton rows={small ? 3 : 6} /> : shown && !shown.nodes.length ? (small ? <p className="vault__none">Nothing to draw yet.</p> : <div><Empty icon={Network} title="Nothing to draw yet" text="Write [[ and the name of another note in a note. The two are joined here." /></div>) : null}
      <div ref={holder} className="vault__canvas" aria-hidden="true" />
    </div>
  )
}
