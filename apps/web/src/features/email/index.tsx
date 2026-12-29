/* Email (DECISIONS Y): the person's own accounts, read by IMAP or POP3 and sent from by SMTP.

   A message is shown as text, so none of its pictures is loaded and the sender cannot tell it was opened. Opening
   one marks nothing as read unless the person turned that on; what changes a mailbox (read, starred, moved,
   deleted) is done on the server, only when the person says so here (Y10, Y11), to one message or several chosen
   at once (Y16). Deleting moves to the trash; from the trash (and on POP3, which has none) it is for good, and the
   window asks first. "Ask Demido" asks in a session of its own, whose model reads the message as someone else's words.

   mailbox.ts is what it knows and does; places, list, message and compose are its columns, from left to right. */
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Mail, Plus } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { coreSend, onCoreEvent } from '@/data/core'
import { refresh, useRead } from '@/data/read'
import { setSetting, setting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { AskBeside } from '@/features/sessions/ask-beside'
import { Button, Dialog, Empty, Icon, Signal, Skeleton } from '@/ui'
import { inField, useKeysHere } from '@/ui/keys'
import { Main, Screen, useScreen } from '@/ui/screen'
import { AddAccount } from './account'
import { useAnswers, type Answers } from './answer'
import { Compose, type Account } from './compose'
import { Drafts, Messages } from './list'
import { listKey, readList, useMailbox, type Mailbox } from './mailbox'
import { Reading } from './message'
import { Places } from './places'
import { met } from './to'
import { base, idOf, labelOf, titleOf, type Summary } from './words'
import { ALL, useWritten } from './writing'
import './email.css'

const APP = { icon: Mail, title: 'Email' }

export function Email() {
  const { data: accounts, error, again } = useRead<Account[]>('/email/accounts')
  const [adding, setAdding] = useState(false)
  useEffect(() => {
    const offs = ['email.account.added', 'email.account.removed'].map((k) => onCoreEvent(k, () => refresh('/email/accounts')))
    return () => offs.forEach((off) => off())
  }, [])
  // The panel for asking opens by its button, not by itself.
  useLayoutEffect(() => { if (setting<boolean | undefined>('ui.inspector.email', undefined) === undefined) setSetting('ui.inspector.email', false) }, [])

  if (accounts?.length) return <Mailboxes accounts={accounts} readAccounts={again} />
  return (
    <Screen name="email" list={false}>
      <Main app={APP}>
        <div className="app-page"><div className="app-page__inner app-page__inner--narrow">
          {accounts ? (
            <Empty icon={Mail} title="No mail account yet" text="Your own mail, by IMAP or POP3: read as text, searched, sorted and answered here. Sending always asks you first. Your models can help with it where Settings lets them."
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
    const i = box.visible.findIndex((x) => idOf(x) === box.openId)
    const does: Record<string, (() => void) | false | undefined> = {
      c: () => answers.write({}),
      j: () => { const next = box.visible[i + 1]; if (next) box.open(next) },
      k: () => { const next = box.visible[i - 1]; if (i > 0 && next) box.open(next) },
      r: m && (() => void answers.reply(m, false)),
      a: m && (() => void answers.reply(m, true)),
      f: m && (() => void answers.forward(m)),
      e: m && (() => void box.move([m], box.archiveOf)),
      s: m && (() => void box.mark([m], { flagged: !m.flagged })),
      u: m && (() => void box.mark([m], { seen: !m.seen })),
      '#': m && (() => void box.remove([m])),
      Delete: m && (() => void box.remove([m])),
      Escape: m && toList,
    }
    const it = does[e.key.length === 1 ? e.key.toLowerCase() : e.key]
    if (it) { e.preventDefault(); it() }
  })
  // What was open is gone (deleted, moved, closed): a narrow window goes back to the list.
  const was = useRef(box.openId)
  // After the screen has shown its page, as it does whenever something else is open.
  useEffect(() => { if (was.current && !box.openId) queueMicrotask(() => showList(true)); was.current = box.openId }, [box.openId, showList])
  return <i ref={here} hidden />
}

function Mailboxes({ accounts, readAccounts }: { accounts: Account[]; readAccounts: () => Promise<void> }) {
  const box = useMailbox(accounts)
  const answers = useAnswers(box)
  const [adding, setAdding] = useState(false)
  const [removing, setRemoving] = useState<Account | null>(null)
  const m: Summary | undefined = box.opened ?? box.listed
  const { forGood } = box

  // Whom the person has mail with, for the box a message is addressed in: read once one is being written.
  const writing = useWritten()?.account ?? null
  const sent = writing ? box.foldersOf(writing).find((f) => f.role === 'sent') : undefined
  const from = sent ? [{ account: writing!, folder: sent.name }] : []
  const { data: sentIn } = useRead<Summary[]>(from.length ? listKey(from[0]!) : null, () => readList(from))
  const known = useMemo(() => (writing ? met([...(sentIn ?? []).flatMap((x) => [x.to, x.cc]), ...box.pool.map((x) => x.from), ...box.pool.map((x) => x.cc)], new Set(accounts.map((a) => a.address.toLowerCase()))) : []), [writing, sentIn, box.list])

  const removeAccount = async (a: Account) => {
    setRemoving(null)
    await coreSend('DELETE', base(a.id)).then(() => toast(`${a.address} is no longer in Demido. Its mailbox is as it was.`, undefined, 'task-done'), (e: Error) => toast(`Not removed. ${e.message}`, undefined, 'task-failed'))
    if (box.one?.id === a.id) box.goWho(ALL)
    void readAccounts()
  }
  const trash = forGood && forGood[0] ? box.trashOf(forGood[0].account) : null
  const it = forGood?.length === 1
  const about = m && { kind: 'mail' as const, account: m.account, folder: m.folder, uid: m.uid }

  return (
    <Screen name="email" className="mail" start="list" place={box.openId ?? undefined} detailsTitle="Ask Demido"
      details={about && <AskBeside about={about} title="Ask Demido" onClose={() => {}} suggestions={['What do they want from me, and by when?', 'Sum it up in two lines.', 'Draft a reply for me to look at. Do not send it.']} />}>
      <Places box={box} onWrite={() => answers.write({})} onAdd={() => setAdding(true)} onRemove={setRemoving} />
      {box.drafts ? <Drafts box={box} answers={answers} /> : <Messages box={box} answers={answers} />}
      <Reading box={box} answers={answers} />
      <Keys box={box} answers={answers} />
      <Compose accounts={accounts} known={known} onSent={(id) => { refresh(`email/${id}/`); refresh(`email/${ALL}/`) }} />
      {adding && <AddAccount onClose={() => setAdding(false)} onAdded={(a) => { setAdding(false); void readAccounts().then(() => box.goWho(a.id)) }} />}
      {forGood && (
        <Dialog open onOpenChange={(o) => !o && box.setForGood(null)} title={it ? 'Delete it for good?' : `Delete ${forGood.length} messages for good?`}
          text={`${it ? `“${titleOf(forGood[0]!.subject)}” is` : 'They are'} taken off the server${trash ? ` from ${labelOf(trash)}` : ''}. ${it ? 'It' : 'They'} cannot be had back.`}
          actions={<><Button onClick={() => box.setForGood(null)}>Keep {it ? 'it' : 'them'}</Button><Button variant="danger" onClick={() => { box.setForGood(null); void box.remove(forGood, true) }}>Delete for good</Button></>} />
      )}
      {removing && (
        <Dialog open onOpenChange={(o) => !o && setRemoving(null)} title={`Remove ${removing.address} from Demido?`} text="Its password, its drafts and what Demido kept of its mail are deleted. The mailbox itself is not touched."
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
      ],
    },
  ],
}
