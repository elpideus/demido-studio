/* The small dialogs of a chat app (DECISIONS G30): forwarding a message to other chats, making a poll, and
   starting a chat with a number or a username, as the services' own apps offer them. */
import { useEffect, useId, useMemo, useState, type ReactNode } from 'react'
import { Plus, Search, Trash2 } from 'lucide-react'
import { coreGet, coreSend } from '@/data/core'
import { lost } from './outbox'
import { toast } from '@/data/toasts'
import { Button, Dialog, Glyph, Icon, Signal, Switch } from '@/ui'
import { DateField } from '@/ui/date'
import { moment } from '@/ui/format'
import { Some } from '@/ui/list'
import { nameOf, type Chat } from './chat'
import { ChatFace, Picture } from './picture'
import './dialogs.css'

export interface Contact { id: string; name: string; phone?: string | null; username?: string | null }
const holds = (c: Contact, q: string) => {
  const words = q.trim().toLocaleLowerCase(), digits = q.replace(/\D/g, '')
  return !words || c.name.toLocaleLowerCase().includes(words) || Boolean(digits && c.phone?.replace(/\D/g, '').includes(digits)) || Boolean(c.username?.toLocaleLowerCase().includes(words.replace(/^@/, '')))
}

/** The person's contacts, as far as `q` says. */
export function useContacts(account: string, q: string, except: string[] = []): Contact[] | null {
  const [all, setAll] = useState<Contact[] | null>(null)
  useEffect(() => { void coreGet<Contact[]>(`/linked/${encodeURIComponent(account)}/contacts`).then(setAll, () => setAll([])) }, [account])
  const not = except.join('\n')
  return useMemo(() => all && all.filter((c) => !not.split('\n').includes(c.id) && holds(c, q)), [all, q, not])
}

/** One to pick in a dialog's list: their face, their name, what tells them apart. With `on` it is ticked, else pressed. */
export function PickRow({ face, name, sub, on, disabled, onPick }: { face: ReactNode; name: string; sub?: string; on?: boolean; disabled?: boolean; onPick: () => void }) {
  const inside = <>{face}<span className="d-row__text"><span className="d-row__title" dir="auto">{name}</span>{sub && <span className="d-row__sub">{sub}</span>}</span></>
  return (
    <li>
      {on === undefined ? <button type="button" className="d-row d-row--compact pk__row" disabled={disabled} onClick={onPick}>{inside}</button>
        : <label className="d-row d-row--compact pk__row" data-off={disabled ? '' : undefined}>{inside}<input type="checkbox" checked={on} disabled={disabled} onChange={onPick} /></label>}
    </li>
  )
}
export const contactSub = (c: Contact) => (c.username ? `@${c.username}` : c.phone ?? '')

/** To which chats a message goes on, up to five at once, as WhatsApp allows. */
export function ForwardDialog({ account, chats, onForward, onClose }: { account: string; chats: Chat[]; onForward: (to: string[]) => void; onClose: () => void }) {
  const [q, setQ] = useState('')
  const [to, setTo] = useState<string[]>([])
  const shown = useMemo(() => chats.filter((c) => !q.trim() || nameOf(c).toLocaleLowerCase().includes(q.trim().toLocaleLowerCase())), [chats, q])
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Forward to" actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!to.length} onClick={() => { onForward(to); onClose() }}>{to.length > 1 ? `Forward to ${to.length} chats` : 'Forward'}</Button></>}>
      <label className="d-input-wrap"><Icon icon={Search} /><input className="d-input" autoFocus type="search" placeholder="Search chats" value={q} onChange={(e) => setQ(e.target.value)} /></label>
      <ul className="d-list pk__list scr__scroll">
        <Some of={shown} first={40}>{(c) => {
          const on = to.includes(c.id)
          return <PickRow key={c.id} face={<ChatFace account={account} chat={c} />} name={nameOf(c)} sub={c.place || (c.kind === 'group' ? 'Group' : c.kind === 'channel' ? 'Channel' : 'Chat')} on={on} disabled={!on && to.length >= 5} onPick={() => setTo((t) => (on ? t.filter((x) => x !== c.id) : [...t, c.id]))} />
        }}</Some>
        {!shown.length && <li className="app-empty">No chat is called that.</li>}
      </ul>
      {to.length >= 5 && <p className="pk__note">Five chats at once at most.</p>}
    </Dialog>
  )
}

