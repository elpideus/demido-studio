/* A message, read (DECISIONS Y9, Y29): as it was made, in a frame that reaches nothing, or as text; none of its pictures on
   the internet is loaded unless the person asks, so whoever sent it cannot tell that it was opened. Over and under it are
   the others of its conversation, from every folder: those not read yet open, the others folded to a line. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { AlarmClock, Archive, ChevronDown, ChevronRight, ChevronUp, Code, Copy, Download, FileText, FolderPlus, Forward, Mail, MailOpen, MailX, MessageCircleQuestion, Palette, PenLine, Printer, Reply, ReplyAll, ShieldCheck, Star, Tag, Trash2, X } from 'lucide-react'
import { useChartLook } from '@/data/charts'
import { coreGet } from '@/data/core'
import { useRead } from '@/data/read'
import { useSetting } from '@/data/settings'
import { About, Button, Empty, Icon, Menu, Signal, Skeleton, Tip, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { longTime, moment, plural, shortSize, shortTime, stamp } from '@/ui/format'
import { Face, Fact, FactList, Fold, List, Row } from '@/ui/list'
import { Main, useScreen } from '@/ui/screen'
import type { Answers } from './answer'
import { Files } from './files'
import { Letter, printMail, useAsMade } from './letter'
import { canArchive, messageMenu } from './list'
import { KEPT, openKey, threadKey, type Mailbox } from './mailbox'
import { addressOf, base, idOf, labelName, labelOf, linked, messagePath, nameOf, ownOf, people, pieces, sourceUrl, titleOf, type Opened, type Summary } from './words'

/** Words with their addresses to press: of the web, opened in the person's own browser; of people, to write to. */
function Linked({ text, onWrite }: { text: string; onWrite: (to: string) => void }) {
  return <>{linked(text).map((p, i) => (typeof p === 'string' ? p : 'web' in p ? <a key={i} href={p.web} target="_blank" rel="noreferrer noopener">{p.web}</a> : <button key={i} type="button" className="app-link" title={`Write to ${p.mail}`} onClick={() => onWrite(p.mail)}>{p.mail}</button>))}</>
}
/** Quoted lines, up to this many, are shown as they are: they are what is being answered. */
const SHORT = 4
function Words({ text, onWrite }: { text: string; onWrite: (to: string) => void }) {
  const all = useMemo(() => pieces(text), [text])
  if (!all.length) return <p className="d-text-tertiary">The message has no text.</p>
  return (
    <div className="mail__words">
      {all.map((p, i) => {
        if (p.kind === 'said') return <p key={i} className="mail__text"><Linked text={p.text} onWrite={onWrite} /></p>
        const lines = p.text.split('\n').length, quoted = <blockquote className="mail__text"><Linked text={p.text} onWrite={onWrite} /></blockquote>
        return lines <= SHORT ? <div key={i}>{quoted}</div> : <details key={i} className="mail__quoted"><summary><Icon icon={ChevronRight} size="sm" />What it answers<small>{plural(lines, 'line')}</small></summary>{quoted}</details>
      })}
    </div>
  )
}

const said = (line: string, mine: ReadonlySet<string>, most = 2) => {
  const all = people(line).map((p) => (mine.has(p.address.toLowerCase()) ? 'you' : p.name || p.address))
  return all.length > most + 1 ? `${all.slice(0, most).join(', ')} and ${all.length - most} more` : all.join(', ') || 'nobody'
}
/** Who it is from and to, whole, each address to be read. */
function Who({ m, account }: { m: Summary & Partial<Opened>; account?: string }) {
  const line = (name: string, who: string) => who.trim() && (
    <div><dt>{name}</dt><dd>{people(who).map((p, i) => <span key={i}>{p.name && <b dir="auto">{p.name}</b>} <span className="mail__address">{p.address}</span></span>)}</dd></div>
  )
  return (
    <dl className="mail__whole">
      {line('From', m.from)}{m.reply_to?.trim() && addressOf(m.reply_to) !== addressOf(m.from) && line('Answers go to', m.reply_to)}{line('To', m.to)}{line('Cc', m.cc)}
      <div><dt>Subject</dt><dd dir="auto">{titleOf(m.subject)}</dd></div>
      {m.date && <div><dt>Sent</dt><dd>{longTime(m.date)}</dd></div>}
      {account && <div><dt>Came to</dt><dd>{account}</dd></div>}
    </dl>
  )
}

