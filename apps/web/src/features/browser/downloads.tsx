/* What pages downloaded: kept by Demido until the person saves or forgets each. */
import { useEffect, useState } from 'react'
import { create } from 'zustand'
import { Download as DownloadIcon, FileCheck2, FileX2, X } from 'lucide-react'
import { coreGet, onMissed } from '@/data/core'
import { downloadUrl, forgetDownload, isPerson, letDownloads, onDownloads, PERSON, readDownloads, type Download } from '@/data/browser'
import { useReal } from '@/data/real-sessions'
import { toast } from '@/data/toasts'
import { Button, Dialog, Empty, Icon, Signal, Skeleton, Tip } from '@/ui'
import { plural, shortSize } from '@/ui/format'
import { Inside } from '@/features/tools/part'
import { host } from './words'

const part = (d: Download) => (d.total > 0 ? Math.min(100, Math.floor((d.received / d.total) * 100)) : null)
const stopped = (d: Download) => `${d.why?.startsWith('it was stopped') ? '' : 'Stopped: '}${d.why ?? 'it was stopped'}`.replace(/^./, (c) => c.toUpperCase())
const how = (d: Download) => (d.state === 'stopped' ? stopped(d) : d.state === 'done' ? shortSize(d.received) : part(d) === null ? shortSize(d.received) : `${part(d)}% of ${shortSize(d.total)}`)

/** What a page began at once, and Demido stopped: the person lets it, or not. */
function Many({ list, whose, onForgot }: { list: Download[]; whose?: string; onForgot: (id: string) => void }) {
  const [asks, setAsks] = useState(false)
  const say = (yes: boolean) => {
    setAsks(true)
    letDownloads(list[0].owner, yes).then(
      () => { if (!yes) list.forEach((d) => onForgot(d.id)) },
      (e: Error) => toast(`Not downloaded. ${e.message}`, undefined, 'task-failed'),
    ).finally(() => setAsks(false))
  }
  const site = host(list[0].address), names = list.slice(-2).reverse().map((d) => d.name).join(', ')
  return (
    <Signal level="caution" actions={<>
      <Button size="sm" disabled={asks} onClick={() => say(true)}>Download them</Button>
      <Button size="sm" variant="ghost" disabled={asks} onClick={() => say(false)}>No</Button>
    </>}>
      {`${site || 'A page'} began many downloads at once${whose ? `, in ${whose}` : ''}. ${plural(list.length, 'file')} ${list.length === 1 ? 'was' : 'were'} stopped: `}<bdi>{names}</bdi>{list.length > 2 ? ` and ${list.length - 2} more.` : '.'}
    </Signal>
  )
}

export function DownloadRows({ list: all, onForgot, whose }: { list: Download[]; onForgot: (id: string) => void; whose?: (d: Download) => string }) {
  const list = all.filter((d) => !d.many)
  const many = Map.groupBy(all.filter((d) => d.many), (d) => d.owner)
  const forget = (d: Download) => void forgetDownload(d.id).then(() => onForgot(d.id), (e: Error) => toast(`Not taken away. ${e.message}`, undefined, 'task-failed'))
  return <>
    {[...many].map(([owner, those]) => <Many key={owner} list={those} whose={whose?.(those[0])} onForgot={onForgot} />)}
    {list.length > 0 && <ul className="br-downloads">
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
    </ul>}
  </>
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
      onDownloads((how) => setList((all) => all && how(all))),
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

// ───────── Private, before it is closed ─────────

export const isPrivate = (owner: string) => owner === `${PERSON}private`
const useLeaving = create<{ files: Download[]; done: ((yes: boolean) => void) | null }>(() => ({ files: [], done: null }))

/** Whether the last of a place's tabs may be closed: what was downloaded in Private and not saved goes with it, so the person
    is asked first. */
export async function mayBeLeft(owner: string): Promise<boolean> {
  if (!isPrivate(owner)) return true
  const files = (await readDownloads(owner).catch(() => [])).filter((d) => d.state === 'downloading' || (d.state === 'done' && !d.saved))
  if (!files.length) return true
  useLeaving.getState().done?.(false)
  return new Promise((done) => useLeaving.setState({ files, done }))
}

export function LeavingPrivate() {
  const { files, done } = useLeaving()
  if (!done) return null
  const say = (yes: boolean) => { useLeaving.setState({ files: [], done: null }); done(yes) }
  const one = files.length === 1, coming = files.every((d) => d.state === 'downloading')
  return (
    <Dialog open onOpenChange={(o) => !o && say(false)} title="Close Private?"
      text={<>{one ? <bdi>{files[0].name}</bdi> : plural(files.length, 'file')}{` ${one ? 'was' : 'were'} downloaded here and ${coming ? `${one ? 'is' : 'are'} not finished` : 'not saved'}. Closing the last tab deletes ${one ? 'it' : 'them'}.`}</>}
      actions={<><Button onClick={() => say(false)}>Keep it open</Button><Button variant="primary" onClick={() => say(true)}>Close and delete</Button></>} />
  )
}
