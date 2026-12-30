/* What is coming: how far each is, how fast, how long it still takes, in the order they come; and what was fetched before. */
import { useState } from 'react'
import { ArrowDown, ArrowDownToLine, ArrowUp, ArrowUpToLine, CircleAlert, CircleCheck, CirclePause, Clock, Copy, Download as DownloadIcon, Ellipsis, FolderDown, FolderOpen, Link, Pause, Play, Search, Trash2, X, Zap } from 'lucide-react'
import { orderDownload, pauseDownload, resumeDownload, stopDownload, useDownloads, type Download } from '@/data/hub'
import { useLocal } from '@/data/local-models'
import { Button, ContextMenu, Dialog, Empty, Icon, Menu, Section, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { clock, plural, shortSize } from '@/ui/format'
import { Row } from '@/ui/list'
import { Main } from '@/ui/screen'
import { downloadName, partOf, unfinished, under } from './hub'
import { Bar } from './parts'
import { leftOf } from './words'

/** One line of what is coming, for the list at the left. */
export function ComingRow({ d, onOpen }: { d: Download; onOpen: () => void }) {
  return (
    <Row name={downloadName(d)} title={downloadName(d)} onSelect={onOpen} lead={<Icon icon={d.state === 'waiting' ? Clock : DownloadIcon} />} end={d.state === 'waiting' ? 'Waits' : `${Math.floor(partOf(d))}%`}>
      <Bar part={partOf(d)} label={`Downloading ${downloadName(d)}`} />
    </Row>
  )
}

const STATE = {
  waiting: { icon: Clock, words: 'Waits its turn' }, downloading: { icon: DownloadIcon, words: 'Coming' }, done: { icon: CircleCheck, words: 'Downloaded' },
  failed: { icon: CircleAlert, words: 'Not finished' }, paused: { icon: CirclePause, words: 'Paused' },
} as const

/** How it stands, in a line. */
export function howItGoes(d: Download, gone = false): string {
  const of = `${shortSize(d.done)} of ${shortSize(d.total)}`
  const what = d.replaces ? 'Newer version' : d.part_for ? `Part of ${d.part_for}` : null
  const words = d.state === 'downloading' ? [of, ...(d.again_at ? [`the connection broke, tried again at ${clock(d.again_at)}`] : d.per_second ? [`${shortSize(d.per_second)}/s`, leftOf(d.total - d.done, d.per_second)] : [])]
    : d.state === 'done' ? [gone ? 'Downloaded, and gone from here since' : d.checksum ? 'Downloaded and checked' : 'Downloaded; no checksum was given to compare it with', shortSize(d.total)]
      : d.state === 'failed' ? [d.problem ?? `${STATE.failed.words}, ${of}`] : [STATE[d.state].words, d.done > 0 ? of : shortSize(d.total)]
  return [what, ...words].filter(Boolean).join(' · ')
}

function DownloadRow({ d, first, last, alone, gone, onOpen, onHub, onDrop }: { d: Download; /** Where it is among those not finished. */ first: boolean; last: boolean; alone: boolean; gone: boolean; onOpen: () => void; onHub: (() => void) | null; onDrop: () => void }) {
  const s = STATE[d.state], ended = d.state === 'done'
  const menu: MenuEntry[] = [
    ...(ended && !gone ? [{ label: 'Open', lead: <Icon icon={FolderOpen} size="sm" />, onSelect: onOpen } as MenuEntry] : []),
    ...(!ended && !alone ? [
      ...(d.state !== 'downloading' ? [{ label: 'Download it now', hint: 'the other waits', lead: <Icon icon={Zap} size="sm" />, onSelect: () => void orderDownload(d.id, 'now') }] : []),
      ...(d.state !== 'downloading' ? [
        { label: 'First', lead: <Icon icon={ArrowUpToLine} size="sm" />, disabled: first, onSelect: () => void orderDownload(d.id, 'first') },
        { label: 'Up', lead: <Icon icon={ArrowUp} size="sm" />, disabled: first, onSelect: () => void orderDownload(d.id, 'up') },
        { label: 'Down', lead: <Icon icon={ArrowDown} size="sm" />, disabled: last, onSelect: () => void orderDownload(d.id, 'down') },
        { label: 'Last', lead: <Icon icon={ArrowDownToLine} size="sm" />, disabled: last, onSelect: () => void orderDownload(d.id, 'last') },
        { kind: 'sep' },
      ] : []),
    ] as MenuEntry[] : []),
    ...(onHub ? [{ label: 'Its page here', lead: <Icon icon={Search} size="sm" />, onSelect: onHub } as MenuEntry] : []),
    { label: d.repo ? 'Copy the name' : 'Copy the address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(d.repo || d.from) },
    { kind: 'sep' },
    ended ? { label: 'Take off the list', lead: <Icon icon={X} size="sm" />, onSelect: () => void stopDownload(d.id) }
      : { label: 'Remove…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: onDrop },
  ]
  const open = ended && !gone ? onOpen : onHub
  const name = <><span>{downloadName(d)}</span>{d.quant && <span className="d-mono">{d.quant}</span>}</>
  return (
    <ContextMenu items={menu}>
      <div className="mdl-dl">
        <span className="mdl-dl__lead" data-state={d.state}><Icon icon={s.icon} label={s.words} /></span>
        <div className="mdl-dl__text">
          {open ? <button type="button" className="mdl-dl__name" onClick={open} title={d.local_id}>{name}</button> : <span className="mdl-dl__name" title={d.local_id}>{name}</span>}
          <span className="mdl-dl__state">{howItGoes(d, gone)}</span>
          <span className="mdl-dl__from" title={d.from}>{d.from.replace(/^https?:\/\//, '')}</span>
        </div>
        <div className="mdl-dl__do">
          {under(d) && <Button size="sm" variant="ghost" aria-label={`Pause ${downloadName(d)}`} onClick={() => void pauseDownload(d.id)}><Icon icon={Pause} size="sm" />Pause</Button>}
          {(d.state === 'paused' || d.state === 'failed') && <Button size="sm" aria-label={`${d.state === 'paused' ? 'Go on with' : 'Try again:'} ${downloadName(d)}`} onClick={() => void resumeDownload(d.id)}><Icon icon={Play} size="sm" />{d.state === 'paused' ? 'Go on' : 'Try again'}</Button>}
          <Menu align="end" items={menu} trigger={<Button variant="ghost" size="sm" iconOnly aria-label={`More for ${downloadName(d)}`}><Icon icon={Ellipsis} size="sm" /></Button>} />
        </div>
        {unfinished(d) && <Bar part={partOf(d)} label={`How far ${downloadName(d)} is`} />}
      </div>
    </ContextMenu>
  )
}

export function DownloadsMain({ onOpen, onHub, onFind, onAddress }: { onOpen: (id: string) => void; onHub: (d: Download) => void; onFind: () => void; onAddress: () => void }) {
  const list = useDownloads((s) => s.list)
  const models = useLocal((s) => s.list?.models)
  const [drop, setDrop] = useState<Download | null>(null)
  const now = list.filter(unfinished), rest = list.filter((d) => d.state === 'done').reverse()
  const going = now.filter(under), waiting = now.filter((d) => d.state !== 'downloading')
  const rows = (some: Download[]) => (
    <div className="d-settings">{some.map((d) => (
      <DownloadRow key={d.id} d={d} first={d.id === waiting[0]?.id} last={d.id === waiting.at(-1)?.id} alone={now.length < 2} gone={d.state === 'done' && Boolean(models) && !models!.some((m) => m.id === (d.part_for ?? d.local_id))}
        onOpen={() => onOpen(d.part_for ?? d.local_id)} onHub={d.repo ? () => onHub(d) : null} onDrop={() => setDrop(d)} />
    ))}</div>
  )
  const speed = going.reduce((n, d) => n + (d.per_second ?? 0), 0), left = going.reduce((n, d) => n + d.total - d.done, 0)
  const each = async (some: Download[], what: (id: string) => Promise<void>) => { for (const d of some) await what(d.id) }
  const menu: MenuEntry[] = [
    // The last first: else the next would begin each time one is paused.
    { label: 'Pause all', lead: <Icon icon={Pause} size="sm" />, disabled: !going.length, onSelect: () => void each([...going].reverse(), pauseDownload) },
    { label: 'Go on with all', lead: <Icon icon={Play} size="sm" />, disabled: going.length === now.length, onSelect: () => void each(now.filter((d) => !under(d)), resumeDownload) },
    { kind: 'sep' },
    { label: 'Take the finished off the list', lead: <Icon icon={X} size="sm" />, disabled: !rest.length, onSelect: () => void each(rest, (id) => stopDownload(id)) },
  ]
  return (
    <Main title="Downloads" menu={list.length ? menu : undefined} sub={going.length ? [`${plural(going.length, 'download')} to come`, speed ? `${shortSize(speed)}/s` : null, speed ? leftOf(left, speed) : null].filter(Boolean).join(' · ') : 'Nothing is coming now'}
      actions={<Button size="sm" variant="ghost" onClick={onAddress}><Icon icon={Link} size="sm" />From an address…</Button>}>
      <div className="app-page"><div className="app-page__inner app-page__inner--narrow mdl-page">
        {!list.length && <Empty icon={FolderDown} title="No downloads yet" text="A model you download comes here, with how far it is. It goes on if you close this window." action={<><Button variant="primary" onClick={onFind}>Find new models</Button><Button onClick={onAddress}>From an address…</Button></>} />}
        {now.length > 0 && <Section title="To come" about="In this order, one at a time, so each comes as fast as it can; Settings can let several come together. A paused one goes on from where it was, and so does one that broke off, by itself, also after Demido was closed.">{rows(now)}</Section>}
        {rest.length > 0 && <Section title="Finished">{rows(rest)}</Section>}
      </div></div>
      {drop && (
        <Dialog open onOpenChange={(o) => !o && setDrop(null)} title={`Remove the download of ${downloadName(drop)}?`}
          text={drop.done ? `${shortSize(drop.done)} of it is deleted from the disk. To have it again, all of it has to be downloaded.` : 'Nothing of it came yet. It is taken off the list.'}
          actions={<><Button onClick={() => setDrop(null)}>Keep it</Button><Button variant="danger" onClick={() => { void stopDownload(drop.id, true); setDrop(null) }}>Remove</Button></>} />
      )}
    </Main>
  )
}
