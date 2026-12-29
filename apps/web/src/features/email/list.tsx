/* The middle of Email: the messages of what is open at the left, or the drafts kept in Demido. */
import { useMemo, useRef, type KeyboardEvent, type MouseEvent } from 'react'
import { Archive, ArrowDownWideNarrow, CheckCheck, Copy, Ellipsis, FolderInput, Forward, Globe, Inbox, Mail, MailOpen, Mails, PenLine, RefreshCw, Reply, ReplyAll, SearchX, Star, Trash2, User, X } from 'lucide-react'
import { Button, cx, Empty, Icon, Menu, Signal, Skeleton, Tip, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { dayGroup, longTime, plural, shortTime } from '@/ui/format'
import { Face, Find, Group, List, Row, Some } from '@/ui/list'
import { Mid, useScreen } from '@/ui/screen'
import type { Answers } from './answer'
import { SORTS, type KeptHere, type Mailbox, type Sort } from './mailbox'
import { addressOf, iconOf, idOf, labelOf, nameOf, namesOf, titleOf, type Folder, type Summary } from './words'

/** Where messages may be moved to: the folders of their account; of several accounts, the places all of them have. */
export function moveEntries(box: Mailbox, ms: Summary[]): MenuEntry[] {
  const accounts = [...new Set(ms.map((m) => m.account))]
  const entry = (f: Folder, to: (account: string) => Folder | null): MenuEntry => ({ label: labelOf(f), lead: <Icon icon={iconOf(f)} size="sm" />, onSelect: () => void box.move(ms, to) })
  if (accounts.length === 1) return box.foldersOf(accounts[0]!).filter((f) => ms.some((m) => m.folder !== f.name)).map((f) => entry(f, () => f))
  return ['inbox', 'archive', 'junk', 'trash'].filter((role) => accounts.every((a) => box.foldersOf(a).some((f) => f.role === role))).map((role) => entry({ name: role, role }, (a) => box.foldersOf(a).find((f) => f.role === role) ?? null))
}
const canMove = (box: Mailbox, ms: Summary[]) => ms.every((m) => box.accountOf(m.account)?.incoming !== 'pop3')
/** Whether these can go to the archive: their account has one, and they are not in it. */
export const canArchive = (box: Mailbox, ms: Summary[]) => ms.some((m) => { const to = box.archiveOf(m.account); return to && to.name !== m.folder })

/** What can be done with one message, or with several. */
export function messageMenu(box: Mailbox, answers: Answers, ms: Summary[], inList = true): MenuEntry[] {
  const m = ms[0]!, one = ms.length === 1
  const unread = ms.some((x) => !x.seen), plain = ms.some((x) => !x.flagged)
  const moves = canMove(box, ms) ? moveEntries(box, ms) : []
  return [
    ...(one && inList ? [{ label: 'Open', lead: <Icon icon={MailOpen} size="sm" />, onSelect: () => box.open(m) }] : []),
    ...(one ? [
      { label: 'Reply', lead: <Icon icon={Reply} size="sm" />, onSelect: () => void answers.reply(m, false) },
      { label: 'Reply to everyone', lead: <Icon icon={ReplyAll} size="sm" />, onSelect: () => void answers.reply(m, true) },
      { label: 'Forward', lead: <Icon icon={Forward} size="sm" />, onSelect: () => void answers.forward(m) },
      { kind: 'sep' } as MenuEntry,
    ] : [{ kind: 'label', label: `${ms.length} chosen` } as MenuEntry]),
    { label: unread ? 'Mark as read' : 'Mark as unread', lead: <Icon icon={unread ? MailOpen : Mail} size="sm" />, onSelect: () => void box.mark(ms, { seen: unread }) },
    { label: plain ? 'Star' : 'Remove the star', lead: <Icon icon={Star} size="sm" />, onSelect: () => void box.mark(ms, { flagged: plain }) },
    ...(canArchive(box, ms) ? [{ label: `Move to ${labelOf(box.archiveOf(m.account) ?? { name: 'Archive', role: 'archive' })}`, lead: <Icon icon={Archive} size="sm" />, onSelect: () => void box.move(ms, box.archiveOf) }] : []),
    ...(moves.length ? [{ kind: 'more', label: 'Move to', lead: <Icon icon={FolderInput} size="sm" />, items: moves } as MenuEntry] : []),
    ...(one && inList ? [{ label: box.chosen.has(idOf(m)) ? 'Leave out of the chosen' : 'Choose, with others', lead: <Icon icon={CheckCheck} size="sm" />, onSelect: () => box.choose(m) }] : []),
    { kind: 'sep' },
    ...(one ? [
      { label: 'Find all from this sender', lead: <Icon icon={User} size="sm" />, onSelect: () => { box.setQ(addressOf(m.from)); void box.lookFor(addressOf(m.from)) } },
      { label: 'Copy the sender’s address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(addressOf(m.from)) },
      { label: 'Copy the subject', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(m.subject) },
      { kind: 'sep' } as MenuEntry,
    ] : []),
    { label: ms.some(box.finalFor) ? 'Delete for good…' : 'Move to the trash', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => void box.remove(ms) },
  ]
}

function Message({ box, answers, m }: { box: Mailbox; answers: Answers; m: Summary }) {
  const id = idOf(m), on = box.chosen.has(id)
  const folder = box.foldersOf(m.account).find((f) => f.name === m.folder)
  const mine = folder?.role === 'sent' || folder?.role === 'drafts'
  const who = mine ? `To: ${namesOf(m.to) || 'nobody'}` : nameOf(m.from) || '(no sender)'
  // Which mailbox or folder it is of, where several are shown as one.
  const of = box.found?.everywhere ? labelOf(folder ?? { name: m.folder, role: null }) : box.one ? null : box.accountOf(m.account)?.label
  return (
    <div className="mail__row" data-id={id} data-chosen={on ? '' : undefined}>
      <Row name={who} title={who} sub={titleOf(m.subject)} end={m.date ? <time dateTime={new Date(m.date).toISOString()} title={longTime(m.date)}>{shortTime(m.date)}</time> : ''} strong={!m.seen} current={box.openId === id}
        lead={<Face name={mine ? nameOf(m.to) : nameOf(m.from)} seed={addressOf(mine ? m.to : m.from)} />}
        badge={(of || m.flagged || !m.seen) && <span className="mail__signs">{of && <span className="mail__of" title={of}>{of}</span>}{m.flagged && <Icon icon={Star} size="sm" label="Starred" />}{!m.seen && <i className="mail__new" role="img" aria-label="Not read" />}</span>}
        onSelect={() => box.open(m)} menu={messageMenu(box, answers, on && box.picked.length > 1 ? box.picked : [m])} menuLabel={`More for ${who}, ${titleOf(m.subject)}`} />
      <input type="checkbox" className="d-checkbox mail__pick" tabIndex={-1} aria-label={`Choose “${titleOf(m.subject)}”`} checked={on} onChange={() => {}} onClick={(e) => (e.shiftKey ? box.chooseTo(m) : box.choose(m))} />
    </div>
  )
}

/** In the place of the search box while messages are chosen: what can be done with them. */
function Chosen({ box, answers }: { box: Mailbox; answers: Answers }) {
  const ms = box.picked, unread = ms.some((m) => !m.seen)
  const all = ms.length === box.visible.length
  const act = (label: string, icon: typeof Mail, run: () => void) => <Tip label={label} side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label={label} onClick={run}><Icon icon={icon} /></Button></Tip>
  return (
    <div className="mail__chosen" role="toolbar" aria-label="What to do with the messages chosen">
      {act('Choose none', X, () => box.setChosen([]))}
      <span className="mail__chosen-n" aria-live="polite">{ms.length} chosen</span>
      {act(unread ? 'Mark them read' : 'Mark them unread', unread ? MailOpen : Mail, () => void box.mark(ms, { seen: unread }))}
      {canArchive(box, ms) && act('Move them to the archive', Archive, () => void box.move(ms, box.archiveOf))}
      {act(ms.some(box.finalFor) ? 'Delete them for good…' : 'Move them to the trash', Trash2, () => void box.remove(ms))}
      <Menu align="end" trigger={<Button variant="ghost" size="sm" iconOnly aria-label="More for the chosen"><Icon icon={Ellipsis} /></Button>}
        items={[{ label: all ? 'Choose none' : `Choose all ${box.visible.length}`, lead: <Icon icon={CheckCheck} size="sm" />, onSelect: () => box.setChosen(all ? [] : box.visible.map(idOf)) }, { kind: 'sep' }, ...messageMenu(box, answers, ms)]} />
    </div>
  )
}

/** What the list is of, when that is not simply the folder: found, or filtered. */
function Said({ box }: { box: Mailbox }) {
  const { found, q, searching, place } = box
  const pop = place.sources.length > 0 && place.sources.every((s) => box.accountOf(s.account)?.incoming === 'pop3')
  const wide = () => { box.setEverywhere(true); void box.lookFor(q || found?.words, true) }
  if (searching) return <p className="mail__said" role="status">Searching {box.everywhere ? 'everywhere' : place.label}…</p>
  if (found) return <p className="mail__said" role="status"><span>{found.found.length ? `${found.found.length} found` : 'Nothing found'} {found.everywhere ? 'everywhere' : `in ${place.label}`}</span>{!found.everywhere && <button type="button" className="app-link" onClick={wide}>Everywhere</button>}<button type="button" className="app-link" onClick={box.stopSearch}>Show all</button></p>
  if (q.trim()) return (
    <button type="button" className="mail__look" onClick={() => void box.lookFor()}>
      <Icon icon={Globe} size="sm" /><span>{pop ? 'Search all that is kept' : box.everywhere ? 'Search every folder' : 'Search on the server'}</span><kbd className="d-kbd">Enter</kbd>
    </button>
  )
  if (box.unread || box.starred) return <p className="mail__said"><span>Only {[box.unread && 'unread', box.starred && 'starred'].filter(Boolean).join(' and ')}</span><button type="button" className="app-link" onClick={() => { box.setUnread(false); box.setStarred(false) }}>Show all</button></p>
  return null
}

type Line = { head: string } | { m: Summary }
export function Messages({ box, answers }: { box: Mailbox; answers: Answers }) {
  const { size } = useScreen()
  const { visible, place, reading } = box
  const byDay = box.sort === 'newest' || box.sort === 'oldest'
  const lines = useMemo(() => visible.flatMap((m, i): Line[] => {
    const day = dayGroup(m.date ?? 0)
    return byDay && (i === 0 || dayGroup(visible[i - 1]!.date ?? 0) !== day) ? [{ head: day }, { m }] : [{ m }]
  }), [visible, byDay])
  const holder = useRef<HTMLDivElement>(null)
  const messageAt = (el: EventTarget | null) => { const id = (el as Element | null)?.closest<HTMLElement>('.mail__row')?.dataset.id; return id ? box.visible.find((m) => idOf(m) === id) : undefined }
  const rowOf = (m: Summary | undefined) => (m ? holder.current?.querySelector<HTMLElement>(`.mail__row[data-id="${CSS.escape(idOf(m))}"] .d-row`) : null)

  // Ctrl and Shift choose, as in every list; a plain press opens.
  const press = (e: MouseEvent) => {
    if (!(e.shiftKey || e.ctrlKey || e.metaKey) || !(e.target as Element).closest('.d-row')) return
    const m = messageAt(e.target)
    if (!m) return
    e.preventDefault(); e.stopPropagation()
    if (e.shiftKey) box.chooseTo(m); else box.choose(m)
  }
  const keys = (e: KeyboardEvent) => {
    if (!(e.target as Element).matches('.d-row')) return
    const m = messageAt(e.target)
    if (!m || e.altKey) return
    const used = () => { e.preventDefault(); e.stopPropagation() }
    const i = visible.indexOf(m)
    if (e.key === ' ' && !e.ctrlKey) { used(); if (e.shiftKey) box.chooseTo(m); else box.choose(m) }
    else if (e.shiftKey && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
      const next = visible[i + (e.key === 'ArrowDown' ? 1 : -1)]
      used()
      if (next) { box.setChosen([...box.chosen, idOf(m), idOf(next)]); rowOf(next)?.focus() }
    }
    else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') { used(); box.setChosen(visible.map(idOf)) }
    else if (e.key === 'Escape' && box.chosen.size) { used(); box.setChosen([]) }
    else if (e.key === 'Delete') {
      used()
      const some = box.picked.length ? box.picked : [m]
      // The keyboard goes on from the one after those that go.
      const next = visible.slice(i).find((x) => !some.includes(x)) ?? [...visible.slice(0, i)].reverse().find((x) => !some.includes(x))
      void box.remove(some).then(() => rowOf(next)?.focus())
    }
  }

  const sorts: MenuEntry = { kind: 'more', label: 'Sort', hint: SORTS[box.sort], lead: <Icon icon={ArrowDownWideNarrow} size="sm" />, items: (Object.keys(SORTS) as Sort[]).map((s) => ({ label: SORTS[s], checked: s === box.sort, onSelect: () => box.setSort(s) })) }
  const here = visible.filter((m) => !m.seen)
  return (
    <Mid label="Messages"
      find={box.picked.length ? <Chosen box={box} answers={answers} /> : (
        <Find value={box.q} onChange={box.setQ} onEnter={() => void box.lookFor()} label="Search mail" placeholder={`Search ${place.label}`} busy={box.searching}
          onClear={() => { box.setUnread(false); box.setStarred(false); box.setEverywhere(false) }}
          filters={[
            { heading: 'Show only' },
            { id: 'unread', label: 'Unread', icon: Mail, on: box.unread, toggle: () => box.setUnread(!box.unread) },
            { id: 'starred', label: 'Starred', icon: Star, on: box.starred, toggle: () => box.setStarred(!box.starred) },
            { heading: 'Where Enter searches' },
            { id: 'everywhere', label: 'In every folder', icon: Globe, on: box.everywhere, toggle: () => box.setEverywhere(!box.everywhere) },
          ]} />
      )}
      actions={!box.picked.length && <>
        <Tip label={reading ? 'Reading…' : 'Look for new mail'} side="bottom"><Button variant="ghost" size="sm" iconOnly className={cx(reading && 'mail__reading')} aria-label="Read again" disabled={reading} onClick={() => void box.askServer()}><Icon icon={RefreshCw} /></Button></Tip>
        <Menu align="end" trigger={<Button variant="ghost" size="sm" iconOnly aria-label="More for this list"><Icon icon={Ellipsis} /></Button>} items={[
          sorts,
          { label: 'Choose all', lead: <Icon icon={CheckCheck} size="sm" />, disabled: !visible.length, onSelect: () => box.setChosen(visible.map(idOf)) },
          { label: 'Mark all as read', lead: <Icon icon={MailOpen} size="sm" />, hint: here.length || undefined, disabled: !here.length, onSelect: () => void box.mark(here, { seen: true }) },
        ]} />
        {size !== 'wide' && <Tip label="Write" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="Write" onClick={() => answers.write({})}><Icon icon={PenLine} /></Button></Tip>}
      </>}>
      <Said box={box} />
      {box.error && <div className="mail__note"><Signal level="caution" actions={<Button size="sm" disabled={reading} onClick={() => void box.askServer()}>Try again</Button>}>New mail could not be read. {box.error}</Signal></div>}
      <div ref={holder} onClickCapture={press} onKeyDownCapture={keys} data-choosing={box.picked.length ? '' : undefined} className="mail__list">
        <List label="Messages">
          <Some of={lines} first={80}>{(l) => ('head' in l ? <Group key={`day-${l.head}`} label={l.head} /> : <Message key={idOf(l.m)} box={box} answers={answers} m={l.m} />)}</Some>
        </List>
      </div>
      {!visible.length && (box.searching || (!box.found && !box.q && (reading || !box.loaded) && !box.unread && !box.starred && !box.error) ? <Skeleton rows={7} lead />
        : box.found ? <Empty compact icon={SearchX} title="Nothing found" text={box.found.everywhere ? 'Try other words, or fewer of them.' : `Not in ${place.label}. It may be in another folder.`} action={!box.found.everywhere && <Button size="sm" onClick={() => { box.setEverywhere(true); void box.lookFor(box.found!.words, true) }}>Search everywhere</Button>} />
        : box.q ? <Empty compact icon={SearchX} title="Not among those listed" text="Press Enter to search on the server." />
        : box.unread || box.starred ? <Empty compact icon={box.unread ? MailOpen : Star} title={box.unread ? 'Everything is read' : 'Nothing starred here'} />
        : !box.error && <Empty compact icon={place.role === 'inbox' ? Inbox : Mails} title={`Nothing in ${place.label}`} />)}
      {!box.searching && box.more && !box.q && visible.length > 0 && <div className="mail__older"><Button size="sm" variant="ghost" disabled={reading} onClick={() => void box.askServer(true)}>{reading ? 'Reading…' : 'Show older mail'}</Button></div>}
    </Mid>
  )
}

/** The drafts Demido keeps (DECISIONS Y14): pressed, they are written on. */
export function Drafts({ box, answers }: { box: Mailbox; answers: Answers }) {
  const { size } = useScreen()
  const words = box.q.trim().toLocaleLowerCase()
  const some = box.kept.filter((d) => !words || `${d.to} ${d.subject} ${d.text}`.toLocaleLowerCase().includes(words))
  const row = (d: KeptHere) => {
    const who = d.to.trim() ? `To: ${namesOf(d.to)}` : 'To nobody yet'
    return (
      <Row key={d.id} name={who} title={who} sub={d.subject || d.text.trim().split('\n')[0] || '(no subject)'} end={<time title={longTime(d.updated_at)}>{shortTime(d.updated_at)}</time>} opens={false} lead={<Face name={nameOf(d.to)} seed={addressOf(d.to)} icon={d.to.trim() ? undefined : PenLine} />}
        badge={!box.one && <span className="mail__signs"><span className="mail__of">{box.accountOf(d.account)?.label}</span></span>}
        onSelect={() => answers.resume(d)} menu={[
          { label: 'Go on writing', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => answers.resume(d) },
          { kind: 'sep' },
          { label: 'Throw it away', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => void box.forgetKept(d) },
        ]} />
    )
  }
  return (
    <Mid label="Drafts" find={<Find value={box.q} onChange={box.setQ} label="Search drafts" />}
      actions={size !== 'wide' && <Tip label="Write" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="Write" onClick={() => answers.write({})}><Icon icon={PenLine} /></Button></Tip>}>
      <List label="Drafts">{some.map(row)}</List>
      {!some.length && (words ? <Empty compact icon={SearchX} title="No draft matches" /> : <Empty compact icon={PenLine} title="No drafts" text="Close a message you are writing and it is kept here, without its files." />)}
      {some.length > 0 && <p className="mail__said">{plural(some.length, 'draft')}, kept in Demido without their files.</p>}
    </Mid>
  )
}
