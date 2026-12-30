/* The pages the person was on in their own tabs, by day (DECISIONS Z29). Never of Private, nor of a session. */
import { useEffect, useState } from 'react'
import { Copy, ExternalLink, History, Trash2 } from 'lucide-react'
import { toast } from '@/data/toasts'
import { Button, Dialog, Empty, Icon, Menu, Skeleton, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { dayGroup, longTime, shortTime } from '@/ui/format'
import { Group, List, Row, Some } from '@/ui/list'
import { Inside } from '@/features/tools/part'
import { SiteIcon } from './icon'
import { AT_HAND, forget, named, useKept, visitsBefore, type Visit } from './kept'
import { host, readable } from './words'

export const visitMenu = (v: Visit, onOpen: (address: string, inNew: boolean) => void): MenuEntry[] => [
  { label: 'Open in a new tab', lead: <Icon icon={ExternalLink} size="sm" />, onSelect: () => onOpen(v.address, true) },
  { label: 'Copy the address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(v.address) },
  { kind: 'sep' },
  { label: 'Forget this page', lead: <Icon icon={Trash2} size="sm" />, onSelect: () => void forget({ address: v.address }) },
  { label: `Forget all of ${host(v.address)}`, onSelect: () => void forget({ site: new URL(v.address).hostname }) },
]

export function HistoryPage({ onOpen }: { onOpen: (address: string, inNew: boolean) => void }) {
  const { visits: last, read } = useKept()
  const [older, setOlder] = useState<Visit[]>([])
  // More there may be, as long as each time as many came as were asked for.
  const [more, setMore] = useState(true)
  // What was forgotten meanwhile, or is among the last ones again, is not shown from before.
  useEffect(() => { setOlder([]); setMore(true) }, [last])
  const visits = [...last, ...older]
  const earlier = () => void visitsBefore(visits[visits.length - 1].at).then((came) => { setOlder((o) => [...o, ...came]); setMore(came.length === AT_HAND) }, (e: Error) => toast(`Not read. ${e.message}`, undefined, 'task-failed'))
  if (!read) return <Inside><Skeleton rows={6} /></Inside>
  if (!visits.length) return <Inside><Empty icon={History} title="No pages yet" text="The pages you go to in your own tabs are kept here for a year, on this computer only. Private’s are not." /></Inside>
  return (
    <Inside>
      <List label="Pages you were on">
        <Some of={visits}>
          {(v, i) => {
            const day = dayGroup(v.at)
            return [
              i === 0 || dayGroup(visits[i - 1].at) !== day ? <Group key={day} label={day} /> : null,
              <Row key={v.address} lead={<SiteIcon icon={v.icon} />} title={named(v)} sub={readable(v.address)} end={<time title={longTime(v.at)}>{shortTime(v.at)}</time>} onSelect={() => onOpen(v.address, false)} menu={visitMenu(v, onOpen)} />,
            ]
          }}
        </Some>
      </List>
      {more && last.length >= AT_HAND && <Button onClick={earlier}>Earlier pages</Button>}
    </Inside>
  )
}

const HOUR = 3_600_000
/** Forgets some of it, or all. All of it is asked about first: it does not come back. */
export function ForgetHistory() {
  const any = useKept((s) => s.visits.length > 0)
  const [asking, setAsking] = useState(false)
  if (!any) return null
  const since = (at: number, when: string) => void forget({ since: at }).then((done) => { if (done) toast(`The pages of ${when} are forgotten.`) })
  return (
    <>
      <Menu align="end" trigger={<Button size="sm" variant="ghost"><Icon icon={Trash2} size="sm" />Forget…</Button>} items={[
        { label: 'The last hour', onSelect: () => since(Date.now() - HOUR, 'the last hour') },
        { label: 'Today', onSelect: () => since(new Date().setHours(0, 0, 0, 0), 'today') },
        { label: 'The last seven days', onSelect: () => since(Date.now() - 7 * 24 * HOUR, 'the last seven days') },
        { kind: 'sep' },
        { label: 'All of it…', danger: true, onSelect: () => setAsking(true) },
      ]} />
      {asking && <Dialog open onOpenChange={(o) => !o && setAsking(false)} title="Forget every page you were on?" text="They go for good, and “Most used” with them. Your bookmarks stay, and you stay signed in where you are."
        actions={<><Button onClick={() => setAsking(false)}>Cancel</Button><Button variant="danger" onClick={() => { void forget('all'); setAsking(false) }}>Forget them all</Button></>} />}
    </>
  )
}
