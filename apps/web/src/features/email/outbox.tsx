/* What is still to go (DECISIONS Y28): mail with a time of its own, mail that waits for the server, and what needs the
   person: it did not go, or nobody can say whether it did (Y22). The core sends it, with this window closed, too. */
import { useState } from 'react'
import { CalendarClock, Check, Paperclip, PenLine, SearchX, SendHorizontal, Trash2 } from 'lucide-react'
import { toast } from '@/data/toasts'
import { Button, Dialog, Empty, Icon, Signal, Tip, type MenuEntry } from '@/ui'
import { longTime, moment, plural, shortTime } from '@/ui/format'
import { Face, Fact, FactList, Find, List, Row } from '@/ui/list'
import { Main, Mid, useScreen } from '@/ui/screen'
import type { Answers } from './answer'
import { forgetDraft } from './compose'
import type { Mailbox } from './mailbox'
import { itWent, needsYou, sendOut, takeBack, type OutMail } from './sent'
import { addressOf, namesOf, titleOf } from './words'
import { draftsChanged } from './writing'
import { WhenDialog } from './when'

/** What is so with one, in a few words. */
export const stateOf = (m: OutMail): string => (m.state === 'sending' ? 'Sending…'
  : m.state === 'failed' ? 'Not sent'
  : m.state === 'unknown' ? 'It is not known whether it went'
  : m.state === 'held' ? 'Its time went by while Demido was closed'
  : m.problem ? `Tries again ${moment(m.due_at, true)}`
  : m.later ? `Goes ${moment(m.due_at, true)}` : 'Goes in a moment')