/** A poll to send: a question, two answers or more (`most`: as many as the service takes), one to pick or several. */
export function PollDialog({ most, onSend, onClose }: { most: number; onSend: (poll: { question: string; options: string[]; multiple: boolean }) => void; onClose: () => void }) {
  const [question, setQuestion] = useState('')
  const [options, setOptions] = useState(['', ''])
  const [multiple, setMultiple] = useState(false)
  const filled = options.map((o) => o.trim()).filter(Boolean)
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Make a poll" actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!question.trim() || filled.length < 2} onClick={() => { onSend({ question: question.trim(), options: filled, multiple }); onClose() }}>Send</Button></>}>
      <label className="d-field"><span className="d-field__label">Question</span><input className="d-input" autoFocus value={question} maxLength={255} onChange={(e) => setQuestion(e.target.value)} placeholder="Ask something" /></label>
      <div className="app-stack" style={{ gap: 'var(--d-space-8)' }}>
        <span className="d-field__label">Answers</span>
        {options.map((o, i) => (
          <div key={i} className="app-row">
            <input className="d-input" value={o} maxLength={most === 10 ? 55 : 100} placeholder={`Answer ${i + 1}`} onChange={(e) => setOptions((all) => all.map((x, j) => (j === i ? e.target.value : x)))} />
            {options.length > 2 && <Button size="sm" variant="ghost" iconOnly aria-label="Take this answer out" onClick={() => setOptions((all) => all.filter((_, j) => j !== i))}><Icon icon={Trash2} size="sm" /></Button>}
          </div>
        ))}
        {options.length < most && <div><Button size="sm" variant="ghost" onClick={() => setOptions((all) => [...all, ''])}><Icon icon={Plus} size="sm" />Add an answer</Button></div>}
      <label className="app-row" style={{ gap: 'var(--d-space-8)' }}><Switch label="Let people pick several answers" checked={multiple} onChange={setMultiple} />Let people pick several answers</label>
      </div>
    </Dialog>
  )
}

/** People whose name and number are sent, each as a card of its own. A number is somebody's own: it is said which goes, and
    nothing goes before "Send" is pressed. */
export function ContactDialog({ account, to, onSend, onClose }: { account: string; /** The chat they go to. */ to: string; onSend: (people: { name: string; phone: string }[]) => void; onClose: () => void }) {
  const [q, setQ] = useState('')
  const [picked, setPicked] = useState<Contact[]>([])
  const shown = useContacts(account, q)
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Send a contact" text={`Their name and number go to ${to}.`}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!picked.length} onClick={() => { onSend(picked.map((c) => ({ name: c.name, phone: c.phone! }))); onClose() }}>{picked.length > 1 ? `Send ${picked.length} contacts` : 'Send'}</Button></>}>
      <label className="d-input-wrap"><Icon icon={Search} /><input className="d-input" autoFocus type="search" placeholder="Search contacts" value={q} onChange={(e) => setQ(e.target.value)} /></label>
      <ul className="d-list pk__list scr__scroll">
        {shown === null && <li className="app-empty"><Glyph name="task-running" busy /> Reading your contacts…</li>}
        <Some of={shown ?? []} first={40}>{(c) => {
          const on = picked.some((p) => p.id === c.id)
          return <PickRow key={c.id} face={<Picture account={account} who={c.id} name={c.name} />} name={c.name} sub={c.phone || 'Their number is hidden'} on={on} disabled={!c.phone || (!on && picked.length >= 5)} onPick={() => setPicked((all) => (on ? all.filter((p) => p.id !== c.id) : [...all, c]))} />
        }}</Some>
        {shown?.length === 0 && <li className="app-empty">{q ? 'No contact is called that.' : 'No contacts yet.'}</li>}
      </ul>
      {picked.length >= 5 && <p className="pk__note">Five contacts at once at most.</p>}
    </Dialog>
  )
}

