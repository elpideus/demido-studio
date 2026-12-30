/* What this window of Email asks the person about, one dialog at a time. What each is about is said where it is asked
   (`box.ask`); what it does is in the file of the thing it changes. */
import { Ban, Copy, Download, ExternalLink, MailX } from 'lucide-react'
import { useState } from 'react'
import { coreSend, problemOf } from '@/data/core'
import { openOutside } from '@/data/outside'
import { refresh, useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Dialog, Icon, Signal, Skeleton } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { plural } from '@/ui/format'
import { AccountSettings } from './account'
import type { Answers } from './answer'
import { Away } from './away'
import { EmptyDialog, FolderDialog, MoveDialog, type FolderAsk } from './folders'
import { roleOf, type Mailbox } from './mailbox'
import { PersonDialog, treat } from './people'
import { MailKeys } from './places'
import { RuleDialog, RulesDialog, type Rule } from './rules'
import { addressOf, idOf, messagePath, nameOf, sourceUrl, type At, type Opened, type Person, type Summary } from './words'
import { WhenDialog } from './when'

export type Ask =
  | FolderAsk
  | { kind: 'move'; ms: Summary[] }
  | { kind: 'snooze'; ms: Summary[] }
  | { kind: 'person'; person: Person & { note?: string; mine?: boolean } }
  | { kind: 'block'; person: Person; ms: Summary[] }
  | { kind: 'rule'; rule: Partial<Rule> }
  | { kind: 'rules' }
  | { kind: 'keys' }
  | { kind: 'away'; account: string }
  | { kind: 'account'; account: string }
  | { kind: 'leave'; m: Opened }
  | { kind: 'link'; to: string; said: string }
  | { kind: 'source'; m: Summary }

export function Asked({ box, answers, onRemove }: { box: Mailbox; answers: Answers; onRemove: (account: string) => void }) {
  const { asked, ask } = box
  const close = () => ask((now) => (now === asked ? null : now))
  if (!asked) return null
  switch (asked.kind) {
    case 'folder': return <FolderDialog key={asked.how} box={box} ask={asked} onClose={close} />
    case 'empty': return <EmptyDialog box={box} place={asked.place} onClose={close} />
    case 'move': return <MoveDialog box={box} ms={asked.ms} onClose={close} />
    case 'snooze': return <WhenDialog title={asked.ms.length === 1 ? 'Snooze it until' : `Snooze ${plural(asked.ms.length, 'message')} until`} text="It leaves the list and comes back at its top then, or as soon as somebody answers. Demido keeps this to itself: your other mail programs show the message where it is." act="Snooze" onPick={(at) => void box.snooze(asked.ms, at)} onClose={close} />
    case 'person': return <PersonDialog person={asked.person} onClose={close} />
    case 'block': return <Block box={box} person={asked.person} ms={asked.ms} onClose={close} />
    case 'rule': return <RuleDialog box={box} rule={asked.rule} onClose={close} onKept={() => ask({ kind: 'rules' })} />
    case 'rules': return <RulesDialog box={box} onClose={close} />
    case 'keys': return <MailKeys onClose={close} />
    case 'away': return <Away account={box.accountOf(asked.account)!} onClose={close} />
    case 'account': return <AccountSettings account={box.accountOf(asked.account)!} only={box.accounts.length === 1} onClose={close} onAway={() => ask({ kind: 'away', account: asked.account })} onRemove={() => { close(); onRemove(asked.account) }} />
    case 'leave': return <Leave m={asked.m} answers={answers} onClose={close} />
    case 'source': return <Source m={asked.m} onClose={close} />
    case 'link': return (
      <Dialog open onOpenChange={(o) => !o && close()} title="This link leads somewhere else" text={`It is written as ${asked.said}, but opens another site. That is how people are led to pages that only look like the real one.`}
        actions={<><Button onClick={close}>Stay here</Button><Button onClick={() => { void copyText(asked.to); close() }}>Copy the address</Button><Button variant="danger" onClick={() => { openOutside(asked.to); close() }}><Icon icon={ExternalLink} size="sm" />Open it anyway</Button></>}>
        <p className="mail__sure-text d-mono">{asked.to}</p>
      </Dialog>
    )
  }
}