/** Whether the messages of a mailing list can be had no more, said beside who it is from. */
const Leave = ({ box, m }: { box: Mailbox; m: Opened }) => <button type="button" className="app-link mail__leave" onClick={() => box.ask({ kind: 'leave', m })}><Icon icon={MailX} size="sm" />Unsubscribe</button>

/** How a message is shown: as it was made, or as text; and in a dark window, in its own colours or in darker ones. */
interface How { asMade: boolean; setPlain: (on: boolean) => void; own: boolean; setOwn: (on: boolean) => void; dark: boolean }
function useHow(m: Opened | undefined): How {
  const [asMade, setPlain] = useAsMade(m, useSetting('email.as_text', false))
  const [of, setOf] = useState(''), id = m ? idOf(m) : '-'
  return { asMade, setPlain, own: of === id, setOwn: (on) => setOf(on ? id : ''), dark: useChartLook((s) => s.look?.dark ?? false) }
}

/** What can be done with one message of those shown, apart from the others of its conversation. */
function ownMenu(box: Mailbox, m: Summary, opened: Opened | undefined, { asMade, setPlain, own, setOwn, dark }: How): MenuEntry[] {
  const text = opened?.text ?? ''
  return [
    ...(opened?.layout ? [
      { label: 'Show it as text', lead: <Icon icon={FileText} size="sm" />, checked: !asMade, onSelect: () => setPlain(asMade) } as MenuEntry,
      ...(dark && asMade ? [{ label: 'In its own colours', lead: <Icon icon={Palette} size="sm" />, checked: own, onSelect: () => setOwn(!own) } as MenuEntry] : []),
    ] : []),
    { label: 'Print…', lead: <Icon icon={Printer} size="sm" />, hint: 'P', disabled: !opened, onSelect: () => opened && void printMail(opened, !asMade) },
    { label: 'Copy the text', lead: <Icon icon={Copy} size="sm" />, disabled: !text, onSelect: () => void copyText(text) },
    { label: 'Save it as a file', hint: '.eml', lead: <Icon icon={Download} size="sm" />, onSelect: () => { const a = document.createElement('a'); a.href = sourceUrl(m); a.download = `${(m.subject || 'message').replace(/[\\/:*?"<>|]+/g, ' ').slice(0, 80).trim() || 'message'}.eml`; a.click() } },
    { label: 'Look at its source', lead: <Icon icon={Code} size="sm" />, onSelect: () => box.ask({ kind: 'source', m }) },
    ...(opened?.unsubscribe ? [{ label: 'Unsubscribe…', lead: <Icon icon={MailX} size="sm" />, onSelect: () => box.ask({ kind: 'leave', m: opened }) } as MenuEntry] : []),
  ]
}

/** One message: a line when it is folded, else whole. `alone`: there are no others with it. `main`: it is the one that was
    opened, whose title and tools are over the page. */
