/* What pages downloaded: kept by Demido until the person saves or forgets each. */
import { useEffect, useState } from 'react'
import { Download as DownloadIcon, FileCheck2, FileX2, X } from 'lucide-react'
import { coreGet, onCoreEvent, onMissed } from '@/data/core'
import { downloadUrl, forgetDownload, isPerson, type Download } from '@/data/browser'
import { useReal } from '@/data/real-sessions'
import { toast } from '@/data/toasts'
import { Button, Empty, Icon, Signal, Skeleton, Tip } from '@/ui'
import { shortSize } from '@/ui/format'
import { Inside } from '@/features/tools/part'
import { host } from './words'

const part = (d: Download) => (d.total > 0 ? Math.min(100, Math.floor((d.received / d.total) * 100)) : null)
const how = (d: Download) => (d.state === 'stopped' ? d.why ?? 'Stopped' : d.state === 'done' ? shortSize(d.received) : part(d) === null ? shortSize(d.received) : `${part(d)}% of ${shortSize(d.total)}`)

export function DownloadRows({ list, onForgot, whose }: { list: Download[]; onForgot: (id: string) => void; whose?: (d: Download) => string }) {
  const forget = (d: Download) => void forgetDownload(d.id).then(() => onForgot(d.id), (e: Error) => toast(`Not taken away. ${e.message}`, undefined, 'task-failed'))
  return (
    <ul className="br-downloads">
      {list.map((d) => {
        const coming = d.state === 'downloading'
        return (
          <li key={d.id} className="br-downloads__one" data-state={d.state}>
            <Icon icon={d.state === 'done' ? FileCheck2 : d.state === 'stopped' ? FileX2 : DownloadIcon} />
            <span className="br-downloads__text">
              <span className="br-downloads__name" title={d.name} dir="auto">{d.name}</span>
              <span className="br-downloads__how" title={d.address}>{[how(d), host(d.address), whose?.(d)].filter(Boolean).join(' · ')}</span>
              {coming && <span className="d-meter" role="meter" aria-label={`${d.name}, so far`} aria-valuemin={0} aria-valuemax={100} aria-valuenow={part(d) ?? 0}><span style={{ '--d-meter': `${part(d) ?? 0}%` } as React.CSSProperties} /></span>}
            </span>
            {d.state === 'done' && <a className="d-button d-button--sm" href={downloadUrl(d.id)} download={d.name}>Save</a>}
            <Tip label={coming ? 'Stop it' : 'Take it off the list, and delete it here'}><Button size="sm" variant="ghost" iconOnly aria-label={coming ? `Stop ${d.name}` : `Forget ${d.name}`} onClick={() => forget(d)}><Icon icon={X} size="sm" /></Button></Tip>
          </li>
        )
      })}
    </ul>
  )
}

/** Every browser's downloads, on a page. */
export function DownloadsPage() {
  const [list, setList] = useState<Download[] | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const sessions = useReal((s) => s.list)
  const read = () => void coreGet<Download[]>('/browser/downloads').then((all) => { setList(all); setProblem(null) }, (e: Error) => setProblem(e.message))
  useEffect(() => {
    read()
    const offs = [
      onCoreEvent('browser.page_download', (e) => {
        const d = (e.data as unknown as { download: Download }).download
        setList((all) => all && (all.some((x) => x.id === d.id) ? all.map((x) => (x.id === d.id ? d : x)) : [d, ...all]))
      }),
      onMissed(read),
    ]
    return () => offs.forEach((off) => off())
  }, [])
  return (
    <Inside>
      {problem && <Signal level="caution" actions={<Button size="sm" onClick={read}>Try again</Button>}>The downloads were not read. {problem}</Signal>}
      {!list ? !problem && <Skeleton rows={4} lead /> : !list.length
        ? <Empty icon={DownloadIcon} title="Nothing downloaded" text="A file a page gives you comes here. Save it to keep it: Demido forgets it when it stops." />
        : <DownloadRows list={list} onForgot={(id) => setList((all) => all && all.filter((d) => d.id !== id))} whose={(d) => (isPerson(d.owner) ? 'your tabs' : sessions?.find((s) => s.id === d.owner)?.title ?? 'a session')} />}
    </Inside>
  )
}