/** Mail from somebody goes to the spam as it comes. What is there of theirs can go with it. */
function Block({ box, person, ms, onClose }: { box: Mailbox; person: Person; ms: Summary[]; onClose: () => void }) {
  const here = ms.filter((m) => addressOf(m.from).toLowerCase() === person.address.toLowerCase() && !box.isPop(m.account) && box.folderFor(m.account, 'junk')?.name !== m.folder)
  const go = async () => {
    onClose()
    if (!await treat(person.address, { blocked: true })) return
    toast(`Mail from ${person.address} goes to the spam from now on.`, { label: 'Undo', run: () => void treat(person.address, { blocked: false }) }, 'task-done')
    if (here.length) await box.move(here, () => roleOf('junk'))
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`Block ${person.name || person.address}?`} text={`What comes from ${person.address} goes to the spam folder as it comes, and you are not told of it. They are not told either. You can take this back under People.`}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="danger" onClick={() => void go()}><Icon icon={Ban} size="sm" />Block</Button></>} />
  )
}

/** Gets the person off a mailing list: at once where the list offers it, else by its page or by a mail to it. */
function Leave({ m, answers, onClose }: { m: Opened; answers: Answers; onClose: () => void }) {
  const [busy, setBusy] = useState(false)
  const how = m.unsubscribe!, who = nameOf(m.from)
  const go = async () => {
    setBusy(true)
    try {
      const { done, page, mail } = how.at_once ? await coreSend<{ done: boolean; page: string | null; mail: string | null }>('POST', messagePath(m as At, '/unsubscribe')) : { done: false, ...how }
      if (done) toast(`${who} was told. It can take them a few days.`, undefined, 'task-done')
      else if (page) openOutside(page)
      else if (mail) {
        const to = new URL(mail)
        answers.write({ account: m.account, to: decodeURIComponent(to.pathname), subject: to.searchParams.get('subject') ?? 'Unsubscribe', text: to.searchParams.get('body') ?? 'Please take me off this list.' })
      }
      refresh(`email/${m.account}/open/`)
      onClose()
    } catch (e) { toast(`Not done. ${(e as Error).message}`, undefined, 'task-failed'); setBusy(false) }
  }
  return (
    <Dialog open onOpenChange={(o) => !o && !busy && onClose()} title={`No more mail from ${who}?`}
      text={how.at_once ? 'Demido asks them to take you off their list. Nothing else is told to them.' : how.page ? 'Their own page for it opens in your browser.' : 'They take you off by mail: one is made ready for you to send.'}
      actions={<><Button disabled={busy} onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy} onClick={() => void go()}><Icon icon={MailX} size="sm" />{busy ? 'Asking…' : how.at_once ? 'Unsubscribe' : how.page ? 'Open the page' : 'Write it'}</Button></>} />
  )
}

/** The most of a message's source that is drawn: the rest is files, in letters that say nothing to anybody. */
const DRAWN = 200_000
/** The message as it was sent, with every line the servers wrote over it: what shows whether it is from whom it says. */
function Source({ m, onClose }: { m: Summary; onClose: () => void }) {
  const { data, error } = useRead<string>(`email/${m.account}/source/${idOf(m)}`, async () => { const res = await fetch(sourceUrl(m)); if (!res.ok) throw await problemOf(res); return await res.text() })
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title="Its source" text="As it came over the internet: the lines at the top say which servers it went through, and whether they believed the sender."
      actions={<><Button disabled={!data} onClick={() => void copyText(data!)}><Icon icon={Copy} size="sm" />Copy</Button><a className="d-button" href={sourceUrl(m)} download={`${(m.subject || 'Message').replace(/[\\/:*?"<>|\p{Cc}]+/gu, ' ').trim().slice(0, 100)}.eml`}><Icon icon={Download} size="sm" />Save as a file</a><Button variant="primary" onClick={onClose}>Close</Button></>}>
      {error ? <Signal level="caution">It could not be read. {error}</Signal> : data === undefined ? <Skeleton rows={6} /> : <pre className="mail__sure-text d-mono" tabIndex={0}>{data.slice(0, DRAWN)}{data.length > DRAWN && '\n…'}</pre>}
    </Dialog>
  )
}
