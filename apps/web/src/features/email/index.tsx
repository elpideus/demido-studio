/* Email (DECISIONS Y): the person's own accounts, read by IMAP or POP3 and sent from by SMTP.

   A message is shown as it was made, in a frame that runs nothing of it and loads nothing from the internet, or as text
   (Y29): the sender cannot tell it was opened. Opening one marks nothing as read unless the person turned that on; what
   changes a mailbox (read, starred, moved, deleted) is done on the server, only when the person says so here (Y10, Y11),
   to one message or several chosen at once (Y16), and can be undone where the server lets it. Deleting moves to the trash;
   from the trash (and on POP3, which has none) it is for good, and the window asks first. "Ask Demido" asks in a session
   of its own, whose model reads the message as someone else's words.

   mailbox.ts is what it knows and does; places, list, message and compose are its columns, from left to right; asks.tsx
   holds its dialogs. */
import { useEffect, useRef, useState } from 'react'
import { Mail, Plus } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { coreSend, onCoreEvent } from '@/data/core'
import { refresh, useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { useInFront } from '@/data/about'
import { AskBeside } from '@/features/sessions/ask-beside'
import { Button, Dialog, Empty, Icon, Signal, Skeleton } from '@/ui'
import { inField, inFront, useKeysHere } from '@/ui/keys'
import { Main, Screen, useScreen } from '@/ui/screen'
import { AddAccount } from './account'
import { useAnswers, type Answers } from './answer'
import { Asked } from './asks'
import { Compose, type Account } from './compose'
import { printMail } from './letter'
import { Drafts, Messages } from './list'
import { KEPT, OUT, PEOPLE, roleOf, useMailbox, type Mailbox } from './mailbox'
import { Reading } from './message'
import { Outbox, OutPage } from './outbox'
import { People, PersonPage, usePeople } from './people'
import { Places } from './places'
import { base, idOf, labelOf, titleOf, type Summary } from './words'
import { ALL, useWritten } from './writing'
import './email.css'

const APP = { icon: Mail, title: 'Email' }

export function Email() {
  const { data: accounts, error, again } = useRead<Account[]>('/email/accounts')
  const [adding, setAdding] = useState(false)
  useEffect(() => {
    const offs = ['email.account.added', 'email.account.removed', 'email.account.changed', 'email.account.state'].map((k) => onCoreEvent(k, () => refresh('/email/accounts')))
    return () => offs.forEach((off) => off())
  }, [])

  if (accounts?.length) return <Mailboxes accounts={accounts} readAccounts={again} />
  return (
    <Screen name="email" list={false}>
      <Main app={APP}>
        <div className="app-page"><div className="app-page__inner app-page__inner--narrow">
          {accounts ? (
            <Empty icon={Mail} title="No mail account yet" text="Your own mail, by IMAP or POP3: read, searched, sorted and answered here. A sender cannot tell that you opened their mail. Your models can help with it where Settings lets them."
              action={<Button variant="primary" onClick={() => setAdding(true)}><Icon icon={Plus} />Add a mail account</Button>} />
          ) : error ? <Signal level="caution" actions={<Button size="sm" onClick={() => void again()}>Try again</Button>}>Your accounts could not be read. {error}</Signal> : <Skeleton rows={5} lead />}
        </div></div>
        {adding && <AddAccount onClose={() => setAdding(false)} onAdded={() => { setAdding(false); void again() }} />}
      </Main>
    </Screen>
  )
}

/** Gmail's letters, for a message and for the window (where the keyboard is not in a list, a box or a menu); and the way
    back to the list, once there is nothing open. */
function Keys({ box, answers }: { box: Mailbox; answers: Answers }) {
  const here = useRef<HTMLElement>(null)
  const { size, showList } = useScreen()
  const m: Summary | undefined = box.opened ?? box.listed
  const toList = () => {
    const root = here.current?.closest('.scr')
    if (size === 'narrow') showList(true)
    // Once the list is there to be gone to.
    requestAnimationFrame(() => (root?.querySelector<HTMLElement>('.scr__mid .d-row[aria-current="true"]') ?? root?.querySelector<HTMLElement>('.scr__mid .d-row'))?.focus())
  }
  useKeysHere(here, true, (e) => {
    const at = e.target as Element | null
    if (e.ctrlKey || e.metaKey || e.altKey || inField(e) || at?.closest?.('[data-item], [role="dialog"], [role="menu"], .app-ask, .mail__write')) return
    const row = m && box.rowOf(m), i = row ? box.visible.indexOf(row.m) : -1, all = m ? box.whole([m]) : []
    const does: Record<string, (() => void) | false | undefined> = {
      c: () => answers.write({}),
      j: () => { const next = box.visible[i + 1]; if (next) box.open(next) },
      k: () => { const next = box.visible[i - 1]; if (i > 0 && next) box.open(next) },
      r: m && (() => void answers.reply(m, false)),
      a: m && (() => void answers.reply(m, true)),
      f: m && (() => void answers.forward(m)),
      e: m && (() => void box.move(all, box.archiveOf)),
      v: m && !box.isPop(m.account) && (() => box.ask({ kind: 'move', ms: all })),
      b: m && (() => box.ask({ kind: 'snooze', ms: all })),
      '!': m && !box.isPop(m.account) && (() => void box.move(all, () => roleOf('junk'))),
      p: box.opened && (() => void printMail(box.opened!, false)),
      z: box.undoLast,
      '?': () => box.ask({ kind: 'keys' }),
      s: m && (() => void box.mark([m], { flagged: !m.flagged })),
      u: m && (() => void box.mark([m], { seen: !m.seen })),
      '#': m && (() => void box.remove(all)),
      Delete: m && (() => void box.remove(all)),
      Escape: m && toList,
    }
    const it = does[e.key.length === 1 ? e.key.toLowerCase() : e.key]
    if (it) { e.preventDefault(); it() }
  })
  // What was open is gone (deleted, moved, closed): a narrow window goes back to the list.
  const was = useRef(box.openId)
  // After the screen has shown its page, as it does whenever something else is open.
  useEffect(() => { if (was.current && !box.openId) queueMicrotask(() => showList(true)); was.current = box.openId }, [box.openId, showList])
  // The keyboard was in what is gone now (the pane one wrote in, a message that was moved): it goes to the message, or in the
  // list to what stands in that one's place, and never nowhere.
  const written = useWritten()?.key ?? null
  const had = useRef({ open: box.openId, written, place: 0 })
  useEffect(() => {
    const { open, written: wrote } = had.current
    const place = box.openId ? box.visible.findIndex((x) => idOf(x) === box.openId) : -1
    had.current = { open: box.openId, written, place: place < 0 ? had.current.place : place }
    const root = here.current?.closest('.scr'), doc = root?.ownerDocument
    if (!root || !doc || !((open && !box.openId) || (wrote && !written))) return
    requestAnimationFrame(() => {
      if (doc.activeElement !== doc.body || !inFront(root)) return
      const rows = root.querySelectorAll<HTMLElement>('.scr__mid .d-row')
      ;(root.querySelector<HTMLElement>('article.mail__open') ?? rows[Math.min(had.current.place, rows.length - 1)])?.focus({ preventScroll: true })
    })
  }, [box.openId, box.visible, written])
  return <i ref={here} hidden />
}

function Mailboxes({ accounts, readAccounts }: { accounts: Account[]; readAccounts: () => Promise<void> }) {
  const box = useMailbox(accounts)
  const answers = useAnswers(box)
  const [adding, setAdding] = useState(false)
  const [removing, setRemoving] = useState<Account | null>(null)
  const m: Summary | undefined = box.opened ?? box.listed
  const { forGood } = box

  const people = usePeople()
  const [outAt, setOutAt] = useState<string | null>(null)
  const at = box.place.id

  const removeAccount = async (a: Account) => {
    setRemoving(null)
    await coreSend('DELETE', base(a.id)).then(() => toast(`${a.address} is no longer in Demido. Its mailbox is as it was.`, undefined, 'task-done'), (e: Error) => toast(`Not removed. ${e.message}`, undefined, 'task-failed'))
    if (box.one?.id === a.id) box.goWho(ALL)
    void readAccounts()
  }
  const trash = forGood && forGood[0] ? box.trashOf(forGood[0].account) : null
  const it = forGood?.length === 1
  const about = m && { kind: 'mail' as const, account: m.account, folder: m.folder, uid: m.uid, validity: m.validity }
  useInFront(about && { about, title: m.subject || 'No subject' })

  return (
    <Screen name="email" className="mail" start="list" place={box.openId ?? undefined} detailsTitle="Ask Demido" detailsShut detailsBy="screen"
      details={about && <AskBeside about={about} title="Ask Demido" suggestions={['What do they want from me, and by when?', 'Sum it up in two lines.', 'Draft a reply for me to look at. Do not send it.']} />}>
      <Places box={box} onWrite={() => answers.write({})} onAdd={() => setAdding(true)} onRemove={setRemoving} />
      {at === KEPT ? <Drafts box={box} answers={answers} /> : at === OUT ? <Outbox box={box} answers={answers} at={outAt} onPick={setOutAt} /> : at === PEOPLE ? <People box={box} answers={answers} at={people} /> : <Messages box={box} answers={answers} />}
      {at === OUT ? <OutPage box={box} answers={answers} at={outAt} /> : at === PEOPLE ? <PersonPage box={box} answers={answers} at={people} /> : <Reading box={box} answers={answers} />}
      <Keys box={box} answers={answers} />
      <Compose accounts={accounts} onSent={(id) => { refresh(`email/${id}/`); refresh(`email/${ALL}/`) }} onBack={answers.resume} />
      <Asked box={box} answers={answers} onRemove={(id) => setRemoving(box.accountOf(id) ?? null)} />
      {adding && <AddAccount onClose={() => setAdding(false)} onAdded={(a) => { setAdding(false); void readAccounts().then(() => box.goWho(a.id)) }} />}
      {forGood && (
        <Dialog open onOpenChange={(o) => !o && box.setForGood(null)} title={it ? 'Delete it for good?' : `Delete ${forGood.length} messages for good?`}
          text={`${it ? `“${titleOf(forGood[0]!.subject)}” is` : 'They are'} taken off the server${trash ? ` from ${labelOf(trash)}` : ''}. ${it ? 'It' : 'They'} cannot be had back.`}
          actions={<><Button onClick={() => box.setForGood(null)}>Keep {it ? 'it' : 'them'}</Button><Button variant="danger" onClick={() => { box.setForGood(null); void box.remove(forGood, true) }}>Delete for good</Button></>} />
      )}
      {removing && (
        <Dialog open onOpenChange={(o) => !o && setRemoving(null)} title={`Remove ${removing.address} from Demido?`} text="Its password, its drafts, what waits to be sent from it and what Demido kept of its mail are deleted. The mailbox itself is not touched."
          actions={<><Button onClick={() => setRemoving(null)}>Cancel</Button><Button variant="danger" onClick={() => void removeAccount(removing)}>Remove</Button></>} />
      )}
    </Screen>
  )
}

export const feature: Feature = {
  id: 'email', title: 'Email', icon: Mail, group: 'connect', order: 1, path: 'email', Page: Email,
  settings: [
    {
      id: 'email', title: 'Email', order: 6.7,
      settings: [
        {
          id: 'email.read_on_open', type: 'switch', label: 'Mark a message read when I open it', default: false,
          desc: 'Off: opening a message on the Email screen changes nothing on the server.',
          details: 'Default off. On: opening a message marks it read on the server, as other mail programs do, so it shows as read on your phone too. A model reading your mail never marks anything, either way.',
        },
        {
          id: 'email.as_text', type: 'switch', label: 'Show mail as text', default: false,
          desc: 'Every mail as plain words, without its own fonts, colours and pictures. One mail can still be shown the other way from its menu.',
        },
      ],
    },
  ],
}
