/* The files of a message (DECISIONS Y12): what each is, saved to this computer, or looked at here where Demido can show it: a
   picture, a PDF, a text. One is fetched only when it is asked for, and nothing in it is run. */
import { lazy, Suspense, useEffect, useState } from 'react'
import type { LucideIcon } from 'lucide-react'
import { Archive, CalendarDays, Download, File as FileIcon, FileAudio, FileImage, FileSpreadsheet, FileText, FileVideo, Mail } from 'lucide-react'
import { Button, Dialog, Icon, Signal, Skeleton, Tip } from '@/ui'
import { shortSize } from '@/ui/format'
import { fileUrl, type Opened } from './words'

const PdfPages = lazy(() => import('@/features/files/pdf').then((m) => ({ default: m.PdfPages })))

type Look = 'picture' | 'pdf' | 'text' | null
const KINDS: [RegExp, string, LucideIcon, Look][] = [
  [/\.(png|jpe?g|gif|webp|avif|bmp|svg|ico)$/i, 'Picture', FileImage, 'picture'], [/\.(heic|tiff?|raw|psd)$/i, 'Picture', FileImage, null], [/\.pdf$/i, 'PDF', FileText, 'pdf'],
  [/\.(txt|md|log|json|xml|ya?ml|ini|srt|asc|sig)$/i, 'Text', FileText, 'text'], [/\.(csv|tsv)$/i, 'Table', FileSpreadsheet, 'text'], [/\.(xlsx?|ods|numbers)$/i, 'Table', FileSpreadsheet, null],
  [/\.(docx?|odt|rtf|pages)$/i, 'Document', FileText, null], [/\.(ics)$/i, 'Appointment', CalendarDays, 'text'], [/\.(vcf)$/i, 'Contact', FileText, 'text'], [/\.(eml|msg)$/i, 'Message', Mail, 'text'],
  [/\.(zip|7z|rar|tar|gz|bz2|xz|zst)$/i, 'Archive', Archive, null], [/\.(mp3|m4a|ogg|opus|flac|wav)$/i, 'Sound', FileAudio, null], [/\.(mp4|mov|mkv|webm|avi)$/i, 'Film', FileVideo, null],
]
function kindOf(name: string): { word: string; icon: LucideIcon; look: Look } {
  const found = KINDS.find(([is]) => is.test(name))
  return found ? { word: found[1], icon: found[2], look: found[3] } : { word: /\.([a-z0-9]{1,5})$/i.exec(name)?.[1]?.toUpperCase() ?? 'File', icon: FileIcon, look: null }
}
/** The most of a text that is shown. */
const MOST_TEXT = 200_000
/** How large each is, known once it was fetched: a message says only their names. */
const sizes = new Map<string, number>()

function Shown({ url, name, look }: { url: string; name: string; look: Look }) {
  const [got, setGot] = useState<{ picture?: string; text?: string; cut?: boolean } | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  useEffect(() => {
    if (look === 'pdf') return
    let alive = true, picture: string | null = null
    void (async () => {
      try {
        const res = await fetch(url)
        if (!res.ok) throw new Error(`The mail server did not give it (${res.status}).`)
        const blob = await res.blob()
        sizes.set(url, blob.size)
        if (!alive) return
        if (look === 'text') { const text = await blob.slice(0, MOST_TEXT).text(); if (alive) setGot({ text, cut: blob.size > MOST_TEXT }) }
        else setGot({ picture: (picture = URL.createObjectURL(/\.svg$/i.test(name) ? new Blob([blob], { type: 'image/svg+xml' }) : blob)) })
      } catch (e) { if (alive) setProblem((e as Error).message) }
    })()
    return () => { alive = false; if (picture) URL.revokeObjectURL(picture) }
  }, [url, look])
  if (look === 'pdf') return <Suspense fallback={<Skeleton rows={6} />}><PdfPages url={url} name={name} /></Suspense>
  if (problem) return <Signal level="caution">It could not be shown. {problem}</Signal>
  if (!got) return <Skeleton rows={6} />
  if (got.picture) return <img src={got.picture} alt={name} onError={() => { setGot(null); setProblem('It is not a picture this window can show. Save it, and open it with another program.') }} />
  return <><pre dir="auto">{got.text}</pre>{got.cut && <p className="d-type-caption d-text-tertiary">Only its beginning is shown. Save it to have all of it.</p>}</>
}

export function Files({ m }: { m: Opened }) {
  const [seen, setSeen] = useState<number | null>(null)
  if (!m.files.length) return null
  const saveAll = () => m.files.forEach((name, n) => setTimeout(() => { const a = document.createElement('a'); a.href = fileUrl(m, n); a.download = name; a.click() }, n * 300))
  return (
    <section className="mail__files" aria-label={m.files.length === 1 ? 'A file with it' : `${m.files.length} files with it`}>
      <ul>
        {m.files.map((name, n) => {
          const kind = kindOf(name), url = fileUrl(m, n), size = sizes.get(url)
          const inside = <><Icon icon={kind.icon} size="lg" /><span className="mail__file-text"><b dir="auto">{name}</b><small>{kind.word}{size !== undefined && ` · ${shortSize(size)}`}</small></span></>
          return (
            <li key={`${name}-${n}`} className="mail__file" title={name}>
              {kind.look ? <button type="button" aria-label={`Look at ${name}`} onClick={() => setSeen(n)}>{inside}</button> : <a href={url} download={name} aria-label={`Save ${name}`}>{inside}</a>}
              <Tip label="Save it"><a className="d-button d-button--ghost d-button--sm d-button--icon" href={url} download={name} aria-label={`Save ${name} on this computer`}><Icon icon={Download} size="sm" /></a></Tip>
            </li>
          )
        })}
      </ul>
      {m.files.length > 1 && <Button size="sm" variant="ghost" onClick={saveAll}><Icon icon={Download} size="sm" />Save all {m.files.length}</Button>}
      {seen !== null && m.files[seen] !== undefined && (
        <Dialog open full onOpenChange={(o) => !o && setSeen(null)} title={m.files[seen]}
          actions={<><a className="d-button" href={fileUrl(m, seen)} download={m.files[seen]}><Icon icon={Download} />Save it</a><Button variant="primary" onClick={() => setSeen(null)}>Close</Button></>}>
          <div className="mail__look-at"><Shown key={seen} url={fileUrl(m, seen)} name={m.files[seen]} look={kindOf(m.files[seen]).look} /></div>
        </Dialog>
      )}
    </section>
  )
}