/** A chat to start: someone in the person's contacts, or anyone by their number (or, on Telegram, username). */
export function NewChatDialog({ account, service, known, onStarted, onClose }: { account: string; service: string; /** There is a chat of this name already: it is opened. */ known: (chat: string) => boolean; onStarted: (chat: string) => void; onClose: () => void }) {
  const [q, setQ] = useState('')
  const shown = useContacts(account, q)
  const [busy, setBusy] = useState(false)
  const start = async (what: string) => {
    setBusy(true)
    try {
      const chat = await coreSend<{ id: string }>('POST', `/linked/${encodeURIComponent(account)}/chats`, { q: what })
      onStarted(chat.id)
      onClose()
    } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
    setBusy(false)
  }
  const asNumber = /^\+?[\d\s()-]{7,}$/.test(q.trim())
  const asName = service === 'telegram' && /^@?[a-zA-Z][\w]{3,}$/.test(q.trim())
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="New chat" actions={<Button onClick={onClose}>Close</Button>}>
      <form className="pk__who" onSubmit={(e) => { e.preventDefault(); if (asNumber || asName) void start(q.trim()) }}>
        <label className="d-input-wrap"><Icon icon={Search} /><input className="d-input" autoFocus value={q} onChange={(e) => setQ(e.target.value)} placeholder={service === 'telegram' ? 'A name, @username or +number' : 'A name, or a +number'} aria-label="Who" /></label>
        <Button variant="primary" type="submit" disabled={busy || !(asNumber || asName)}>{busy ? 'Looking…' : 'Start'}</Button>
      </form>
      <ul className="d-list pk__list scr__scroll">
        {shown === null && <li className="app-empty"><Glyph name="task-running" busy /> Reading your contacts…</li>}
        <Some of={shown ?? []} first={40}>{(c) => <PickRow key={c.id} face={<Picture account={account} who={c.id} name={c.name} />} name={c.name} sub={contactSub(c)} disabled={busy}
          onPick={() => { const by = c.phone ?? c.username; if (known(c.id) || !by) { onStarted(c.id); onClose() } else void start(by) }} />}</Some>
        {shown?.length === 0 && <li className="app-empty">{asNumber || asName ? 'Not among your contacts. Press Start to write to them.' : q ? 'No contact is called that.' : 'No contacts yet. Write a number to start a chat.'}</li>}
      </ul>
    </Dialog>
  )
}

/** To a day of the chat: the first message of it, or the next one. */
export function DayDialog({ onDay, onClose }: { onDay: (at: number) => Promise<void>; onClose: () => void }) {
  const [at, setAt] = useState<number | null>(null)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const id = useId()
  const on = (days: number) => { const d = new Date(); d.setDate(d.getDate() - days); d.setHours(0, 0, 0, 0); return d.getTime() }
  const go = async (to: number) => {
    setBusy(true); setProblem(null)
    try { await onDay(to); onClose() } catch (e) { setProblem((e as Error).message) }
    setBusy(false)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Go to a day" actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || at === null} onClick={() => void go(at!)}>{busy ? 'Looking…' : 'Go there'}</Button></>}>
      <div className="pk__soon">{([['A week ago', 7], ['A month ago', 30], ['A year ago', 365]] as const).map(([label, days]) => <Button key={label} size="sm" disabled={busy} onClick={() => void go(on(days))}>{label}</Button>)}</div>
      <div className="d-field"><label className="d-field__label" htmlFor={id}>Day</label><DateField id={id} max={Date.now()} at={at} onChange={setAt} /></div>
      {problem && <Signal level="caution">{problem}</Signal>}
    </Dialog>
  )
}

/** When to send a message: a day and a time, an hour from now at first. */
export function ScheduleDialog({ service, text, onSchedule, onClose }: { service: string; text: string; onSchedule: (at: number) => Promise<void>; onClose: () => void }) {
  const [at, setAt] = useState<number | null>(() => new Date(Date.now() + 3_600_000).setSeconds(0, 0))
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const id = useId(), ready = at !== null && at > Date.now() + 30_000
  // Times people pick most, those that are still to come.
  const on = (days: number, hour: number) => { const d = new Date(); d.setDate(d.getDate() + days); d.setHours(hour, 0, 0, 0); return d.getTime() }
  const soon = [{ label: 'In an hour', at: new Date(Date.now() + 3_600_000).setSeconds(0, 0) }, { label: 'This evening', at: on(0, 19) }, { label: 'Tomorrow morning', at: on(1, 9) }].filter((x) => x.at > Date.now() + 60_000)
  const go = async () => {
    setBusy(true)
    setProblem(null)
    try { await onSchedule(at!); onClose() } catch (e) { setProblem(lost(e) ? 'It is not known whether it was scheduled. Schedule it again: Demido looks first, and it is scheduled once.' : `Not scheduled. ${(e as Error).message}`) }
    setBusy(false)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Send it later"
      text={service === 'telegram' ? 'Telegram keeps it and sends it at that time, even with Demido closed.' : 'WhatsApp cannot schedule a message: Demido sends it at that time, if it is running then.'}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !ready} onClick={() => void go()}>{busy ? 'Scheduling…' : 'Schedule'}</Button></>}>
      <div className="pk__soon">{soon.map((x) => <Button key={x.label} size="sm" onClick={() => setAt(x.at)}>{x.label}</Button>)}</div>
      <div className="d-field"><label className="d-field__label" htmlFor={id}>When</label><DateField time id={id} min={Date.now()} at={at} onChange={setAt} />
        <span className="pk__note">{at === null ? 'Pick a day and a time.' : ready ? `${moment(at)}.` : 'That time has gone by.'}</span></div>
      <p className="d-text-secondary pk__preview" dir="auto">{text || 'The file waiting, with no words.'}</p>
      {problem && <Signal level="caution">{problem}</Signal>}
    </Dialog>
  )
}
