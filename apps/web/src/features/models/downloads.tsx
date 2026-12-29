/* What is coming from Hugging Face: how far each is, how fast, how long it still takes; and what was fetched before. */
import { useEffect, useRef, useState } from 'react'
import { CircleAlert, CircleCheck, CirclePause, Clock, Copy, Download as DownloadIcon, Ellipsis, FolderDown, FolderOpen, Search, Trash2 } from 'lucide-react'
import { startDownload, stopDownload, useDownloads, type Download } from '@/data/hub'
import { useLocal } from '@/data/local-models'
import { Button, ContextMenu, Dialog, Empty, Icon, Menu, Section, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { shortSize } from '@/ui/format'
import { Row } from '@/ui/list'
import { Main } from '@/ui/screen'
import { downloadName, partOf, under } from './hub'
import { Bar } from './parts'
import { leftOf, rateOf } from './words'

/** How fast each download comes, from what the core told of it in the last ten seconds. */
export function useRates(list: Download[]): Record<string, number | null> {
  const told = useRef(new Map<string, [number, number][]>())
  const [rates, setRates] = useState<Record<string, number | null>>({})
  useEffect(() => {
    const now = Date.now()
    const next: Record<string, number | null> = {}
    for (const d of list) {
      if (d.state !== 'downloading') { told.current.delete(d.id); continue }
      const was = (told.current.get(d.id) ?? []).filter(([at]) => now - at < 10_000)
      if (was.at(-1)?.[1] !== d.done) was.push([now, d.done])
      told.current.set(d.id, was)
      next[d.id] = rateOf(was)
    }
    setRates(next)
  }, [list])
  return rates
}

/** One line of what is coming, for the list at the left. */
export function ComingRow({ d, onOpen }: { d: Download; onOpen: () => void }) {
  return (
    <Row name={downloadName(d)} title={downloadName(d)} onSelect={onOpen} lead={<Icon icon={d.state === 'waiting' ? Clock : DownloadIcon} />} end={d.state === 'waiting' ? 'Waits' : `${Math.floor(partOf(d))}%`}>
      <Bar part={partOf(d)} label={`Downloading ${downloadName(d)}`} />
    </Row>
  )
}

const STATE = {
  waiting: { icon: Clock, words: 'Waits its turn' }, downloading: { icon: DownloadIcon, words: '' }, done: { icon: CircleCheck, words: 'Downloaded' },
  failed: { icon: CircleAlert, words: 'Not finished' }, stopped: { icon: CirclePause, words: 'Stopped' },
} as const

function DownloadRow({ d, rate, gone, onOpen, onHub, onDrop }: { d: Download; rate: number | null; gone: boolean; onOpen: () => void; onHub: () => void; onDrop: () => void }) {
  const s = STATE[d.state]
  const of = `${shortSize(d.done)} of ${shortSize(d.total)}`
  const words = d.state === 'downloading' ? [of, rate ? `${shortSize(rate)}/s` : null, rate ? leftOf(d.total - d.done, rate) : null].filter(Boolean).join(' · ')
    : d.state === 'done' ? `${gone ? 'Downloaded, and deleted since' : 'Downloaded'} · ${shortSize(d.total)}`
      : `${s.words} · ${of}`
  const menu: MenuEntry[] = [
    ...(d.state === 'done' && !gone ? [{ label: 'Open', lead: <Icon icon={FolderOpen} size="sm" />, onSelect: onOpen } as MenuEntry] : []),
    { label: 'Its page here', lead: <Icon icon={Search} size="sm" />, onSelect: onHub },
    { label: 'Copy the name', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(d.repo) },
    ...(under(d) ? [{ kind: 'sep' } as MenuEntry, { label: 'Stop, and remove what was downloaded…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: onDrop } as MenuEntry] : []),
    ...(d.state === 'failed' || d.state === 'stopped' ? [{ kind: 'sep' } as MenuEntry, { label: 'Remove what was downloaded…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: onDrop } as MenuEntry] : []),
  ]
  const open = d.state === 'done' && !gone ? onOpen : onHub
  return (
    <ContextMenu items={menu}>
      <div className="mdl-dl">
        <span className="mdl-dl__lead" data-state={d.state}><Icon icon={s.icon} label={s.words || 'Downloading'} /></span>
        <div className="mdl-dl__text">
          <button type="button" className="mdl-dl__name" onClick={open} title={d.local_id}><span>{downloadName(d)}</span><span className="d-mono">{d.quant}</span></button>
          <span className="mdl-dl__state">{d.state === 'failed' ? d.problem ?? words : words}</span>
        </div>
        <div className="mdl-dl__do">
          {under(d) && <Button size="sm" variant="ghost" onClick={() => void stopDownload(d.id)}>Stop</Button>}
          {(d.state === 'stopped' || d.state === 'failed') && <Button size="sm" onClick={() => void startDownload(d.repo, d.quant)}>{d.state === 'stopped' ? 'Go on' : 'Try again'}</Button>}
          <Menu align="end" items={menu} trigger={<Button variant="ghost" size="sm" iconOnly aria-label={`More for ${downloadName(d)}`}><Icon icon={Ellipsis} size="sm" /></Button>} />
        </div>
        {under(d) && <Bar part={partOf(d)} label={`How far ${downloadName(d)} is`} />}
      </div>
    </ContextMenu>
  )
}

export function DownloadsMain({ onOpen, onHub, onFind }: { onOpen: (id: string) => void; onHub: (repo: string) => void; onFind: () => void }) {
  const list = useDownloads((s) => s.list)
  const models = useLocal((s) => s.list?.models)
  const rates = useRates(list)
  const [drop, setDrop] = useState<Download | null>(null)
  const now = list.filter(under), rest = [...list.filter((d) => !under(d))].reverse()
  const rows = (some: Download[]) => (
    <div className="d-settings">{some.map((d) => <DownloadRow key={d.id} d={d} rate={rates[d.id] ?? null} gone={d.state === 'done' && Boolean(models) && !models!.some((m) => m.id === d.local_id)} onOpen={() => onOpen(d.local_id)} onHub={() => onHub(d.repo)} onDrop={() => setDrop(d)} />)}</div>
  )
  const speed = now.reduce((n, d) => n + (rates[d.id] ?? 0), 0)
  return (
    <Main title="Downloads" sub={now.length ? [`${now.length} coming`, speed ? `${shortSize(speed)}/s` : null].filter(Boolean).join(' · ') : 'Nothing is coming now'}>
      <div className="app-page"><div className="app-page__inner app-page__inner--narrow mdl-page">
        {!list.length && <Empty icon={FolderDown} title="No downloads yet" text="A model you download comes here, with how far it is. It goes on if you close this window." action={<Button variant="primary" onClick={onFind}>Find new models</Button>} />}
        {now.length > 0 && <Section title="Coming now" about="One at a time, so each comes as fast as it can. Each file is checked before it is used, and a stopped one goes on from where it was.">{rows(now)}</Section>}
        {rest.length > 0 && <Section title="Before">{rows(rest)}</Section>}
      </div></div>
      {drop && (
        <Dialog open onOpenChange={(o) => !o && setDrop(null)} title={`Remove what came of ${downloadName(drop)}?`}
          text={`${shortSize(drop.done)} of it is deleted from the disk. To have it again, all of it has to be downloaded.`}
          actions={<><Button onClick={() => setDrop(null)}>Keep it</Button><Button variant="danger" onClick={() => { void stopDownload(drop.id, true); setDrop(null) }}>Remove</Button></>} />
      )}
    </Main>
  )
}