function Part({ box, answers, m, alone, main, open, onOpen, mine }: { box: Mailbox; answers: Answers; m: Summary; alone: boolean; main: How | null; open: boolean; onOpen: (open: boolean) => void; mine: ReadonlySet<string> }) {
  const own_ = useRead<Opened>(open && !main ? openKey(m) : null, () => coreGet<Opened>(messagePath(m)))
  const opened = main ? box.opened : own_.data, error = main ? null : own_.error
  const [whole, setWhole] = useState(false)
  const itsOwn = useHow(opened), how = main ?? itsOwn
  const now = opened ? { ...m, seen: opened.seen, flagged: opened.flagged } : m
  const readOnOpen = useSetting('email.read_on_open', false), marked = useRef(false)
  useEffect(() => {
    // Once each time it is opened: marked unread again by the person, it stays so.
    if (!opened || !open || marked.current || !readOnOpen) return
    marked.current = true
    if (!opened.seen) void box.mark([opened], { seen: true })
  }, [opened, open, readOnOpen])

  const folder = box.foldersOf(m.account).find((f) => f.name === m.folder)
  const where = folder && folder.name !== box.opened?.folder ? labelOf(folder) : ''
  const from = nameOf(m.from) || '(no sender)', isMine = mine.has(addressOf(m.from).toLowerCase())
  if (!open) {
    return (
      <button type="button" className="mail__folded" data-strong={m.seen ? undefined : ''} aria-expanded={false} onClick={() => onOpen(true)}>
        <Face name={from} seed={addressOf(m.from)} size="sm" />
        <span className="mail__folded-who" dir="auto">{isMine ? 'You' : from}</span>
        <span className="mail__folded-text" dir="auto">{m.preview ?? ''}</span>
        {m.has_files && <Icon icon={FileText} size="sm" label="With files" />}
        {where && <span className="mail__folded-where">{where}</span>}
        {m.date && <time title={longTime(m.date)}>{shortTime(m.date)}</time>}
      </button>
    )
  }
  const writeTo = (to: string, subject?: string, text?: string) => answers.write({ to, account: m.account, ...(subject ? { subject } : {}), ...(text ? { text } : {}) })
  const account = box.accountOf(m.account)
  return (
    <section className="mail__one" aria-label={alone ? undefined : `${from}, ${m.date ? shortTime(m.date) : ''}`}>
      <header className="mail__head">
        <Face name={from} seed={addressOf(m.from)} />
        <div className="mail__from">
          <p><b dir="auto">{from}</b>{nameOf(m.from) !== addressOf(m.from) && <span className="mail__address">{addressOf(m.from)}</span>}{opened?.unsubscribe && <Leave box={box} m={opened} />}</p>
          <button type="button" className="mail__to" aria-expanded={whole} onClick={() => setWhole(!whole)}><span dir="auto">to {said(m.to, mine)}{m.cc.trim() && `, cc ${said(m.cc, mine, 1)}`}</span><Icon icon={ChevronDown} size="sm" /></button>
        </div>
        {where && <span className="mail__folded-where">{where}</span>}
        {m.date && <time title={longTime(m.date)}>{stamp(m.date)}</time>}
        <span className="mail__head-tools">
          <Tip label={now.flagged ? 'Remove the star' : 'Star'} side="bottom"><Button variant="ghost" size="sm" iconOnly pressed={now.flagged} className="mail__star" aria-label={now.flagged ? 'Remove the star' : 'Star'} onClick={() => void box.mark([now], { flagged: !now.flagged })}><Icon icon={Star} size="sm" /></Button></Tip>
          {!main && <Tip label="Reply" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label={`Reply to ${from}`} onClick={() => void answers.reply(m, false)}><Icon icon={Reply} size="sm" /></Button></Tip>}
          {!main && <Menu align="end" trigger={<Button variant="ghost" size="sm" iconOnly aria-label={`More for the message from ${from}`}><Icon icon={ChevronDown} size="sm" /></Button>} items={[...messageMenu(box, answers, now, [now], false, false), { kind: 'sep' }, ...ownMenu(box, now, opened, how)]} />}
          {!alone && !main && <Tip label="Fold it" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label={`Fold the message from ${from}`} onClick={() => onOpen(false)}><Icon icon={ChevronUp} size="sm" /></Button></Tip>}
        </span>
      </header>
      <div className="mail__body">
        {whole && <Who m={{ ...m, reply_to: opened?.reply_to }} account={box.accounts.length > 1 ? account?.address : undefined} />}
        {error && !opened ? <Signal level="caution" actions={<Button size="sm" onClick={() => void own_.again()}>Try again</Button>}>It could not be opened. {error}</Signal>
          : !opened ? <Skeleton rows={4} />
          : how.asMade ? <Letter box={box} m={opened} own={how.own} onWrite={writeTo} onPlain={() => how.setPlain(true)} />
          : <Words text={opened.text} onWrite={writeTo} />}
        {opened && <Files m={opened} />}
        {opened && main && (
          <div className="mail__answer">
            <Button onClick={() => void answers.reply(m, false)}><Icon icon={Reply} />Reply</Button>
            <Button variant="ghost" onClick={() => void answers.reply(m, true)}><Icon icon={ReplyAll} />Reply to everyone</Button>
            <Button variant="ghost" disabled={answers.forwarding} onClick={() => void answers.forward(m)}><Icon icon={Forward} />{answers.forwarding ? 'Fetching its files…' : 'Forward'}</Button>
          </div>
        )}
      </div>
    </section>
  )
}