/** What the person can do about one, and the dialogs that takes. */
function useDoing(answers: Answers) {
  const [when, setWhen] = useState<OutMail | null>(null)
  const [gone, setGone] = useState<OutMail | null>(null)
  const [twice, setTwice] = useState<OutMail | null>(null)
  const edit = (m: OutMail) => void takeBack(m).then((d) => d && answers.resume(d))
  const now = (m: OutMail) => (m.state === 'unknown' ? setTwice(m) : void sendOut(m))
  const drop = (m: OutMail) => void takeBack(m).then((d) => d && forgetDraft(d.account, d.id).then(() => { draftsChanged(d.account); toast('It is thrown away, and does not go.', undefined, 'task-done') }, (e: Error) => toast(`It does not go. It is still in your drafts. ${e.message}`, undefined, 'task-failed')))
  const menu = (m: OutMail): MenuEntry[] => (m.state === 'sending' ? [] : [
    ...(m.state === 'unknown' ? [{ label: 'It went', lead: <Icon icon={Check} size="sm" />, onSelect: () => void itWent(m) }] : []),
    { label: m.state === 'unknown' ? 'Send it again…' : 'Send it now', lead: <Icon icon={SendHorizontal} size="sm" />, onSelect: () => now(m) },
    { label: 'Another time…', lead: <Icon icon={CalendarClock} size="sm" />, onSelect: () => setWhen(m) },
    { label: 'Change it', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => edit(m) },
    { kind: 'sep' },
    { label: 'Throw it away…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setGone(m) },
  ])
  const dialogs = (
    <>
      {when && <WhenDialog title="When does it go?" text="Demido sends it then, also with this window closed. The computer has to be on: if it is not, you are asked once it is." act="Keep" at={when.state === 'waiting' ? when.due_at : undefined} onPick={(at) => void sendOut(when, at)} onClose={() => setWhen(null)} />}
      {gone && <Dialog open onOpenChange={(o) => !o && setGone(null)} title="Throw it away?" text={`“${titleOf(gone.subject)}” does not go to ${namesOf(gone.to)}, and is not kept.`} actions={<><Button onClick={() => setGone(null)}>Keep it</Button><Button variant="danger" onClick={() => { setGone(null); drop(gone) }}>Throw it away</Button></>} />}
      {twice && <Dialog open onOpenChange={(o) => !o && setTwice(null)} title="Send it again?" text={`The mail server may have taken it already. If it did, ${namesOf(twice.to)} may get it twice.`} actions={<><Button onClick={() => setTwice(null)}>Cancel</Button><Button variant="primary" onClick={() => { setTwice(null); void sendOut(twice) }}>Send it again</Button></>} />}
    </>
  )
  return { edit, now, menu, dialogs }
}

/** Which of them is shown: the one pressed, else the first that needs the person. */
export const outShown = (box: Mailbox, at: string | null) => box.outbox.find((m) => m.id === at) ?? box.outbox.find(needsYou) ?? box.outbox[0]

export function Outbox({ box, answers, at, onPick }: { box: Mailbox; answers: Answers; at: string | null; onPick: (id: string) => void }) {
  const { menu, dialogs } = useDoing(answers)
  const { size } = useScreen()
  const shown = outShown(box, at), words = box.q.trim().toLocaleLowerCase()
  const some = box.outbox.filter((m) => !words || `${m.to} ${m.cc} ${m.bcc} ${m.subject} ${m.text} ${m.files.join(' ')}`.toLocaleLowerCase().includes(words))
  return (
    <Mid label="Outbox" find={<Find value={box.q} onChange={box.setQ} label="Search the outbox" />}
      actions={size !== 'wide' && <Tip label="Write" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="Write" onClick={() => answers.write({})}><Icon icon={PenLine} /></Button></Tip>}>
      {box.outError && <div className="mail__note"><Signal level="caution">What waits to be sent could not be read. {box.outError}</Signal></div>}
      <List label="Mail to be sent">
        {some.map((m) => {
          const who = `To: ${namesOf(m.to || m.cc || m.bcc)}`
          return (
            <Row key={m.id} name={who} title={who} sub={titleOf(m.subject)} lead={<Face name={namesOf(m.to, 1)} seed={addressOf(m.to)} />} current={shown?.id === m.id} strong={needsYou(m)}
              badge={<span className="mail__signs">{!box.one && <span className="mail__of">{box.accountOf(m.account)?.label}</span>}{m.files.length > 0 && <Icon icon={Paperclip} size="sm" label="With files" />}</span>}
              onSelect={() => onPick(m.id)} menu={menu(m)}><span className="mail__preview" data-wrong={needsYou(m) || m.problem ? '' : undefined}>{stateOf(m)}</span></Row>
          )
        })}
      </List>
      {!some.length && box.outbox.length > 0 && <Empty compact icon={SearchX} title="Nothing here matches" />}
      {!box.outbox.length && !box.outError && <Empty compact icon={SendHorizontal} title="Nothing waits to be sent" text="Mail you send for later stands here until it goes." />}
      {dialogs}
    </Mid>
  )
}

export function OutPage({ box, answers, at }: { box: Mailbox; answers: Answers; at: string | null }) {
  const { edit, now, menu, dialogs } = useDoing(answers)
  const m = outShown(box, at)
  if (!m) return <Main><div className="scr__none"><Empty icon={SendHorizontal} title="Everything went" text="Mail you send for later stands here until it goes." /></div></Main>
  const unknown = m.state === 'unknown', wrong = needsYou(m)
  return (
    <Main title={titleOf(m.subject)} menu={menu(m)} actions={m.state !== 'sending' && <>
      {unknown && <Button size="sm" variant="primary" onClick={() => void itWent(m)}><Icon icon={Check} size="sm" />It went</Button>}
      <Button size="sm" variant={unknown ? 'ghost' : 'primary'} onClick={() => now(m)}><Icon icon={SendHorizontal} size="sm" />{unknown ? 'Send it again…' : 'Send it now'}</Button>
      <Button size="sm" variant="ghost" onClick={() => edit(m)}><Icon icon={PenLine} size="sm" />Change it</Button>
    </>}>
      <div className="mail__open"><div className="mail__main mail__out">
        {wrong || m.problem ? (
          <Signal level={wrong ? 'warning' : 'caution'}><b>{stateOf(m)}.</b> {m.state !== 'held' && m.problem}{unknown && ` The connection broke after the mail server had it${m.looked ? ', and it is not among what you sent' : ''}. Ask ${namesOf(m.to, 1)}, or look in what you sent, before you send it again.`}{m.state === 'held' && ` It was to go ${moment(m.due_at, true)}. Do you still want it to go?`}</Signal>
        ) : <p className="mail__out-state"><Icon icon={CalendarClock} size="sm" /><span title={longTime(m.due_at)}>{stateOf(m)}.</span></p>}
        <FactList>
          <Fact name="From">{m.from || box.accountOf(m.account)?.address || ''}</Fact>
          <Fact name="To" title={m.to}>{m.to}</Fact>
          {m.cc.trim() && <Fact name="Cc" title={m.cc}>{m.cc}</Fact>}
          {m.bcc.trim() && <Fact name="Bcc" title={m.bcc}>{m.bcc}</Fact>}
          {m.files.length > 0 && <Fact name={plural(m.files.length, 'file')} title={m.files.join(', ')}>{m.files.join(', ')}</Fact>}
          <Fact name="Written" title={longTime(m.made_at)}>{shortTime(m.made_at)}</Fact>
          {m.tries > 0 && <Fact name="Tried">{plural(m.tries, 'time')}</Fact>}
        </FactList>
        <p className="mail__text mail__words">{m.text}</p>
      </div></div>
      {dialogs}
    </Main>
  )
}
