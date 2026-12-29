/* A PDF, drawn page by page with pdf.js (Mozilla, Apache-2.0): many browsers a window can be in have no PDF
   viewer of their own, and offer the file as a download instead. pdf.js is loaded only when a PDF is opened.
   Only its drawing library is used, which runs nothing a PDF carries; its viewer, which can, is not. Each page has its
   room from the start and is drawn when it comes near, so a book of a thousand pages opens as fast as a letter; its words lie
   over it, to be chosen and copied. */
import { useEffect, useRef, useState } from 'react'
import type { PDFDocumentProxy } from 'pdfjs-dist'
import { Glyph, Signal } from '@/ui'
import { STEPS, Zoom } from './zoom'

export function PdfPages({ url, name, onPages }: { url: string; name: string; onPages?: (n: number) => void }) {
  const box = useRef<HTMLDivElement>(null)
  const holder = useRef<HTMLDivElement>(null)
  const [doc, setDoc] = useState<PDFDocumentProxy | null>(null)
  const [error, setError] = useState<string | null>(null)
  /** How large, of a page as wide as the window; and the page in view. */
  const [zoom, setZoom] = useState(1)
  const [page, setPage] = useState(1)
  const [wide, setWide] = useState(0)
  const told = useRef(onPages)
  told.current = onPages

  useEffect(() => {
    let alive = true
    let task: { destroy: () => Promise<void> } | null = null
    setDoc(null)
    setError(null)
    void (async () => {
      try {
        const [pdfjs, worker] = await Promise.all([import('pdfjs-dist'), import('pdfjs-dist/build/pdf.worker.min.mjs?url')])
        pdfjs.GlobalWorkerOptions.workerSrc = worker.default
        const loading = pdfjs.getDocument({ url, enableXfa: false })
        task = loading
        const got = await loading.promise
        if (!alive) return
        setDoc(got)
        told.current?.(got.numPages)
      } catch (e) {
        if (alive) setError((e as Error).message)
      }
    })()
    return () => { alive = false; void task?.destroy() }
  }, [url])

  // The room there is for a page. Told a moment after the last change, so that dragging a window's edge draws nothing on the way.
  useEffect(() => {
    const el = box.current
    if (!el) return
    let timer = 0
    const look = () => { if (el.clientWidth) setWide(Math.max(280, Math.min(el.clientWidth - 32, 960))) }
    look()
    const seen = new ResizeObserver(() => { window.clearTimeout(timer); timer = window.setTimeout(look, 150) })
    seen.observe(el)
    return () => { window.clearTimeout(timer); seen.disconnect() }
  }, [])

  useEffect(() => {
    const into = holder.current, around = box.current
    if (!doc || !into || !around || !wide) return
    let alive = true
    const width = Math.floor(wide * zoom), dots = window.devicePixelRatio || 1
    // Where the reader was, as a part of the whole, so that a page made larger stays in view.
    const was = around.scrollHeight > around.clientHeight ? around.scrollTop / around.scrollHeight : 0
    into.replaceChildren()
    const papers: HTMLElement[] = []
    const draw = async (paper: HTMLElement, n: number) => {
      const [pdfjs, one] = await Promise.all([import('pdfjs-dist'), doc.getPage(n)])
      if (!alive) return
      const scale = width / one.getViewport({ scale: 1 }).width, viewport = one.getViewport({ scale })
      paper.style.height = `${Math.floor(viewport.height)}px`
      const canvas = document.createElement('canvas'), sharp = one.getViewport({ scale: scale * dots })
      canvas.width = Math.floor(sharp.width)
      canvas.height = Math.floor(sharp.height)
      canvas.setAttribute('aria-hidden', 'true')
      const words = document.createElement('div')
      words.className = 'files__pdf-words'
      paper.style.setProperty('--total-scale-factor', String(scale))
      paper.replaceChildren(canvas, words)
      await one.render({ canvas, viewport: sharp }).promise
      if (alive) await new pdfjs.TextLayer({ textContentSource: one.streamTextContent(), container: words, viewport } as unknown as ConstructorParameters<typeof pdfjs.TextLayer>[0]).render()
    }
    const near = new IntersectionObserver((all) => {
      for (const e of all) {
        const paper = e.target as HTMLElement
        // One that went far away gives its picture back: a long PDF never holds more than a few pages.
        if (e.isIntersecting && !paper.dataset.drawn) { paper.dataset.drawn = 'yes'; void draw(paper, Number(paper.dataset.page)).catch(() => { delete paper.dataset.drawn }) }
        else if (!e.isIntersecting && paper.dataset.drawn) { delete paper.dataset.drawn; paper.replaceChildren() }
      }
    }, { root: around, rootMargin: '1200px' })
    void doc.getPage(1).then((first) => {
      if (!alive) return
      const v = first.getViewport({ scale: 1 }), height = Math.floor(width * (v.height / v.width))
      for (let n = 1; n <= doc.numPages; n++) {
        const paper = document.createElement('div')
        paper.className = 'files__paper'
        paper.dataset.page = String(n)
        paper.style.width = `${width}px`
        paper.style.height = `${height}px`
        paper.setAttribute('role', 'region')
        paper.setAttribute('aria-label', `${name}, page ${n} of ${doc.numPages}`)
        papers.push(paper)
      }
      into.append(...papers)
      if (was) around.scrollTop = was * around.scrollHeight
      for (const p of papers) near.observe(p)
    }, (e: Error) => { if (alive) setError(e.message) })
    const scrolled = () => {
      const middle = around.scrollTop + around.clientHeight / 3
      const at = papers.findLastIndex((p) => p.offsetTop - into.offsetTop <= middle)
      setPage(Math.max(1, at + 1))
    }
    around.addEventListener('scroll', scrolled, { passive: true })
    return () => { alive = false; near.disconnect(); around.removeEventListener('scroll', scrolled) }
  }, [doc, wide, zoom, name])

  const step = (way: 1 | -1) => setZoom((z) => (way > 0 ? STEPS.find((s) => s > z + 0.01) : STEPS.findLast((s) => s < z - 0.01)) ?? z)
  return (
    <div className="files__stage">
      <div ref={box} className="files__preview files__pdf" tabIndex={0} aria-label={`${name}, its pages`}>
        {error && <Signal level="caution">The PDF could not be shown: {error}</Signal>}
        {!doc && !error && <p className="app-empty"><Glyph name="task-running" busy /> Opening the PDF…</p>}
        <div ref={holder} className="files__pages" />
      </div>
      {doc && <Zoom at={zoom} onStep={step} onWhole={() => setZoom(1)} whole="As wide as the window" note={doc.numPages > 1 ? `Page ${page} of ${doc.numPages}` : undefined} />}
    </div>
  )
}
