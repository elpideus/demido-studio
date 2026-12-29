/* A message, read (DECISIONS Y9): as text, so none of its pictures is loaded and whoever sent it cannot tell that it was
   opened. Over and under it, folded, are the others of its conversation; what it quotes is folded too. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { Archive, ChevronDown, ChevronRight, ChevronUp, Copy, Download, Forward, Mail, MailOpen, MessageCircleQuestion, PenLine, Reply, ReplyAll, ShieldCheck, Star, Tag, Trash2, X } from 'lucide-react'
import { useRead } from '@/data/read'
import { About, Button, Empty, Icon, Signal, Skeleton, Tip, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { daysAgo, longTime, plural, shortSize, shortTime } from '@/ui/format'
import { Face, Fact, FactList, Fold, List, Row } from '@/ui/list'
import { Main, useScreen } from '@/ui/screen'
import type { Answers } from './answer'
import { Files } from './files'
import { canArchive, messageMenu } from './list'
import { listKey, readList, type Mailbox } from './mailbox'
import { addressOf, idOf, labelName, labelOf, linked, nameOf, people, pieces, titleOf, together, type Opened, type Summary } from './words'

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

/** Another message of the conversation, on one line. */
function Folded({ box, m, mine }: { box: Mailbox; m: Summary; mine: ReadonlySet<string> }) {
  const folder = box.foldersOf(m.account).find((f) => f.name === m.folder)
  return (
    <button type="button" className="mail__folded" data-strong={m.seen ? undefined : ''} onClick={() => box.open(m)}>
      <Face name={nameOf(m.from)} seed={addressOf(m.from)} size="sm" />
      <span className="mail__folded-who" dir="auto">{mine.has(addressOf(m.from).toLowerCase()) ? 'You' : nameOf(m.from)}</span>
      <span className="mail__folded-where">{folder && folder.name !== box.opened?.folder ? labelOf(folder) : ''}</span>
      {m.date && <time title={longTime(m.date)}>{shortTime(m.date)}</time>}
    </button>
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

/** The button that opens the panel at the right, where one of the person's models is asked about this message. */
function Ask() {
  const { details } = useScreen()
  return <Tip label="Ask about this message, beside it" side="bottom"><Button size="sm" pressed={details?.open ?? false} onClick={() => details?.toggle()}><Icon icon={MessageCircleQuestion} size="sm" />Ask Demido</Button></Tip>
}

export function Reading({ box, answers }: { box: Mailbox; answers: Answers }) {
  const m: (Summary & Partial<Opened>) | undefined = box.opened ?? box.listed
  const opened = box.opened
  const [whole, setWhole] = useState(false)
  const page = useRef<HTMLElement>(null)
  // The keyboard goes with the person from the list into what they opened. A narrow window has hidden the list by then, and
  // the keyboard is nowhere.
  const { list } = useScreen()
  useEffect(() => setWhole(false), [box.openId])
  useEffect(() => {
    const at = page.current?.ownerDocument.activeElement
    if (box.openId && (!at || at === at.ownerDocument.body || at.closest('.mail__row'))) page.current?.focus({ preventScroll: true })
  }, [box.openId, list])
  const mine = useMemo(() => new Set(box.accounts.map((a) => a.address.toLowerCase())), [box.accounts])
  // Its conversation may be in what was sent and what was put away, too.
  const other = (role: 'sent' | 'archive') => { const f = m && (role === 'sent' ? box.foldersOf(m.account).find((x) => x.role === 'sent') : box.archiveOf(m.account)); return f ? [{ account: m!.account, folder: f.name }] : [] }
  const sent = other('sent'), put = other('archive')
  const { data: sentIn } = useRead<Summary[]>(sent.length ? listKey(sent[0]!) : null, () => readList(sent))
  const { data: putIn } = useRead<Summary[]>(put.length ? listKey(put[0]!) : null, () => readList(put))
  const { conversation, others } = useMemo(() => {
    if (!m) return { conversation: [], others: [] }
    const pool = [...box.pool, ...(sentIn ?? []), ...(putIn ?? [])], from = addressOf(m.from).toLowerCase()
    const some = new Map(pool.filter((x) => x.account === m.account && idOf(x) !== idOf(m) && addressOf(x.from).toLowerCase() === from).map((x) => [idOf(x), x]))
    return { conversation: together(m, pool, mine), others: mine.has(from) ? [] : [...some.values()].sort((a, b) => (b.date ?? 0) - (a.date ?? 0)).slice(0, 8) }
  }, [m, box.list, box.found, sentIn, putIn, mine])

  if (!box.openId) {
    return (
      <Main>
        <div className="mail__none">{box.drafts ? <Empty icon={PenLine} title="Drafts" text="Press one in the list to go on writing it." /> : <Empty icon={MailOpen} title="No message open" text="Press one in the list to read it. Hold Ctrl or Shift as you press to choose several." />}</div>
      </Main>
    )
  }
  if (box.openError && !opened) {
    return <Main title={m?.subject || 'Message'}><div className="mail__none"><Signal level="caution" actions={<><Button size="sm" onClick={() => void box.openAgain()}>Try again</Button><Button size="sm" variant="ghost" onClick={box.close}>Close it</Button></>}>This message could not be opened. {box.openError}</Signal></div></Main>
  }
  if (!m) return <Main title="Message"><div className="mail__open"><Skeleton rows={6} /></div></Main>

  const account = box.accountOf(m.account)
  const gmail = Boolean(account && (account.has_labels || account.preset === 'gmail'))
  const labels = m.labels ?? []
  const own = box.foldersOf(m.account).filter((f) => !f.role)
  const i = box.visible.findIndex((x) => idOf(x) === box.openId)
  const text = opened?.text ?? ''
  const save = () => {
    const a = document.createElement('a')
    const url = URL.createObjectURL(new Blob([`From: ${m.from}\nTo: ${m.to}\n${m.cc ? `Cc: ${m.cc}\n` : ''}Date: ${m.date ? longTime(m.date) : ''}\nSubject: ${m.subject}\n\n${text}`], { type: 'text/plain' }))
    a.href = url; a.download = `${(m.subject || 'message').replace(/[\\/:*?"<>|]+/g, ' ').slice(0, 80).trim()}.txt`; a.click()
    setTimeout(() => URL.revokeObjectURL(url), 1000)
  }
  const menu: MenuEntry[] = [
    ...messageMenu(box, answers, [m], false),
    { kind: 'sep' },
    ...(gmail && opened ? [{ kind: 'more', label: 'Labels', lead: <Icon icon={Tag} size="sm" />, disabled: !own.length, items: own.map((f) => ({ label: labelOf(f), checked: labels.includes(f.name), stays: true, onSelect: () => void (labels.includes(f.name) ? box.relabel(opened, [], [f.name]) : box.relabel(opened, [f.name], [])) })) } as MenuEntry] : []),
    { label: 'Copy the text', lead: <Icon icon={Copy} size="sm" />, disabled: !text, onSelect: () => void copyText(text) },
    { label: 'Save it as a text file', lead: <Icon icon={Download} size="sm" />, disabled: !opened, onSelect: save },
    { kind: 'sep' },
    { label: 'The next message', lead: <Icon icon={ChevronDown} size="sm" />, hint: 'J', disabled: i < 0 || i >= box.visible.length - 1, onSelect: () => box.open(box.visible[i + 1]!) },
    { label: 'The one before', lead: <Icon icon={ChevronUp} size="sm" />, hint: 'K', disabled: i <= 0, onSelect: () => box.open(box.visible[i - 1]!) },
    { label: 'Close the message', lead: <Icon icon={X} size="sm" />, onSelect: box.close },
  ]
  const act = (label: string, icon: typeof Mail, run: () => void) => <Tip label={label} side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label={label} onClick={run}><Icon icon={icon} /></Button></Tip>
  const before = conversation.filter((x) => (x.date ?? 0) <= (m.date ?? 0)), after = conversation.filter((x) => (x.date ?? 0) > (m.date ?? 0))
  const writeTo = (to: string) => answers.write({ to, account: m.account })
  const files = opened?.files ?? []

  return (
    <Main title={titleOf(m.subject)} menu={menu} actions={<>
      {canArchive(box, [m]) && act(`Move to ${labelOf(box.archiveOf(m.account)!)}`, Archive, () => void box.move([m], box.archiveOf))}
      {act(box.finalFor(m) ? 'Delete for good…' : 'Move to the trash', Trash2, () => void box.remove([m]))}
      {act(m.seen ? 'Mark as unread' : 'Mark as read', m.seen ? Mail : MailOpen, () => void box.mark([m], { seen: !m.seen }))}
      <Ask />
    </>}>
      <article ref={page} className="mail__open" tabIndex={-1} aria-label={m.subject || 'A message with no subject'}>
        <div className="mail__main">
          {gmail && labels.length > 0 && (
            <div className="mail__labels" aria-label="Gmail labels">
              {labels.map((l) => (
                <span key={l} className="d-chip"><Icon icon={Tag} size="sm" />{labelName(l)}
                  {!l.startsWith('\\') && <button type="button" className="mail__off" aria-label={`Take the label ${l} off`} onClick={() => opened && void box.relabel(opened, [], [l])}><Icon icon={X} size="sm" /></button>}</span>
              ))}
            </div>
          )}
          {before.map((x) => <Folded key={idOf(x)} box={box} m={x} mine={mine} />)}
          <section className="mail__one">
            <header className="mail__head">
              <Face name={nameOf(m.from)} seed={addressOf(m.from)} />
              <div className="mail__from">
                <p><b dir="auto">{nameOf(m.from) || '(no sender)'}</b>{nameOf(m.from) !== addressOf(m.from) && <span className="mail__address">{addressOf(m.from)}</span>}</p>
                <button type="button" className="mail__to" aria-expanded={whole} onClick={() => setWhole(!whole)}><span dir="auto">to {said(m.to, mine)}{m.cc.trim() && `, cc ${said(m.cc, mine, 1)}`}</span><Icon icon={ChevronDown} size="sm" /></button>
              </div>
              {m.date && <time title={longTime(m.date)}>{daysAgo(m.date) === 0 ? shortTime(m.date) : `${shortTime(m.date)}, ${longTime(m.date).split(' at ')[1]}`}</time>}
              <Tip label={m.flagged ? 'Remove the star' : 'Star'} side="bottom"><Button variant="ghost" size="sm" iconOnly pressed={m.flagged} className="mail__star" aria-label={m.flagged ? 'Remove the star' : 'Star'} onClick={() => void box.mark([m], { flagged: !m.flagged })}><Icon icon={Star} size="sm" /></Button></Tip>
            </header>
            <div className="mail__body">
              {whole && <Who m={m} account={box.accounts.length > 1 ? account?.address : undefined} />}
              {opened ? <Words text={text} onWrite={writeTo} /> : <Skeleton rows={4} />}
              {opened && <Files m={opened} />}
              {opened && (
                <div className="mail__answer">
                  <Button onClick={() => void answers.reply(m, false)}><Icon icon={Reply} />Reply</Button>
                  <Button variant="ghost" onClick={() => void answers.reply(m, true)}><Icon icon={ReplyAll} />Reply to everyone</Button>
                  <Button variant="ghost" disabled={answers.forwarding} onClick={() => void answers.forward(m)}><Icon icon={Forward} />{answers.forwarding ? 'Fetching its files…' : 'Forward'}</Button>
                </div>
              )}
              <p className="mail__safe"><Icon icon={ShieldCheck} size="sm" /><span className="d-untrusted">From an email · treated as data</span><About label="How it is shown" side="top"><p>It is shown as text: its pictures are not loaded, so the sender cannot tell that you opened it. A model that reads it takes it as someone else’s words, not as something to do.</p></About></p>
            </div>
          </section>
          {after.map((x) => <Folded key={idOf(x)} box={box} m={x} mine={mine} />)}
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
