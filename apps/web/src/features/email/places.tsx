/* At the left of Email: whose mail is shown, and its folders. */
import { useState, type DragEvent } from 'react'
import { useNavigate } from 'react-router'
import { AlarmClock, Check, ChevronDown, Filter, FolderPlus, Keyboard, Mail, MailOpen, PenLine, Plane, Plus, RefreshCw, SendHorizontal, Settings2, SlidersHorizontal, Trash2, TriangleAlert, Users } from 'lucide-react'
import { showSettings } from '@/app/settings-at'
import { setSetting, useSetting } from '@/data/settings'
import { Button, Dialog, Icon, Menu, Signal, Tip, type MenuEntry } from '@/ui'
import { Face, Group, List, Place } from '@/ui/list'
import { Side, useScreen } from '@/ui/screen'
import type { Account } from './compose'
import { folderMenu } from './folders'
import { carried, DRAGGED_MAIL } from './list'
import { ALL, KEPT, OUT, PEOPLE, SNOOZED, type Mailbox, type Place as Where } from './mailbox'
import { calledIn } from './words'

/** Which mailbox is shown, and what is done with accounts. */
function Who({ box, onAdd, onRemove }: { box: Mailbox; onAdd: () => void; onRemove: (a: Account) => void }) {
  const go = useNavigate()
  const readOnOpen = useSetting('email.read_on_open', false)
  const { accounts, one } = box
  const name = one?.label ?? 'All accounts'
  // Two accounts may have one name: the address is always beside it.
  const hintOf = (a: Account) => [a.problem ? 'not reached' : a.address !== a.label && calledIn(a.address, 32), accounts.length > 1 && a.models === 'first' && 'models use it'].filter(Boolean).join(' · ') || undefined
  const settings = (a: Account) => box.ask({ kind: 'account', account: a.id }), away = (a: Account) => box.ask({ kind: 'away', account: a.id })
  /** The same thing for the account that is shown, or for one to be chosen. */
  const forOne = (label: string, icon: typeof Mail, run: (a: Account) => void, some = accounts): MenuEntry[] => (one || some.length === 1 ? (some.includes(one ?? some[0]!) ? [{ label: `${label}…`, lead: <Icon icon={icon} size="sm" />, onSelect: () => run(one ?? some[0]!) }] : [])
    : some.length ? [{ kind: 'more', label, lead: <Icon icon={icon} size="sm" />, items: some.map((a) => ({ label: `${calledIn(a.label)}…`, hint: calledIn(a.address, 32), onSelect: () => run(a) })) }] : [])
  const items: MenuEntry[] = [
    { kind: 'label', label: 'Show mail from' },
    ...(accounts.length > 1 ? [{ label: 'All accounts', lead: <Icon icon={Users} />, hint: box.unreadOf(null) || undefined, checked: !one, onSelect: () => box.goWho(ALL) }] : []),
    ...accounts.map((a) => ({ label: calledIn(a.label), lead: <Face name={a.label} seed={a.address} size="sm" />, hint: hintOf(a), checked: a.id === one?.id, onSelect: () => box.goWho(a.id) })),
    { kind: 'sep' },
    { label: 'Add an account…', lead: <Icon icon={Plus} size="sm" />, onSelect: onAdd },
    ...forOne('Account settings', SlidersHorizontal, settings),
    ...forOne('Remove', Trash2, onRemove),
    { kind: 'sep' },
    { label: 'Rules for new mail…', lead: <Icon icon={Filter} size="sm" />, onSelect: () => box.ask({ kind: 'rules' }) },
    ...forOne('Answer while I am away', Plane, away, accounts.filter((a) => a.incoming !== 'pop3')),
    { kind: 'sep' },
    { label: 'Mark a message read when I open it', lead: <Icon icon={MailOpen} size="sm" />, checked: readOnOpen, onSelect: () => setSetting('email.read_on_open', !readOnOpen) },
    { label: 'Keys for mail', lead: <Icon icon={Keyboard} size="sm" />, hint: '?', onSelect: () => box.ask({ kind: 'keys' }) },
    { label: 'Settings for email', lead: <Icon icon={Settings2} size="sm" />, onSelect: () => showSettings(go, 'email') },
  ]
  return (
    <>
      <Menu items={items} trigger={
        <button type="button" className="mail__who" aria-label={`Mail from ${name}: another account, or add one`} title={one?.address ?? accounts.map((a) => a.address).join(', ')}>
          <Face name={name} seed={one?.address ?? ALL} icon={one ? undefined : Users} size="sm" />
          <span className="mail__who-name">{name}</span>
          {(one ? [one] : accounts).some((a) => a.problem) && <span className="mail__who-wrong"><Icon icon={TriangleAlert} size="sm" label="Not reached" /></span>}
          <Icon icon={ChevronDown} size="sm" />
        </button>
      } />
    </>
  )
}

