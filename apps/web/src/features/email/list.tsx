/* The middle of Email: the messages of what is open at the left, or the drafts kept in Demido. */
import { useMemo, useRef, type KeyboardEvent } from 'react'
import { AlarmClock, AlarmClockOff, AlertOctagon, AppWindow, Archive, ArrowDownWideNarrow, Ban, CheckCheck, Copy, Ellipsis, Filter, FolderInput, Forward, Globe, Inbox, Mail, MailOpen, Mails, MessagesSquare, Paperclip, PenLine, RefreshCw, Reply, ReplyAll, Search, SearchX, ShieldCheck, Star, Trash2, User, UserPlus, X } from 'lucide-react'
import { setSetting, setting, useSetting } from '@/data/settings'
import { Button, cx, Empty, Icon, Menu, Signal, Skeleton, Tip, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { dayGroup, dayMonth, longTime, moment, plural, shortTime } from '@/ui/format'
import { Face, Find, Group, List, Row, Some } from '@/ui/list'
import { Mid, useScreen } from '@/ui/screen'
import type { Answers } from './answer'
import { folderMenu } from './folders'
import { roleOf, SNOOZED, SORTS, type KeptHere, type Mailbox, type Sort, type To } from './mailbox'
import { hintOf, timeEntries } from './when'
import { addressOf, calledIn, iconOf, idOf, labelOf, nameOf, namesOf, ownOf, people, titleOf, voices, written, type Folder, type Row as Listed, type Summary } from './words'

/** Where messages may be moved to: the folders of their account; of several accounts, the places all of them have. */
export function moveTargets(box: Mailbox, ms: Summary[]): { folder: Folder; to: (account: string) => To | null }[] {
  const accounts = [...new Set(ms.map((m) => m.account))]
  if (accounts.length === 1) return box.foldersOf(accounts[0]!).filter((f) => f.role !== 'flagged' && ms.some((m) => m.folder !== f.name)).map((folder) => ({ folder, to: () => folder }))
  return ['inbox', 'archive', 'junk', 'trash'].filter((role) => accounts.every((a) => box.folderFor(a, role))).map((role) => ({ folder: { name: role, role }, to: (a) => box.folderFor(a, role) }))
}
/** The most folders a menu holds; more than that are searched for in a dialog. */
const IN_A_MENU = 12
function moveEntries(box: Mailbox, ms: Summary[]): MenuEntry[] {
  const all = moveTargets(box, ms)
  const some = all.length <= IN_A_MENU ? all : all.filter((t) => t.folder.role)
  return [
    ...some.map((t): MenuEntry => ({ label: labelOf(t.folder), lead: <Icon icon={iconOf(t.folder)} size="sm" />, onSelect: () => void box.move(ms, t.to) })),
    { kind: 'sep' },
    { label: 'Another folder…', hint: 'V', lead: <Icon icon={FolderInput} size="sm" />, onSelect: () => box.ask({ kind: 'move', ms }) },
  ]
}
const inWindows = () => setting('appearance.desktop', true)
const canMove = (box: Mailbox, ms: Summary[]) => ms.every((m) => !box.isPop(m.account))
/** Whether these can go to the archive: their account has one, and they are not in it. */
export const canArchive = (box: Mailbox, ms: Summary[]) => ms.some((m) => { const to = box.archiveOf(m.account); return to && to.name !== m.folder })
export const isJunk = (box: Mailbox, ms: Summary[]) => ms.every((m) => box.folderFor(m.account, 'junk')?.name === m.folder)

/** What can be done with a message and its conversation (`m`, the one that is answered), or with several (`m` is `null`). */
export function messageMenu(box: Mailbox, answers: Answers, m: Summary | null, ms: Summary[], inList = true, keys = !inList): MenuEntry[] {
  const unread = ms.some((x) => !x.seen), plain = ms.some((x) => !x.flagged), junk = isJunk(box, ms), moves = canMove(box, ms), from = m && people(m.from)[0]
  const put = ms.some((x) => x.snoozed_until)
  const mine = m && from && ownOf(...box.accounts).has(from.address.toLowerCase())
  // `keys`: it is the open message, which the letters are for. In the list a letter goes to a name.
  const key = (k: string) => (keys ? { hint: k } : {})
  return [
    ...(m && inList ? [{ label: 'Open', lead: <Icon icon={MailOpen} size="sm" />, onSelect: () => box.open(m) }] : []),
    ...(m && inWindows() ? [{ label: 'Open in a new window', lead: <Icon icon={AppWindow} size="sm" />, onSelect: () => box.openApart(m) }] : []),
    ...(m ? [
      { label: 'Reply', ...key('R'), lead: <Icon icon={Reply} size="sm" />, onSelect: () => void answers.reply(m, false) },
      { label: 'Reply to everyone', ...key('A'), lead: <Icon icon={ReplyAll} size="sm" />, onSelect: () => void answers.reply(m, true) },
      { label: 'Forward', ...key('F'), lead: <Icon icon={Forward} size="sm" />, onSelect: () => void answers.forward(m) },
      { kind: 'sep' } as MenuEntry,
    ] : [{ kind: 'label', label: `${plural(ms.length, 'message')} chosen` } as MenuEntry]),
    { label: unread ? 'Mark as read' : 'Mark as unread', ...key('U'), lead: <Icon icon={unread ? MailOpen : Mail} size="sm" />, onSelect: () => void box.mark(ms, { seen: unread }) },
    { label: plain ? 'Star' : 'Remove the star', ...key('S'), lead: <Icon icon={Star} size="sm" />, onSelect: () => void box.mark(plain && m ? [m] : ms, { flagged: plain }) },
    put ? { label: 'Have it back now', lead: <Icon icon={AlarmClockOff} size="sm" />, onSelect: () => void box.snooze(ms, null) }
      : { kind: 'more', label: 'Snooze', lead: <Icon icon={AlarmClock} size="sm" />, items: timeEntries((at) => void box.snooze(ms, at), () => box.ask({ kind: 'snooze', ms })) },
    ...(canArchive(box, ms) ? [{ label: 'Archive', ...key('E'), lead: <Icon icon={Archive} size="sm" />, onSelect: () => void box.move(ms, box.archiveOf) }] : []),
    ...(moves ? [{ kind: 'more', label: 'Move to', lead: <Icon icon={FolderInput} size="sm" />, items: moveEntries(box, ms) } as MenuEntry] : []),
    ...(m && inList ? [{ label: box.chosen.has(idOf(m)) ? 'Leave out of the chosen' : 'Choose, with others', lead: <Icon icon={CheckCheck} size="sm" />, onSelect: () => box.choose(m) }] : []),
    { kind: 'sep' },
    ...(m && from ? [{
      kind: 'more', label: mine ? 'You' : `${calledIn(from.name || from.address, 28)}`, lead: <Icon icon={User} size="sm" />, items: [
        { label: 'Find all their mail', lead: <Icon icon={Search} size="sm" />, onSelect: () => box.searchFor(`from:${from.address}`) },
        { label: 'Write to them', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => answers.write({ to: `${written(from)}, `, account: m.account }) },
        { label: 'Keep in my people…', lead: <Icon icon={UserPlus} size="sm" />, onSelect: () => box.ask({ kind: 'person', person: from }) },
        { label: 'Copy the address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(from.address) },
        { kind: 'sep' },
        { label: 'A rule for their mail…', lead: <Icon icon={Filter} size="sm" />, onSelect: () => box.ask({ kind: 'rule', rule: { from: from.address } }) },
        ...(mine ? [] : [{ label: 'Block them…', lead: <Icon icon={Ban} size="sm" />, danger: true, onSelect: () => box.ask({ kind: 'block', person: from, ms }) } as MenuEntry]),
      ],
    } as MenuEntry] : []),
    ...(moves && ms.every((x) => { const f = box.foldersOf(x.account).find((y) => y.name === x.folder); return f?.role !== 'sent' && f?.role !== 'drafts' }) ? [junk
      ? { label: 'Not spam', lead: <Icon icon={ShieldCheck} size="sm" />, onSelect: () => void box.move(ms, () => roleOf('inbox')) }
      : { label: 'It is spam', ...key('!'), lead: <Icon icon={AlertOctagon} size="sm" />, onSelect: () => void box.move(ms, () => roleOf('junk')) }] : []),
    { label: ms.some(box.finalFor) ? 'Delete for good…' : 'Move to the trash', ...(inList || keys ? { hint: 'Del' } : {}), lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => void box.remove(ms) },
  ]
}

/** What stands for a message in the list, apart from who and what about: said by their names to who does not see them. */
function Signs({ box, all, of }: { box: Mailbox; all: Summary[]; of: string | null | undefined }) {
  const some = (is: (m: Summary) => unknown) => all.some(is), back = all[0]!.back_at
  return (
    <span className="mail__signs">
      {of && <span className="mail__of" title={of}>{of}</span>}
      {back && !box.place.id.startsWith('~') && <Icon icon={AlarmClock} size="sm" label={`Snoozed until ${moment(back, true)}`} />}
      {some((m) => m.forwarded) && <Icon icon={Forward} size="sm" label="Forwarded" />}
      {some((m) => m.answered) && <Icon icon={Reply} size="sm" label="Answered" />}
      {some((m) => m.has_files) && <Icon icon={Paperclip} size="sm" label="With files" />}
      {some((m) => m.flagged) && <span className="mail__starred"><Icon icon={Star} size="sm" label="Starred" /></span>}
      {some((m) => !m.seen) && <i className="mail__new" role="img" aria-label="Not read" />}
    </span>
  )
}

/** What messages that are dragged are called, so that only they are taken where a folder is. They are remembered here: what
    a drag carries can be read only once it is let go. */
export const DRAGGED_MAIL = 'application/x-demido-mail'
export const carried: { ms: Summary[] } = { ms: [] }

function Message({ box, answers, row }: { box: Mailbox; answers: Answers; row: Listed }) {
  const { m, all } = row
  const id = idOf(m), on = box.chosen.has(id)
  const folder = box.foldersOf(m.account).find((f) => f.name === m.folder)
  const mine = folder?.role === 'sent' || folder?.role === 'drafts'
  const own = useMemo(() => ownOf(...box.accounts), [box.accounts])
  const who = mine ? `To: ${namesOf(m.to) || 'nobody'}` : all.length > 1 ? voices(all, own) : nameOf(m.from) || '(no sender)'
  // Which mailbox or folder it is of, where several are shown as one.
  const of = box.found?.everywhere || box.place.id === SNOOZED ? labelOf(folder ?? { name: m.folder, role: null }) : box.one ? null : box.accountOf(m.account)?.label
  // The one it is of is not said again where all are of it.
  const said = box.place.id === SNOOZED && folder?.role === 'inbox' ? null : of
  const time = box.place.id === SNOOZED && m.snoozed_until ? { at: m.snoozed_until, text: hintOf(m.snoozed_until) } : m.date ? { at: m.date, text: shortTime(m.date) } : null
  const unread = all.some((x) => !x.seen)
  const several = on && box.picked.length > 1 ? box.whole(box.picked) : null
  return (
    <div draggable={canMove(box, several ?? all)} onDragStart={(e) => { carried.ms = several ?? all; e.dataTransfer.setData(DRAGGED_MAIL, id); e.dataTransfer.effectAllowed = 'move' }} onDragEnd={() => { carried.ms = [] }}>
    <Row id={id} name={who} title={all.length > 1 ? <span className="mail__voices"><span dir="auto">{who}</span><small className="mail__many" title={`${all.length} messages`}>{all.length}</small></span> : who} sub={titleOf(m.subject)}
      end={time ? <time dateTime={new Date(time.at).toISOString()} title={longTime(time.at)}>{time.text}</time> : ''} strong={unread} current={all.some(box.isOpen)}
      lead={<Face name={mine ? nameOf(m.to) : nameOf(m.from)} seed={addressOf(mine ? m.to : m.from)} />}
      badge={<Signs box={box} all={all} of={said} />}
      onSelect={() => box.open(m)} onDoubleClick={() => inWindows() && box.openApart(m)} chosen={on} onChoose={(far) => (far ? box.chooseTo(m) : box.choose(m))}
      menu={several ? messageMenu(box, answers, null, several) : messageMenu(box, answers, m, all)} menuLabel={`More for ${who}, ${titleOf(m.subject)}`}>
      {m.preview !== null && m.preview !== undefined && <span className="mail__preview" dir="auto">{m.preview || 'No text'}</span>}
    </Row>
    </div>
  )
}

/** In the place of the search box while messages are chosen: what can be done with them. */
function Chosen({ box, answers }: { box: Mailbox; answers: Answers }) {
  const ms = box.whole(box.picked), unread = ms.some((m) => !m.seen)
  const all = box.picked.length === box.visible.length
  const act = (label: string, icon: typeof Mail, run: () => void) => <Tip label={label} side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label={label} onClick={run}><Icon icon={icon} /></Button></Tip>
  return (
    <div className="mail__chosen" role="toolbar" aria-label="What to do with the messages chosen">
      {act('Choose none', X, () => box.setChosen([]))}
      <span className="mail__chosen-n" aria-live="polite">{box.picked.length} chosen</span>
      {act(unread ? 'Mark them read' : 'Mark them unread', unread ? MailOpen : Mail, () => void box.mark(ms, { seen: unread }))}
      {canArchive(box, ms) && act('Move them to the archive', Archive, () => void box.move(ms, box.archiveOf))}
      {act(ms.some(box.finalFor) ? 'Delete them for good…' : 'Move them to the trash', Trash2, () => void box.remove(ms))}
      <Menu align="end" trigger={<Button variant="ghost" size="sm" iconOnly aria-label="More for the chosen"><Icon icon={Ellipsis} /></Button>}
        items={[{ label: all ? 'Choose none' : `Choose all ${box.visible.length}`, lead: <Icon icon={CheckCheck} size="sm" />, onSelect: () => box.setChosen(all ? [] : box.visible.map(idOf)) }, { kind: 'sep' }, ...messageMenu(box, answers, null, ms)]} />
    </div>
  )
}

/** What the list is of, when that is not simply the folder: found, or filtered. */
function Said({ box }: { box: Mailbox }) {
  const { found, q, searching, place } = box
  const pop = place.sources.length > 0 && place.sources.every((s) => box.isPop(s.account))
  const wide = () => { box.setEverywhere(true); void box.lookFor(q || found?.words, true) }
  if (searching) return <p className="mail__said" role="status">Searching {box.everywhere ? 'everywhere' : place.label}…</p>
  if (found) return <p className="mail__said" role="status"><span>{found.found.length ? `${found.whole ? '' : 'The newest '}${plural(found.found.length, 'message')}` : 'Nothing found'} {found.everywhere ? 'everywhere' : `in ${place.label}`}{found.back ? `, back to ${dayMonth(found.back)}` : ''}</span>{!found.everywhere && <button type="button" className="app-link" onClick={wide}>Everywhere</button>}<button type="button" className="app-link" onClick={box.stopSearch}>Show all</button></p>
  if (q.trim()) return (
    <button type="button" className="mail__look" onClick={() => void box.lookFor()}>
      <Icon icon={Globe} size="sm" /><span>{pop ? 'Search the whole mailbox' : box.everywhere ? 'Search every folder' : 'Search on the server'}</span><kbd className="d-kbd">Enter</kbd>
    </button>
  )
  if (box.unread || box.starred || box.withFiles) return <p className="mail__said"><span>Only {[box.unread && 'unread', box.starred && 'starred', box.withFiles && 'with files'].filter(Boolean).join(' and ')}</span><button type="button" className="app-link" onClick={() => showAll(box)}>Show all</button></p>
  if (place.id === SNOOZED && box.visible.length > 0) return <p className="mail__said">Known to Demido alone: your other mail programs show them where they are.</p>
  return null
}

const showAll = (box: Mailbox) => { box.setUnread(false); box.setStarred(false); box.setWithFiles(false) }
type Line = { head: string } | { row: Listed }
export function Messages({ box, answers }: { box: Mailbox; answers: Answers }) {
  const { size } = useScreen()
  const together = useSetting('email.conversations', true)
  const { visible, rows, place, reading } = box
  const own = place.id === SNOOZED
  const byDay = (box.sort === 'newest' || box.sort === 'oldest') && !own
  const lines = useMemo(() => rows.flatMap((row, i): Line[] => {
    const at = (m: Summary) => dayGroup(Math.max(m.date ?? 0, m.back_at ?? 0)), day = at(row.m)
    return byDay && (i === 0 || at(rows[i - 1]!.m) !== day) ? [{ head: day }, { row }] : [{ row }]
  }), [rows, byDay])
  const holder = useRef<HTMLDivElement>(null)
  const messageAt = (el: EventTarget | null) => { const id = (el as Element | null)?.closest<HTMLElement>('[data-id]')?.dataset.id; return id ? box.visible.find((m) => idOf(m) === id) : undefined }
  const rowOf = (m: Summary | undefined) => (m ? holder.current?.querySelector<HTMLElement>(`[data-id="${CSS.escape(idOf(m))}"] > .d-row`) : null)

  const keys = (e: KeyboardEvent) => {
    if (!(e.target as Element).matches('.d-row')) return
    const m = messageAt(e.target)
    if (!m || e.altKey) return
    const used = () => { e.preventDefault(); e.stopPropagation() }
    const i = visible.indexOf(m)
    if (e.shiftKey && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
      const next = visible[i + (e.key === 'ArrowDown' ? 1 : -1)]
      used()
      if (next) { box.setChosen([...box.chosen, idOf(m), idOf(next)]); rowOf(next)?.focus() }
    }
    else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') { used(); box.setChosen(visible.map(idOf)) }
    // Those that are the same everywhere in Email. Other letters go to a name, as in every list.
    else if (!e.ctrlKey && !e.metaKey && e.key.toLowerCase() === 'z') { used(); box.undoLast() }
    else if (!e.ctrlKey && !e.metaKey && e.key.toLowerCase() === 'c') { used(); answers.write({}) }
    else if (e.key === '?') { used(); box.ask({ kind: 'keys' }) }
    else if (e.key === 'Escape' && box.chosen.size) { used(); box.setChosen([]) }
    else if (e.key === 'Delete') {
      used()
      const some = box.picked.length ? box.picked : [m]
      // The keyboard goes on from the one after those that go.
      const next = visible.slice(i).find((x) => !some.includes(x)) ?? [...visible.slice(0, i)].reverse().find((x) => !some.includes(x))
      rowOf(next)?.focus()
      void box.remove(box.whole(some))
    }
  }

  const sorts: MenuEntry = { kind: 'more', label: 'Sort', hint: SORTS[box.sort], lead: <Icon icon={ArrowDownWideNarrow} size="sm" />, items: (Object.keys(SORTS) as Sort[]).map((s) => ({ label: SORTS[s], checked: s === box.sort, onSelect: () => box.setSort(s) })) }
  const none = !place.unseen && visible.every((m) => m.seen)
  const folder = box.one && place.folder
  return (
    <Mid label="Messages"
      find={box.picked.length ? <Chosen box={box} answers={answers} /> : (
        <Find value={box.q} onChange={box.setQ} onEnter={() => void box.lookFor()} label="Search mail" placeholder={`Search ${place.label}`} busy={box.searching}
          onClear={() => { showAll(box); box.setEverywhere(false) }}
          filters={[
            { heading: 'Show only' },
            { id: 'unread', label: 'Unread', icon: Mail, on: box.unread, toggle: () => box.setUnread(!box.unread) },
            { id: 'starred', label: 'Starred', icon: Star, on: box.starred, toggle: () => box.setStarred(!box.starred) },
            { id: 'files', label: 'With files', icon: Paperclip, on: box.withFiles, toggle: () => box.setWithFiles(!box.withFiles) },
            { heading: 'Where Enter searches' },
            { id: 'everywhere', label: 'In every folder', icon: Globe, on: box.everywhere, toggle: () => box.setEverywhere(!box.everywhere) },
          ]} />
      )}
      actions={!box.picked.length && <>
        <Tip label={reading ? 'Reading…' : 'Look for new mail'} side="bottom"><Button variant="ghost" size="sm" iconOnly className={cx(reading && 'mail__reading')} aria-label="Read again" disabled={reading} onClick={box.lookAgain}><Icon icon={RefreshCw} /></Button></Tip>
        <Menu align="end" trigger={<Button variant="ghost" size="sm" iconOnly aria-label="More for this list"><Icon icon={Ellipsis} /></Button>} items={[
          sorts,
          { label: 'Choose all', lead: <Icon icon={CheckCheck} size="sm" />, disabled: !visible.length, onSelect: () => box.setChosen(visible.map(idOf)) },
          { label: 'Keep conversations together', lead: <Icon icon={MessagesSquare} size="sm" />, checked: together, onSelect: () => setSetting('email.conversations', !together) },
          ...(own ? [] : [{ label: 'Mark all as read', lead: <Icon icon={MailOpen} size="sm" />, hint: place.unseen || undefined, disabled: none, onSelect: () => void box.readAll(place) } as MenuEntry]),
          ...folderMenu(box, place, folder || null),
        ]} />
        {size !== 'wide' && <Tip label="Write" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="Write" onClick={() => answers.write({})}><Icon icon={PenLine} /></Button></Tip>}
      </>}>
      <Said box={box} />
      {box.error && <div className="mail__note"><Signal level="caution" actions={<><Button size="sm" disabled={reading} onClick={box.lookAgain}>Try again</Button>{box.failed.length === 1 && <Button size="sm" variant="ghost" onClick={() => box.ask({ kind: 'account', account: box.failed[0]! })}>Its settings</Button>}</>}>New mail could not be read. {box.error}</Signal></div>}
      <div ref={holder} onKeyDownCapture={keys}>
        <List label="Messages">
          <Some of={lines} first={80}>{(l) => ('head' in l ? <Group key={`day-${l.head}`} label={l.head} /> : <Message key={idOf(l.row.m)} box={box} answers={answers} row={l.row} />)}</Some>
        </List>
      </div>
      {!visible.length && (box.searching || (!box.found && !box.q && (reading || !box.loaded) && !box.unread && !box.starred && !box.withFiles && !box.error) ? <Skeleton rows={7} lead />
        : box.found ? <Empty compact icon={SearchX} title="Nothing found" text={box.found.everywhere ? 'Try other words, or fewer of them. You can also write from:, to:, subject:, before:, after: and has:file.' : `Not in ${place.label}. It may be in another folder.`} action={!box.found.everywhere && <Button size="sm" onClick={() => { box.setEverywhere(true); void box.lookFor(box.found!.words, true) }}>Search everywhere</Button>} />
        : box.q ? <Empty compact icon={SearchX} title="Not among those listed" text={own ? undefined : 'Press Enter to search on the server.'} />
        : box.unread || box.starred || box.withFiles ? <Empty compact icon={box.unread ? MailOpen : box.starred ? Star : Paperclip} title={box.unread ? 'Everything listed is read' : box.starred ? 'Nothing starred here' : 'Nothing with files here'} action={<Button size="sm" onClick={() => showAll(box)}>Show all</Button>} />
        : own ? <Empty compact icon={AlarmClock} title="Nothing is snoozed" text="Snooze a message and it leaves the list, to come back at its top when you want it." />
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
        badge={(!box.one || Boolean(d.kept_files?.length)) && <span className="mail__signs">{!box.one && <span className="mail__of">{box.accountOf(d.account)?.label}</span>}{Boolean(d.kept_files?.length) && <Icon icon={Paperclip} size="sm" label="With files" />}</span>}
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
      {!some.length && (words ? <Empty compact icon={SearchX} title="No draft matches" /> : <Empty compact icon={PenLine} title="No drafts" text="Close a message you are writing and it is kept here, with its files." />)}
      {some.length > 0 && <p className="mail__said">{plural(some.length, 'draft')}, kept in Demido.</p>}
    </Mid>
  )
}
