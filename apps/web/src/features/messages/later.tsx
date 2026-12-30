/* Messages the person scheduled (WhatsApp's are kept by Demido, Telegram's by Telegram): how each stands and what can be
   done with it, and which chats have one that waits for the person's word. */
import { useEffect } from 'react'
import { CalendarClock, CalendarX2, SendHorizontal, Trash2 } from 'lucide-react'
import { coreGet, onCoreEvent, type CoreEvent } from '@/data/core'
import { refresh, useRead } from '@/data/read'
import { Button, Icon } from '@/ui'
import { moment } from '@/ui/format'
import './delivery.css'

export interface Scheduled { chat: string; id: string; at: number; text: string; carries: string | null; state: 'waiting' | 'sending' | 'sent' | 'failed' | 'late' | 'unknown'; problem: string | null }

/** Whether it goes no further without the person. */
export const asks = (s: Scheduled) => s.state === 'late' || s.state === 'failed' || s.state === 'unknown'

const said = (s: Scheduled, words: Does['words']) => (s.text ? words(s.text) : `[${s.carries ?? 'file'}]`)
/** How it stands, in a few words. */
function stands(s: Scheduled): string {
  switch (s.state) {
    case 'waiting': return s.at < Date.now() ? 'Goes as soon as it can' : ''
    case 'sending': return 'Being sent now'
    case 'sent': return 'Sent'
    case 'late': return 'Late: its time went by while Demido could not send it. Send it now, or delete it?'
    case 'failed': return `Not sent. ${s.problem ?? ''}`.trim()
    case 'unknown': return 'It is not known whether this arrived. Look in the chat before you send it again.'
  }
}

interface Does { /** The words as a person reads them, with names in place of numbers. */ words: (text: string) => string; onNow: (s: Scheduled) => void; onDrop: (s: Scheduled) => void }
const Do = ({ s, onNow, onDrop }: Omit<Does, 'words'> & { s: Scheduled }) => (
  <span className="later__do">
    <Button size="sm" variant="ghost" onClick={() => onNow(s)}><Icon icon={SendHorizontal} size="sm" />{s.state === 'unknown' ? 'Send again' : 'Send now'}</Button>
    <Button size="sm" variant="ghost" onClick={() => onDrop(s)}><Icon icon={Trash2} size="sm" />{s.state === 'unknown' ? 'Remove' : 'Delete'}</Button>
  </span>
)

/** A chat's scheduled messages: first those that wait for the person, then by their time. */
export function ScheduledList({ items, ...does }: Does & { items: Scheduled[] }) {
  const inOrder = [...items].sort((a, b) => Number(asks(b)) - Number(asks(a)) || Number(a.state === 'sent') - Number(b.state === 'sent') || a.at - b.at)
  return (
    <ul className="d-list pk__sched">
      {inOrder.map((s) => (
        <li key={s.id} className="later" data-state={s.state}>
          <span className="later__when">{moment(s.at)}</span>
          <span className="later__text" dir="auto">{said(s, does.words)}</span>
          {stands(s) && <span className="later__stands">{stands(s)}</span>}
          {s.state !== 'sending' && s.state !== 'sent' && <Do s={s} {...does} />}
        </li>
      ))}
      {!items.length && <li className="app-empty">Nothing is scheduled here.</li>}
    </ul>
  )
}

/** At the top of the open chat: a scheduled message that did not go by itself. */
export function LateBar({ items, onLook, ...does }: Does & { items: Scheduled[]; onLook: () => void }) {
  const waits = items.filter(asks)
  if (!waits.length) return null
  const s = waits[0]
  return (
    <div className="later__bar" role="group" aria-label="A scheduled message">
      <Icon icon={CalendarX2} size="sm" />
      <span className="later__bar-text">
        <strong>{waits.length > 1 ? `${waits.length} scheduled messages did not go by themselves` : s.state === 'late' ? 'A scheduled message is late. Send it now, or delete it?' : s.state === 'unknown' ? 'It is not known whether a scheduled message arrived' : 'A scheduled message was not sent'}</strong>
        {waits.length === 1 && <span dir="auto">{said(s, does.words)}</span>}
      </span>
      {waits.length === 1 ? <Do s={s} {...does} /> : <Button size="sm" variant="ghost" onClick={onLook}>Look</Button>}
    </div>
  )
}

/** The mark on a chat in the list. */
export const LateMark = () => <span className="later__mark"><Icon icon={CalendarClock} size="sm" label="A scheduled message waits for you" /></span>

/** The chats where a scheduled message waits for the person's word. Only WhatsApp's are sent by Demido, and can be late. */
export function useLate(account: string, on: boolean): Set<string> {
  const key = `linked/${account}/late`
  const { data } = useRead<string[]>(on ? key : null, async () => (await coreGet<Scheduled[]>(`/linked/${encodeURIComponent(account)}/scheduled`)).filter(asks).map((s) => s.chat))
  useEffect(() => {
    if (!on) return
    const heard = (e: CoreEvent) => { if (e.subject === account) refresh(key) }
    const offs = [onCoreEvent('linked.scheduled', heard), onCoreEvent('linked.schedule_late', heard)]
    return () => offs.forEach((o) => o())
  }, [account, on])
  return new Set(data)
}