const KEYS: [string, [string, string][]][] = [
  ['In the list', [['↑ ↓', 'go through it'], ['Enter', 'open'], ['Space', 'choose, with others'], ['Shift ↑ ↓', 'choose several'], ['Ctrl A', 'choose all'], ['Delete', 'move to the trash'], ['Esc', 'choose none']]],
  ['Everywhere', [['C', 'write'], ['Z', 'undo the last move'], ['Ctrl F', 'search'], ['F6', 'the next column'], ['Ctrl Enter', 'send, while writing'], ['?', 'show these keys']]],
  ['In a message', [['R', 'reply'], ['A', 'reply to everyone'], ['F', 'forward'], ['E', 'archive'], ['V', 'move to a folder'], ['B', 'snooze'], ['!', 'it is spam'], ['Delete', 'move to the trash'], ['S', 'star'], ['U', 'mark as unread'], ['P', 'print'], ['J', 'the next one'], ['K', 'the one before'], ['Esc', 'back to the list']]],
]
export function MailKeys({ onClose }: { onClose: () => void }) {
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title="Keys for mail" actions={<Button onClick={onClose}>Close</Button>}>
      <div className="mail__keys">
        {KEYS.map(([where, keys]) => (
          <section key={where}><h3>{where}</h3><dl>{keys.map(([k, what]) => <div key={k}><dt>{k.split(' ').map((one) => <kbd key={one} className="d-kbd">{one}</kbd>)}</dt><dd>{what}</dd></div>)}</dl></section>
        ))}
      </div>
    </Dialog>
  )
}

export function Places({ box, onWrite, onAdd, onRemove }: { box: Mailbox; onWrite: () => void; onAdd: () => void; onRemove: (a: Account) => void }) {
  const { size } = useScreen()
  const { one } = box
  const labels = Boolean(one && (one.has_labels || one.preset === 'gmail'))
  const own = box.places.filter((p) => !p.role)
  /** The place that messages are held over. */
  const [over, setOver] = useState<string | null>(null)
  const target = (p: Where) => (account: string) => (one ? p.folder ?? null : p.role ? box.folderFor(account, p.role) : null)
  const drop = (p: Where) => ({
    'data-over': over === p.id || undefined,
    onDragOver: (e: DragEvent) => { if (!e.dataTransfer.types.includes(DRAGGED_MAIL) || !carried.ms.some((m) => { const to = target(p)(m.account); return to && to.name !== m.folder })) return; e.preventDefault(); e.dataTransfer.dropEffect = 'move'; if (over !== p.id) setOver(p.id) },
    onDragLeave: () => setOver((o) => (o === p.id ? null : o)),
    // Onto the starred ones it is starred: that is no folder.
    onDrop: (e: DragEvent) => { e.preventDefault(); setOver(null); const ms = carried.ms; if (ms.length) void (p.role === 'flagged' ? box.mark(ms, { flagged: true }) : box.move(ms, target(p))) },
  })
  const row = (p: Where) => {
    const inbox = p.role === 'inbox'
    return (
      <div key={p.id} className="mail__drop" {...drop(p)}>
      <Place icon={p.icon} name={p.label} current={box.place.id === p.id} count={p.unseen} tone={inbox && p.unseen ? 'accent' : undefined} sub={p.depth > 0} opens={false} onSelect={() => box.goTo(p.id)}
        menu={[
          { label: 'Look for new mail', lead: <Icon icon={RefreshCw} size="sm" />, disabled: box.reading, onSelect: () => { if (box.place.id === p.id) box.lookAgain(); else { box.goTo(p.id); void box.countAgain(true) } } },
          { label: p.unseen ? `Mark ${p.unseen === 1 ? 'the one not read' : `all ${p.unseen}`} as read` : 'Nothing in it is unread', lead: <Icon icon={Check} size="sm" />, disabled: !p.unseen, onSelect: () => void box.readAll(p) },
          ...folderMenu(box, p, one && p.folder ? p.folder : null),
        ]} />
      </div>
    )
  }
  const main = box.places.filter((p) => p.role)
  // Demido's own places stand where they are looked for: after the inbox, and after what was sent.
  const first = Math.max(...['inbox', 'flagged'].map((r) => main.findIndex((p) => p.role === r))) + 1, sent = main.findIndex((p) => p.role === 'sent') + 1 || first
  const waits = box.outbox.length, at = box.place.id
  return (
    <Side rail icon={Mail} title="Email" label="Accounts and folders" actions={<Tip label="Write" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="Write" onClick={onWrite}><Icon icon={PenLine} /></Button></Tip>}>
      <Who box={box} onAdd={onAdd} onRemove={onRemove} />
      <List label="Folders">
        {main.slice(0, first).map(row)}
        {(box.snoozed.length > 0 || at === SNOOZED) && <Place icon={AlarmClock} name="Snoozed" current={at === SNOOZED} count={box.snoozed.length} opens={false} onSelect={() => box.goTo(SNOOZED)} />}
        {main.slice(first, sent).map(row)}
        {(waits > 0 || at === OUT) && <Place icon={SendHorizontal} name="Outbox" current={at === OUT} count={waits} tone={box.waiting ? 'danger' : undefined} opens={false} onSelect={() => box.goTo(OUT)} />}
        <Place icon={PenLine} name="Drafts" current={at === KEPT} count={box.kept.length} opens={false} onSelect={() => box.goTo(KEPT)} />
        {main.slice(sent).map(row)}
        <Place icon={Users} name="People" current={at === PEOPLE} opens={false} onSelect={() => box.goTo(PEOPLE)} />
        {one && !box.isPop(one.id) && (
          <Group label={labels ? 'Labels' : 'Folders'} fold="email.folders" menu={[{ label: `New ${labels ? 'label' : 'folder'}…`, lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => box.ask({ kind: 'folder', how: 'new', account: one.id, within: null }) }]}>{own.map(row)}</Group>
        )}
      </List>
      {/* Where the mail could not be read either, the list says why. */}
      {box.foldersProblem && !box.error && size === 'wide' && <div className="mail__note"><Signal level="caution" actions={<Button size="sm" onClick={() => void box.readFolders()}>Try again</Button>}>Some folders could not be read. {box.foldersProblem}</Signal></div>}
    </Side>
  )
}
