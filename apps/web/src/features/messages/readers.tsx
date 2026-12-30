/* Who has read one of the person's own messages, and who has it (DECISIONS G68): what WhatsApp's "Message info" and
   Telegram's list of those who saw a message say. */
import { useEffect, useState } from 'react'
import { Clock } from 'lucide-react'
import { coreGet } from '@/data/core'
import { Button, Dialog, Icon, Signal, Skeleton } from '@/ui'
import { moment, plural } from '@/ui/format'
import { Group, List, Row, Some } from '@/ui/list'
import { linePath, type Line } from './chat'
import { Picture, Ticks } from './picture'

interface Who { id: string; name?: string | null; at?: number | null }
interface Readers { read: Who[]; delivered?: Who[]; waiting?: Who[] }

export function ReadersDialog({ account, line, words, nameFor, onClose }: { account: string; line: Line; /** The message in a few words. */ words: string; nameFor: (id?: string | null) => string; onClose: () => void }) {
  const [who, setWho] = useState<Readers | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  useEffect(() => { void coreGet<Readers>(`${linePath(account, line)}/readers`).then(setWho, (e: Error) => setProblem(e.message)) }, [line.id])
  const part = (label: string, of: Who[] | undefined, state: string | null) => of && of.length > 0 && (
    <Group label={label} end={of.length}>
      <Some of={of} first={50}>{(w) => {
        const name = w.name || nameFor(w.id)
        return <Row key={w.id} name={name} title={name} lead={<Picture account={account} who={w.id} name={name} size="sm" />} sub={w.at ? moment(w.at) : undefined} badge={state ? <Ticks state={state} /> : <Icon icon={Clock} size="sm" />} opens={false} />
      }}</Some>
    </Group>
  )
  const nobody = who && !who.read.length && !who.delivered?.length && !who.waiting?.length
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Who has read it" text={`Sent ${moment(line.at, true)}.`} actions={<Button onClick={onClose}>Close</Button>}>
      <p className="d-text-secondary pk__preview" dir="auto">{words}</p>
      {problem && <Signal level="caution">{problem}</Signal>}
      {!who && !problem && <Skeleton rows={3} lead />}
      {who && (
        <div className="pk__list scr__scroll" data-still="">
          <List label="Who has it">
            {part('Read', who.read, 'read')}
            {part('Delivered', who.delivered, 'delivered')}
            {part('Not delivered yet', who.waiting, null)}
          </List>
          {nobody && <p className="app-empty">Nobody is known to have read it yet.</p>}
          {!nobody && !who.read.length && <p className="pk__note">Nobody has read it yet{who.delivered?.length ? `: ${plural(who.delivered.length, 'person has', 'people have')} it` : ''}.</p>}
        </div>
      )}
    </Dialog>
  )
}
