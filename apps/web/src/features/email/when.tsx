/* A time to choose, for a mail that is to go later and for one that is to come back later: the times people pick most, as
   entries of a menu, and any other in a small dialog. */
import { useId, useState } from 'react'
import { AlarmClock } from 'lucide-react'
import { Button, Dialog, Icon, type MenuEntry } from '@/ui'
import { DateField } from '@/ui/date'
import { clock, daysAgo, moment, weekday } from '@/ui/format'

const HOUR = 3_600_000
const on = (now: number, days: number, hour: number) => { const d = new Date(now); return new Date(d.getFullYear(), d.getMonth(), d.getDate() + days, hour).getTime() }

export interface Time { label: string; at: number }
/** The times picked most that are still to come. Never two for the same time: on a Friday, tomorrow is the weekend. */
export function times(now = Date.now()): Time[] {
  const day = new Date(now).getDay(), hour = new Date(now).getHours()
  const all: Time[] = [
    // Before six in the morning, "this morning" is what is meant by tomorrow.
    ...(hour < 6 ? [{ label: 'This morning', at: on(now, 0, 8) }] : []),
    hour < 15 ? { label: 'Later today', at: on(now, 0, 18) } : { label: 'In three hours', at: new Date(now + 3 * HOUR).setMinutes(0, 0, 0) },
    { label: 'Tomorrow', at: on(now, 1, 8) },
    ...(day > 0 && day < 5 ? [{ label: 'At the weekend', at: on(now, 6 - day, 9) }] : []),
    { label: 'Next week', at: on(now, ((8 - day) % 7) || 7, 8) },
  ]
  return all.filter((t, i) => t.at > now + 10 * 60_000 && all.findIndex((x) => x.at === t.at) === i)
}
/** When that is, beside its name: "18:00", "Mon 08:00". */
export const hintOf = (at: number, now = Date.now()) => (daysAgo(at, now) === 0 ? clock(at) : `${weekday(at)} ${clock(at)}`)

/** The entries of a menu, with "Another time" at the end. */
export const timeEntries = (pick: (at: number) => void, other: () => void): MenuEntry[] => [
  ...times().map((t): MenuEntry => ({ label: t.label, hint: hintOf(t.at), onSelect: () => pick(t.at) })),
  { kind: 'sep' },
  { label: 'Another time…', lead: <Icon icon={AlarmClock} size="sm" />, onSelect: other },
]

/** What is said of a time for sending: one more than a day late waits for the person (Y28). */
export const IF_OFF = 'If this computer is off then, it goes once Demido runs again; if that is more than a day later, you are asked first.'

export function WhenDialog({ title, text, act, at: first, onPick, onClose }: { title: string; text: string; act: string; at?: number; onPick: (at: number) => void; onClose: () => void }) {
  const [at, setAt] = useState<number | null>(() => first ?? on(Date.now(), 1, 8))
  const id = useId(), ready = at !== null && at > Date.now() + 30_000
  const go = () => { if (ready) { onPick(at); onClose() } }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title} text={text} actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!ready} onClick={go}>{act}</Button></>}>
      <form className="mail__form" onSubmit={(e) => { e.preventDefault(); go() }}>
        <div className="mail__chips">{times().map((t) => <Button key={t.label} size="sm" pressed={t.at === at} onClick={() => setAt(t.at)}>{t.label}</Button>)}</div>
        <div className="d-field"><label className="d-field__label" htmlFor={id}>When</label><DateField time id={id} min={Date.now()} at={at} onChange={setAt} />
          <span className="d-field__help" role="status">{at === null ? 'Pick a day and a time.' : ready ? `${moment(at)}.` : 'That time has gone by.'}</span></div>
        <button type="submit" hidden />
      </form>
    </Dialog>
  )
}
