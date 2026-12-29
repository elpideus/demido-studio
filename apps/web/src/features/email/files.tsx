/* The files of a message (DECISIONS Y12): what each is, saved to this computer, or looked at here where Demido can show it: a
   picture, a PDF, a text. One is fetched only when it is asked for, and nothing in it is run. */
import { useContext, useState } from 'react'
import type { LucideIcon } from 'lucide-react'
import { Archive, CalendarDays, Download, File as FileIcon, FileAudio, FileImage, FileSpreadsheet, FileText, FileVideo, Mail } from 'lucide-react'
import { Button, Icon, Tip } from '@/ui'
import { HoldContext } from '@/data/holds'
import { showFile, type Look } from '@/desktop/viewers'
import { shortSize } from '@/ui/format'
import { fileUrl, type Opened } from './words'

const KINDS: [RegExp, string, LucideIcon, Look | null][] = [
  [/\.(png|jpe?g|gif|webp|avif|bmp|svg|ico)$/i, 'Picture', FileImage, 'picture'], [/\.(heic|tiff?|raw|psd)$/i, 'Picture', FileImage, null], [/\.pdf$/i, 'PDF', FileText, 'pdf'],
  [/\.(txt|md|log|json|xml|ya?ml|ini|srt|asc|sig)$/i, 'Text', FileText, 'text'], [/\.(csv|tsv)$/i, 'Table', FileSpreadsheet, 'text'], [/\.(xlsx?|ods|numbers)$/i, 'Table', FileSpreadsheet, null],
  [/\.(docx?|odt|rtf|pages)$/i, 'Document', FileText, null], [/\.(ics)$/i, 'Appointment', CalendarDays, 'text'], [/\.(vcf)$/i, 'Contact', FileText, 'text'], [/\.(eml|msg)$/i, 'Message', Mail, 'text'],
  [/\.(zip|7z|rar|tar|gz|bz2|xz|zst)$/i, 'Archive', Archive, null], [/\.(mp3|m4a|ogg|opus|flac|wav)$/i, 'Sound', FileAudio, null], [/\.(mp4|mov|mkv|webm|avi)$/i, 'Film', FileVideo, null],
]
function kindOf(name: string): { word: string; icon: LucideIcon; look: Look | null } {
  const found = KINDS.find(([is]) => is.test(name))
  return found ? { word: found[1], icon: found[2], look: found[3] } : { word: /\.([a-z0-9]{1,5})$/i.exec(name)?.[1]?.toUpperCase() ?? 'File', icon: FileIcon, look: null }
}
/** How large each is, known once it was fetched: a message says only their names. */
const sizes = new Map<string, number>()

export function Files({ m }: { m: Opened }) {
  const from = useContext(HoldContext)
  const [, sized] = useState(0)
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
              {kind.look ? <button type="button" aria-label={`Look at ${name}`} onClick={() => showFile({ url, name, look: kind.look!, icon: kind.icon, onSize: (b) => { sizes.set(url, b); sized(b) } }, from)}>{inside}</button> : <a href={url} download={name} aria-label={`Save ${name}`}>{inside}</a>}
              <Tip label="Save it"><a className="d-button d-button--ghost d-button--sm d-button--icon" href={url} download={name} aria-label={`Save ${name} on this computer`}><Icon icon={Download} size="sm" /></a></Tip>
            </li>
          )
        })}
      </ul>
      {m.files.length > 1 && <Button size="sm" variant="ghost" onClick={saveAll}><Icon icon={Download} size="sm" />Save all {m.files.length}</Button>}
    </section>
  )
}
