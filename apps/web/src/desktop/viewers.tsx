/* Pictures, videos and files in windows of their own (DECISIONS I45): from a chat, a mail, a guide. */
import { lazy, Suspense, useEffect, useRef, useState } from 'react'
import { ChevronLeft, ChevronRight, Download, FileText, Image as ImageIcon, Video } from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import { Button, Icon, Signal, Skeleton, Tip } from '@/ui'
import { useKeysHere } from '@/ui/keys'
import { useDesk } from './store'
import { show, useHead } from './views'

const PdfPages = lazy(() => import('@/features/files/pdf').then((m) => ({ default: m.PdfPages })))

/* ───────── pictures and videos ───────── */

/** One thing to look at: whose it is and when, and the words under it. */
export interface Seen { src: string; kind: 'image' | 'video'; who?: string; when?: string; words?: string }

const called = (s: Seen) => [s.who, s.when].filter(Boolean).join(' · ') || (s.kind === 'image' ? 'Picture' : 'Video')
const saveAt = (src: string) => `${src}${src.includes('?') ? '&' : '?'}download=true`

/** A picture or a video, with the others of its chat before and after it. A press on a picture shows it at its own size. */
export function Gallery({ start, all, saves = true }: { start: Seen; all: Seen[]; saves?: boolean }) {
  const [now, setNow] = useState(start)
  const [whole, setWhole] = useState(false)
  const box = useRef<HTMLDivElement>(null)
  // Another one was opened in this same window.
  useEffect(() => setNow(start), [start])
  useEffect(() => setWhole(false), [now])
  const at = all.findIndex((s) => s.src === now.src)
  const before = at > 0 ? all[at - 1] : undefined, after = at >= 0 ? all[at + 1] : undefined
  // One that is still on its way is the person's own file, which they have.
  const save = saves && !now.src.startsWith('blob:')
  useHead({
    title: called(now),
    tools: <>{all.length > 1 && at >= 0 && <span className="viewpic__n">{at + 1} of {all.length}</span>}{save && <Tip label="Save it on this computer"><a className="d-button d-button--ghost d-button--sm d-button--icon" href={saveAt(now.src)} download aria-label="Save it on this computer"><Icon icon={Download} size="sm" /></a></Tip>}</>,
  })
  useKeysHere(box, true, (e) => {
    // With Ctrl and Alt they are the desktop's: they put this window somewhere.
    if (e.ctrlKey || e.metaKey || e.altKey) return
    const to = e.key === 'ArrowLeft' ? before : e.key === 'ArrowRight' ? after : undefined
    // In a video that has the keys, the arrows move through the video.
    if (to && !((e.target as Element | null)?.tagName === 'VIDEO')) { e.preventDefault(); setNow(to) }
  })
  return (
    <div className="viewpic" ref={box}>
      <div className="viewpic__it" data-whole={whole ? '' : undefined}>
        {now.kind === 'image'
          ? <img key={now.src} src={now.src} alt={now.words || `A picture${now.who ? ` from ${now.who}` : ''}`} onClick={() => setWhole(!whole)} />
          : <video key={now.src} src={now.src} controls autoPlay preload="auto" />}
      </div>
      {before && <span className="viewpic__go" data-to="before"><Button variant="ghost" iconOnly aria-label="The one before" onClick={() => setNow(before)}><Icon icon={ChevronLeft} /></Button></span>}
      {after && <span className="viewpic__go" data-to="after"><Button variant="ghost" iconOnly aria-label="The next one" onClick={() => setNow(after)}><Icon icon={ChevronRight} /></Button></span>}
      {now.words && <p className="viewpic__words" dir="auto">{now.words}</p>}
    </div>
  )
}

let several = 0
/** Shows a picture or a video. The window that shows them for this app shows the next one too, but where the person has
    pinned it, snapped it or taken it out: that one they want to keep looking at, and this one opens beside it. */