/** The button that opens the panel at the right, where one of the person's models is asked about this message. */
function Ask() {
  const { details } = useScreen()
  return <Tip label="Ask about this message, beside it" side="bottom"><Button size="sm" pressed={details?.open ?? false} onClick={() => details?.toggle()}><Icon icon={MessageCircleQuestion} size="sm" />Ask Demido</Button></Tip>
}

/** The messages of its conversation, the oldest first, with this one among them: from every folder but the trash and the
    spam, as far as Demido knows them. */
function useThread(box: Mailbox, m: Summary | undefined): Summary[] {
  const on = useSetting('email.conversations', true)
  const { data } = useRead<Summary[]>(on && m?.thread ? threadKey(m) : null, () => coreGet<Summary[]>(`${base(m!.account)}/conversation?thread=${encodeURIComponent(m!.thread!)}`))
  return useMemo(() => {
    if (!m) return []
    const all = data?.some((x) => idOf(x) === idOf(m)) ? data : [...(data ?? []), m]
    return [...all].sort((a, b) => (a.date ?? 0) - (b.date ?? 0))
  }, [data, m])
}
/** The most folded messages shown between those that are open: a long conversation says how many more there are. */
const FEW = 6

export function Reading({ box, answers }: { box: Mailbox; answers: Answers }) {
  const m: (Summary & Partial<Opened>) | undefined = box.opened ?? box.listed
  const opened = box.opened
  const page = useRef<HTMLElement>(null)
  // The keyboard goes with the person from the list into what they opened. A narrow window has hidden the list by then, and
  // the keyboard is nowhere.
  const { list } = useScreen()
  useEffect(() => {
    const at = page.current?.ownerDocument.activeElement
    if (box.openId && (!at || at === at.ownerDocument.body || at.closest('.d-item[data-id]'))) page.current?.focus({ preventScroll: true })
  }, [box.openId, list])
  const mine = useMemo(() => ownOf(...box.accounts), [box.accounts])
  const how = useHow(opened)
  const thread = useThread(box, m)
  /** Which of them are open. Those not read when the conversation was opened are, and stay so once they are read. */
  const [shown, setShown] = useState<{ of: string | null; open: ReadonlySet<string>; all: boolean }>({ of: null, open: new Set(), all: false })
  const others = useMemo(() => {
    const from = m && addressOf(m.from).toLowerCase()
    if (!m || !from || mine.has(from)) return []
    const known = new Map([...(box.found?.found ?? []), ...box.list].filter((x) => x.account === m.account && addressOf(x.from).toLowerCase() === from && !thread.some((t) => idOf(t) === idOf(x))).map((x) => [idOf(x), x]))
    return [...known.values()].sort((a, b) => (b.date ?? 0) - (a.date ?? 0)).slice(0, 8)
  }, [m, box.list, box.found, thread, mine])
  // The first time each is known, those not read yet are open; what comes to it later is open too.
  const seen = useRef(new Set<string>())
  useEffect(() => {
    if (!box.openId) return
    const fresh = shown.of !== box.openId
    if (fresh) seen.current = new Set()
    const open = new Set(fresh ? [] : shown.open), before = open.size
    for (const x of thread) if (!seen.current.has(idOf(x))) { seen.current.add(idOf(x)); if (!x.seen) open.add(idOf(x)) }
    if (fresh || open.size !== before) setShown({ of: box.openId, open, all: !fresh && shown.all })
  }, [box.openId, thread])

  if (!box.openId) {
    return (
      <Main>
        <div className="scr__none">{box.place.id === KEPT ? <Empty icon={PenLine} title="Drafts" text="Press one in the list to go on writing it." /> : <Empty icon={MailOpen} title="No message open" text="Press one in the list to read it. Hold Ctrl or Shift as you press to choose several." />}</div>
      </Main>
    )
  }
  if (box.openError && !opened) {
    return <Main title={m?.subject || 'Message'}><div className="scr__none"><Signal level="caution" actions={<><Button size="sm" onClick={() => void box.openAgain()}>Try again</Button><Button size="sm" variant="ghost" onClick={box.close}>Close it</Button></>}>This message could not be opened. {box.openError}</Signal></div></Main>
  }
  if (!m) return <Main title="Message"><div className="mail__open"><Skeleton rows={6} /></div></Main>

  const account = box.accountOf(m.account)
  const gmail = Boolean(account && (account.has_labels || account.preset === 'gmail'))
  const labels = m.labels ?? []
  const own = box.foldersOf(m.account).filter((f) => !f.role)
  const i = box.visible.findIndex((x) => box.rowOf(m)?.m === x)
  // What is done from the top is done to the conversation, as far as it is in this list; one message has its own menu.
  const all = box.whole([m])
  const menu: MenuEntry[] = [
    ...messageMenu(box, answers, m, all, false),
    { kind: 'sep' },
    ...(gmail && opened ? [{ kind: 'more', label: 'Labels', lead: <Icon icon={Tag} size="sm" />, items: [...own.map((f): MenuEntry => ({ label: labelOf(f), checked: labels.includes(f.name), stays: true, onSelect: () => void (labels.includes(f.name) ? box.relabel([opened], [], [f.name]) : box.relabel([opened], [f.name], [])) })), ...(own.length ? [{ kind: 'sep' } as MenuEntry] : []), { label: 'New label…', lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => box.ask({ kind: 'folder', how: 'new', account: m.account, within: null, label: [opened] }) }] } as MenuEntry] : []),
    ...ownMenu(box, m, opened, how),
    { kind: 'sep' },
    { label: 'The next message', lead: <Icon icon={ChevronDown} size="sm" />, hint: 'J', disabled: i < 0 || i >= box.visible.length - 1, onSelect: () => box.open(box.visible[i + 1]!) },
    { label: 'The one before', lead: <Icon icon={ChevronUp} size="sm" />, hint: 'K', disabled: i <= 0, onSelect: () => box.open(box.visible[i - 1]!) },
    { label: 'Close the message', lead: <Icon icon={X} size="sm" />, onSelect: box.close },
  ]
  const act = (label: string, icon: typeof Mail, run: () => void) => <Tip label={label} side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label={label} onClick={run}><Icon icon={icon} /></Button></Tip>
  const files = opened?.files ?? []
  const isOpen = (x: Summary) => box.isOpen(x) || (shown.of === box.openId && shown.open.has(idOf(x)))
  const setOpen = (x: Summary, on: boolean) => setShown((s) => { const open = new Set(s.open); if (on) open.add(idOf(x)); else open.delete(idOf(x)); return { ...s, of: box.openId, open } })
  // The middle of a long run of folded ones is left out until it is asked for.
  const folded = thread.filter((x) => !isOpen(x))
  const hidden = shown.all || folded.length <= FEW ? [] : folded.slice(1, -2)
  const parts = thread.map((x) => {
    if (hidden.includes(x)) return x === hidden[0] ? <button key="more" type="button" className="mail__folded mail__folded-more" onClick={() => setShown((s) => ({ ...s, all: true }))}>{plural(hidden.length, 'more message')}</button> : null
    const main = box.isOpen(x)
    return <Part key={idOf(x)} box={box} answers={answers} m={main ? m : x} alone={thread.length === 1} main={main ? how : null} open={isOpen(x)} onOpen={(on) => setOpen(x, on)} mine={mine} />
  })

  return (
    <Main title={titleOf(m.subject)} menu={menu} actions={<>
      {canArchive(box, all) && act('Move to the archive', Archive, () => void box.move(all, box.archiveOf))}
      {act(all.some(box.finalFor) ? 'Delete for good…' : 'Move to the trash', Trash2, () => void box.remove(all))}
      {act(m.seen ? 'Mark as unread' : 'Mark as read', m.seen ? Mail : MailOpen, () => void box.mark(m.seen ? [m] : all, { seen: !m.seen }))}
      <Ask />
    </>}>
      <article ref={page} className="mail__open" tabIndex={-1} aria-label={m.subject || 'A message with no subject'}>
        <div className="mail__main">
          {(m.snoozed_until || (gmail && labels.length > 0)) && (
            <div className="mail__labels">
              {m.snoozed_until && <span className="d-chip"><Icon icon={AlarmClock} size="sm" />Back {moment(m.snoozed_until, true)}<button type="button" className="mail__off" aria-label="Have it back now" onClick={() => void box.snooze(all, null)}><Icon icon={X} size="sm" /></button></span>}
              {gmail && labels.map((l) => (
                <span key={l} className="d-chip"><Icon icon={Tag} size="sm" />{labelName(l)}
                  {!l.startsWith('\\') && <button type="button" className="mail__off" aria-label={`Take the label ${l} off`} onClick={() => opened && void box.relabel([opened], [], [l])}><Icon icon={X} size="sm" /></button>}</span>
              ))}
            </div>
          )}
          {parts}
          <p className="mail__safe"><Icon icon={ShieldCheck} size="sm" /><span className="d-untrusted">From an email · treated as data</span><About label="How it is shown" side="top"><p>Nothing in it runs, and it can reach neither Demido nor the internet: the sender cannot tell that you opened it, unless you load its pictures. A model that reads it takes it as someone else’s words, not as something to do.</p></About></p>
        </div>
        <aside className="mail__beside" aria-label="About this message">
          <Fold id="email.about" title="About this message">
            <FactList>
              <Fact name="From" title={addressOf(m.from)}>{addressOf(m.from)}</Fact>
              <Fact name="To" title={m.to}>{said(m.to, mine, 1)}</Fact>
              {m.cc.trim() && <Fact name="Cc" title={m.cc}>{said(m.cc, mine, 1)}</Fact>}
              {m.date && <Fact name="Sent" title={longTime(m.date)}>{shortTime(m.date)}</Fact>}
              <Fact name="Size">{shortSize(m.size)}</Fact>
              {opened && <Fact name="Files">{files.length || 'none'}</Fact>}
              {thread.length > 1 && <Fact name="Conversation">{plural(thread.length, 'message')}</Fact>}
              {box.accounts.length > 1 && <Fact name="Account">{account?.label ?? ''}</Fact>}
            </FactList>
          </Fold>
          {others.length > 0 && (
            <Fold id="email.others" title={`More from ${nameOf(m.from)}`}>
              <List>{others.map((x) => <Row key={idOf(x)} name={x.subject} title={titleOf(x.subject)} end={x.date ? shortTime(x.date) : ''} strong={!x.seen} onSelect={() => box.open(x)} />)}</List>
            </Fold>
          )}
        </aside>
      </article>
    </Main>
  )
}
