/* At the left of Email: whose mail is shown, and its folders. */
import { useState } from 'react'
import { useNavigate } from 'react-router'
import { Check, ChevronDown, Keyboard, Mail, MailOpen, PenLine, Plus, RefreshCw, Settings2, Trash2, Users } from 'lucide-react'
import { showSettings } from '@/app/settings-at'
import { setSetting } from '@/data/settings'
import { Button, Dialog, Icon, Menu, Signal, Tip, type MenuEntry } from '@/ui'
import { Face, Group, List, Place } from '@/ui/list'
import { Side, useScreen } from '@/ui/screen'
import type { Account } from './compose'
import { ALL, KEPT, type Mailbox, type Place as Where } from './mailbox'
import { calledIn } from './words'

/** Which mailbox is shown, and what is done with accounts. */
function Who({ box, onAdd, onRemove }: { box: Mailbox; onAdd: () => void; onRemove: (a: Account) => void }) {
  const go = useNavigate()
  const [keys, setKeys] = useState(false)
  const { accounts, one } = box
  const name = one?.label ?? 'All accounts'
  // Two accounts may have one name: the address is always beside it.
  const hintOf = (a: Account, i: number) => [a.address !== a.label && calledIn(a.address, 32), accounts.length > 1 && i === 0 && 'models use it'].filter(Boolean).join(' · ') || undefined
  const items: MenuEntry[] = [
    { kind: 'label', label: 'Show mail from' },
    ...(accounts.length > 1 ? [{ label: 'All accounts', lead: <Icon icon={Users} />, hint: box.unreadOf(null) || undefined, checked: !one, onSelect: () => box.goWho(ALL) }] : []),
    ...accounts.map((a, i) => ({ label: calledIn(a.label), lead: <Face name={a.label} seed={a.address} size="sm" />, hint: hintOf(a, i), checked: a.id === one?.id, onSelect: () => box.goWho(a.id) })),
    { kind: 'sep' },
    { label: 'Add an account…', lead: <Icon icon={Plus} size="sm" />, onSelect: onAdd },
    one ? { label: `Remove ${calledIn(one.label)}…`, lead: <Icon icon={Trash2} size="sm" />, onSelect: () => onRemove(one) }
      : { kind: 'more', label: 'Remove an account', lead: <Icon icon={Trash2} size="sm" />, items: accounts.map((a) => ({ label: `${calledIn(a.label)}…`, hint: calledIn(a.address, 32), onSelect: () => onRemove(a) })) },
    { kind: 'sep' },
    { label: 'Mark a message read when I open it', lead: <Icon icon={MailOpen} size="sm" />, checked: box.readOnOpen, onSelect: () => setSetting('email.read_on_open', !box.readOnOpen) },
    { label: 'Keys for mail', lead: <Icon icon={Keyboard} size="sm" />, onSelect: () => setKeys(true) },
    { label: 'Settings for email', lead: <Icon icon={Settings2} size="sm" />, onSelect: () => showSettings(go, 'email') },
  ]
  return (
    <>
      <Menu items={items} trigger={
        <button type="button" className="mail__who" aria-label={`Mail from ${name}: another account, or add one`} title={one?.address ?? accounts.map((a) => a.address).join(', ')}>
          <Face name={name} seed={one?.address ?? ALL} icon={one ? undefined : Users} size="sm" />
          <span className="mail__who-name">{name}</span>
          <Icon icon={ChevronDown} size="sm" />
        </button>
      } />
      {keys && <Keys onClose={() => setKeys(false)} />}
    </>
  )
}

const KEYS: [string, [string, string][]][] = [
  ['In the list', [['↑ ↓', 'go through it'], ['Enter', 'open'], ['Space', 'choose, with others'], ['Shift ↑ ↓', 'choose several'], ['Ctrl A', 'choose all'], ['Delete', 'move to the trash'], ['Esc', 'choose none']]],
  ['In a message', [['R', 'reply'], ['A', 'reply to everyone'], ['F', 'forward'], ['E', 'archive'], ['Delete', 'move to the trash'], ['S', 'star'], ['U', 'mark as unread'], ['J', 'the next one'], ['K', 'the one before'], ['Esc', 'back to the list']]],
  ['Everywhere', [['C', 'write'], ['Ctrl F', 'search'], ['F6', 'the next column'], ['Ctrl Enter', 'send, while writing']]],
]
function Keys({ onClose }: { onClose: () => void }) {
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
  const labels = Boolean(box.one && (box.one.has_labels || box.one.preset === 'gmail'))
  const own = box.places.filter((p) => !p.role)
  const at = (p: Where) => !box.drafts && box.place.id === p.id
  const row = (p: Where) => {
    const unread = p.role === 'inbox' ? box.unreadOf(box.one?.id ?? null) : 0
    const here = box.list.filter((m) => !m.seen)
    return (
      <Place key={p.id} icon={p.icon} name={p.label} current={at(p)} count={unread} tone={unread ? 'accent' : undefined} opens={false} onSelect={() => box.goTo(p.id)}
        menu={at(p) ? [
          { label: 'Read again', lead: <Icon icon={RefreshCw} size="sm" />, disabled: box.reading, onSelect: () => void box.askServer() },
          { label: here.length ? `Mark ${here.length === 1 ? 'one' : `these ${here.length}`} as read` : 'Nothing here is unread', lead: <Icon icon={Check} size="sm" />, disabled: !here.length, onSelect: () => void box.mark(here, { seen: true }) },
        ] : undefined} />
    )
  }
  const main = box.places.filter((p) => p.role)
  // Demido's own drafts stand where drafts are looked for: after what was sent.
  const after = Math.max(...['inbox', 'flagged', 'sent'].map((r) => main.findIndex((p) => p.role === r))) + 1
  return (
    <Side rail icon={Mail} title="Email" label="Accounts and folders" actions={<Tip label="Write" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="Write" onClick={onWrite}><Icon icon={PenLine} /></Button></Tip>}>
      <Who box={box} onAdd={onAdd} onRemove={onRemove} />
      <List label="Folders">
        {main.slice(0, after).map(row)}
        <Place icon={PenLine} name="Drafts" current={box.drafts} count={box.kept.length} opens={false} onSelect={() => box.goTo(KEPT)} />
        {main.slice(after).map(row)}
        {own.length > 0 && <Group label={labels ? 'Labels' : 'Folders'} fold="email.folders">{own.map(row)}</Group>}
      </List>
      {/* Where the mail could not be read either, the list says why. */}
      {box.foldersProblem && !box.error && size === 'wide' && <div className="mail__note"><Signal level="caution" actions={<Button size="sm" onClick={() => void box.readFolders()}>Try again</Button>}>Some folders could not be read. {box.foldersProblem}</Signal></div>}
    </Side>
  )
}