export function showSeen(start: Seen, all: Seen[], from: string | null, saves = true) {
  const { wins } = useDesk.getState()
  const mine = (n: number) => `/view/picture/${encodeURIComponent(`seen ${from ?? ''} ${n}`)}`
  while (wins.some((w) => w.path === mine(several) && (w.pinned || w.out || w.snap))) several++
  const icon: LucideIcon = start.kind === 'image' ? ImageIcon : Video
  show({ kind: 'picture', title: called(start), icon, body: <Gallery start={start} all={all} saves={saves} /> }, `seen ${from ?? ''} ${several}`, from)
}

/* ───────── files ───────── */

/** How a file can be looked at here, by its name. Everything else is saved, and opened with another program. */
export type Look = 'picture' | 'pdf' | 'text'
export function lookOf(name: string): Look | null {
  if (/\.(png|jpe?g|gif|webp|avif|bmp|svg|ico)$/i.test(name)) return 'picture'
  if (/\.pdf$/i.test(name)) return 'pdf'
  return /\.(txt|md|log|json|xml|ya?ml|ini|srt|asc|sig|csv|tsv|ics|vcf|eml|msg)$/i.test(name) ? 'text' : null
}
/** The most of a text that is shown. */
const MOST_TEXT = 200_000

/** A file as it is. It is fetched only when it is asked for, and nothing in it is run. `onSize`: how large it is, known
    once it is here. */
export function FileLook({ url, name, look, onSize }: { url: string; name: string; look: Look; onSize?: (bytes: number) => void }) {
  const [got, setGot] = useState<{ picture?: string; text?: string; cut?: boolean } | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const told = useRef(onSize)
  told.current = onSize
  useEffect(() => {
    if (look === 'pdf') return
    let alive = true, picture: string | null = null
    void (async () => {
      try {
        const res = await fetch(url)
        if (!res.ok) throw new Error(`It was not given (${res.status}).`)
        const blob = await res.blob()
        told.current?.(blob.size)
        if (!alive) return
        if (look === 'text') { const text = await blob.slice(0, MOST_TEXT).text(); if (alive) setGot({ text, cut: blob.size > MOST_TEXT }) }
        else setGot({ picture: (picture = URL.createObjectURL(/\.svg$/i.test(name) ? new Blob([blob], { type: 'image/svg+xml' }) : blob)) })
      } catch (e) { if (alive) setProblem((e as Error).message) }
    })()
    return () => { alive = false; if (picture) URL.revokeObjectURL(picture) }
  }, [url, look, name])
  if (look === 'pdf') return <Suspense fallback={<Skeleton rows={6} />}><PdfPages url={url} name={name} /></Suspense>
  if (problem) return <Signal level="caution">It could not be shown. {problem}</Signal>
  if (!got) return <Skeleton rows={6} />
  if (got.picture) return <img src={got.picture} alt={name} onError={() => { setGot(null); setProblem('It is not a picture this window can show. Save it, and open it with another program.') }} />
  return <><pre dir="auto">{got.text}</pre>{got.cut && <p className="d-type-caption d-text-tertiary">Only its beginning is shown. Save it to have all of it.</p>}</>
}

/** Shows a file in a window of its own. `save`: where it is saved from, when that is another address. */
export function showFile({ url, name, look, save = url, icon = FileText, onSize }: { url: string; name: string; look: Look; save?: string; icon?: LucideIcon; onSize?: (bytes: number) => void }, from: string | null) {
  const tools = <Tip label="Save it on this computer"><a className="d-button d-button--ghost d-button--sm d-button--icon" href={save} download={name} aria-label={`Save ${name} on this computer`}><Icon icon={Download} size="sm" /></a></Tip>
  show({ kind: 'file', title: name, icon, tools, body: <div className="look-file" tabIndex={0} role="document" aria-label={name}><FileLook url={url} name={name} look={look} onSize={onSize} /></div> }, url, from)
}
