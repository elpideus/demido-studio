/* Charts written in Mermaid, drawn by the core (DECISIONS L34): the window sends the chart and its theme's colours and
   gets a picture, which runs nothing and loads nothing. Kept while the window is open, so that a conversation read
   again, or a chart scrolled back to, is not drawn again. */
import { create } from 'zustand'
import { coreSend } from './core'

export interface ChartLook { dark: boolean; ground: string; fill: string; edge: string; line: string; text: string; quiet: string }
/** `mended`: what was put right before it could be drawn, in words. Empty: drawn as it was written. */
export interface Chart { svg: string; width: number; height: number; kind: string; title: string | null; mended: string[] }

const doc = () => document.documentElement

/** Colours of the window as plain `#rrggbb`: each laid over the ground it is seen on, since a token may be see-through. */
export function plainColours() {
  const style = getComputedStyle(doc())
  const canvas = document.createElement('canvas')
  canvas.width = canvas.height = 1
  const pen = canvas.getContext('2d', { willReadFrequently: true })!
  return (token: string, under?: string) => {
    for (const colour of [under, style.getPropertyValue(token).trim()]) if (colour) { pen.fillStyle = colour; pen.fillRect(0, 0, 1, 1) }
    return `#${[...pen.getImageData(0, 0, 1, 1).data].slice(0, 3).map((v) => v.toString(16).padStart(2, '0')).join('')}`
  }
}

function read(): ChartLook {
  const flat = plainColours()
  const chosen = doc().dataset.theme
  const ground = flat('--d-color-bg-surface')
  return {
    dark: chosen === 'dark' || chosen === 'light' ? chosen === 'dark' : !matchMedia('(prefers-color-scheme: light)').matches,
    ground,
    fill: flat('--d-color-fill-control', ground),
    edge: flat('--d-color-border-strong', ground),
    line: flat('--d-color-text-tertiary', ground),
    text: flat('--d-color-text-primary', ground),
    quiet: flat('--d-color-text-secondary', ground),
  }
}

/** The colours charts are drawn in now. `null` until the first chart asks. */
export const useChartLook = create<{ look: ChartLook | null }>(() => ({ look: null }))

let watching = false
/** Reads the colours, and again whenever the theme, the accent or the system's light or dark changes. */
export function watchChartLook() {
  if (watching) return
  watching = true
  let soon = 0
  const again = () => {
    cancelAnimationFrame(soon)
    soon = requestAnimationFrame(() => {
      const look = read()
      if (JSON.stringify(look) !== JSON.stringify(useChartLook.getState().look)) useChartLook.setState({ look })
    })
  }
  useChartLook.setState({ look: read() })
  const seen = new MutationObserver(again)
  seen.observe(doc(), { attributes: true, attributeFilter: ['data-theme', 'class'] })
  // A theme is a style sheet put in the page's head.
  seen.observe(document.head, { childList: true, characterData: true, subtree: true })
  matchMedia('(prefers-color-scheme: light)').addEventListener('change', again)
}

const KEPT = 80
const drawn = new Map<string, Promise<Chart>>()

/** A chart, drawn. Rejects with the core's words when it cannot be. */
export function drawChart(source: string, look: ChartLook): Promise<Chart> {
  const key = `${JSON.stringify(look)}\n${source}`
  const known = drawn.get(key)
  if (known) { drawn.delete(key); drawn.set(key, known); return known }
  const chart = coreSend<Chart>('POST', '/charts', { source, look })
  drawn.set(key, chart)
  // A refusal is the chart's, and stays; the core being away is not.
  chart.catch((e: Error & { code?: string }) => { if (!/chart/i.test(e.message)) drawn.delete(key) })
  if (drawn.size > KEPT) drawn.delete(drawn.keys().next().value!)
  return chart
}

const save = (blob: Blob, name: string) => {
  const a = document.createElement('a')
  a.href = URL.createObjectURL(blob)
  a.download = name
  a.click()
  setTimeout(() => URL.revokeObjectURL(a.href), 10_000)
}
const nameOf = (chart: Chart) => (chart.title ?? chart.kind).replace(/[^\p{L}\p{N} _-]+/gu, '').trim().slice(0, 60) || 'chart'

/** The picture on its ground: light words on nothing could not be read on a white page. */
const onGround = (chart: Chart, look: ChartLook) => chart.svg.replace('<svg ', `<svg style="background:${look.ground}" `)

export const saveAsSvg = (chart: Chart, look: ChartLook) => save(new Blob([onGround(chart, look)], { type: 'image/svg+xml' }), `${nameOf(chart)}.svg`)

/** As a picture of dots, twice its size, so that it stays sharp. */
export async function saveAsPng(chart: Chart, look: ChartLook) {
  const url = URL.createObjectURL(new Blob([chart.svg], { type: 'image/svg+xml' }))
  try {
    const img = new Image()
    img.src = url
    await img.decode()
    // At most what every browser can hold in one canvas.
    const scale = Math.min(2, 8000 / Math.max(chart.width, chart.height))
    const canvas = document.createElement('canvas')
    canvas.width = Math.ceil(chart.width * scale)
    canvas.height = Math.ceil(chart.height * scale)
    const pen = canvas.getContext('2d')!
    pen.fillStyle = look.ground
    pen.fillRect(0, 0, canvas.width, canvas.height)
    pen.drawImage(img, 0, 0, canvas.width, canvas.height)
    const blob = await new Promise<Blob | null>((done) => canvas.toBlob(done, 'image/png'))
    if (!blob) throw new Error('The browser did not make the picture.')
    save(blob, `${nameOf(chart)}.png`)
  } finally {
    URL.revokeObjectURL(url)
  }
}
