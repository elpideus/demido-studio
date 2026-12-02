/* Groups, as the services' own apps make and keep them (DECISIONS G31): a new group with its name and its first
   members; and, in a group's details, its name and description changed, members added, removed or made admins,
   its invite link, and leaving it. What the service refuses (only admins may do most of it) is said. */
import { useEffect, useMemo, useState } from 'react'
import { Copy, Link2, LogOut, Pencil, RefreshCw, Search, UserPlus } from 'lucide-react'
import { coreGet, coreSend } from '@/data/core'
import { toast } from '@/data/store'
import { Button, Dialog, Glyph, Icon } from '@/ui'

interface Contact { id: string; name: string; phone?: string | null; username?: string | null }
const base = (id: string) => `/linked/${encodeURIComponent(id)}`

/** People to pick, from the person's contacts. */
function People({ account, picked, onPick, except = [] }: { account: string; picked: string[]; onPick: (ids: string[]) => void; except?: string[] }) {
  const [contacts, setContacts] = useState<Contact[] | null>(null)
  const [q, setQ] = useState('')
  useEffect(() => { void coreGet<Contact[]>(`${base(account)}/contacts`).then(setContacts, () => setContacts([])) }, [account])
  const shown = useMemo(() => (contacts ?? []).filter((c) => !except.includes(c.id) && (!q || c.name.toLowerCase().includes(q.toLowerCase()))).slice(0, 100), [contacts, q])
  return (
    <>
      <label className="d-input-wrap"><Icon icon={Search} /><input className="d-input" autoFocus type="search" placeholder="Search your contacts" value={q} onChange={(e) => setQ(e.target.value)} /></label>
      <ul className="d-list pk__list">
        {contacts === null && <li className="app-empty"><Glyph name="task-running" busy /> Reading your contacts…</li>}
        {shown.map((c) => {
          const on = picked.includes(c.id)
          return (
            <li key={c.id}><label className="d-row d-row--compact pk__row">
              <input type="checkbox" checked={on} onChange={() => onPick(on ? picked.filter((x) => x !== c.id) : [...picked, c.id])} />
              <span className="d-row__text"><span className="d-row__title">{c.name}</span><span className="d-row__sub">{c.username ? `@${c.username}` : c.phone ?? ''}</span></span>
            </label></li>
          )
        })}
        {contacts && !shown.length && <li className="app-empty">No contact matches.</li>}
      </ul>
    </>
  )
}

/** A new group: its name, then its members. */
export function NewGroupDialog({ account, onMade, onClose }: { account: string; onMade: (chat: string) => void; onClose: () => void }) {
  const [name, setName] = useState('')
  const [members, setMembers] = useState<string[]>([])
  const [busy, setBusy] = useState(false)
  const make = async () => {
    setBusy(true)
    try {
      const chat = await coreSend<{ id: string }>('POST', `${base(account)}/groups`, { name: name.trim(), members })
      onMade(chat.id)
      onClose()
    } catch (e) { toast(`No group was made. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(false)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="New group" actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !name.trim() || !members.length} onClick={() => void make()}>{busy ? 'Making it…' : members.length ? `Make it with ${members.length}` : 'Make it'}</Button></>}>
      <label className="d-field"><span className="d-field__label">Its name</span><input className="d-input" value={name} maxLength={100} onChange={(e) => setName(e.target.value)} placeholder="Heron Watch" /></label>
      <People account={account} picked={members} onPick={setMembers} />
    </Dialog>
  )
}

/** A group's own part of its details: what can be done with it. */
export function GroupManage({ account, chat, name, about, members, onChanged, onLeft }: { account: string; chat: string; name: string; about: string | null; members: { id: string; name?: string | null; admin?: boolean }[]; onChanged: () => void; onLeft: () => void }) {
  const [editing, setEditing] = useState(false)
  const [newName, setNewName] = useState(name)
  const [newAbout, setNewAbout] = useState(about ?? '')
  const [adding, setAdding] = useState(false)
  const [added, setAdded] = useState<string[]>([])
  const [link, setLink] = useState<string | null>(null)
  const [leaving, setLeaving] = useState(false)
  const [busy, setBusy] = useState(false)
  const change = async (what: Record<string, unknown>, done: string) => {
    setBusy(true)
    try {
      const r = await coreSend<{ problems?: string[] | null }>('PATCH', `${base(account)}/groups/${encodeURIComponent(chat)}`, what)
      if (r.problems?.length) toast(`Not all of it was done: ${r.problems.join('; ')}.`, undefined, 'task-failed')
      else toast(done)
      onChanged()
      return true
    } catch (e) { toast(`Not done. ${(e as Error).message}`, undefined, 'task-failed'); return false } finally { setBusy(false) }
  }
  const getLink = async (reset = false) => {
    try { setLink(await coreGet<string>(`${base(account)}/groups/${encodeURIComponent(chat)}/link${reset ? '?reset=true' : ''}`)) } catch (e) { toast(`No link. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  return (
    <div className="grp">
      {editing ? (
        <form className="app-stack" style={{ gap: 'var(--d-space-8)' }} onSubmit={(e) => { e.preventDefault(); void change({ name: newName !== name ? newName : undefined, about: newAbout !== (about ?? '') ? newAbout : undefined }, 'The group is changed.').then((ok) => ok && setEditing(false)) }}>
          <label className="d-field"><span className="d-field__label">Name</span><input className="d-input" value={newName} maxLength={100} onChange={(e) => setNewName(e.target.value)} /></label>
          <label className="d-field"><span className="d-field__label">Description</span><textarea className="d-input" rows={3} value={newAbout} maxLength={2048} onChange={(e) => setNewAbout(e.target.value)} /></label>
          <div className="app-row"><Button size="sm" onClick={() => setEditing(false)}>Cancel</Button><Button size="sm" variant="primary" type="submit" disabled={busy}>Save</Button></div>
        </form>
      ) : (
        <div className="grp__actions">
          <Button size="sm" variant="ghost" onClick={() => setEditing(true)}><Icon icon={Pencil} size="sm" />Name and description</Button>
          <Button size="sm" variant="ghost" onClick={() => { setAdded([]); setAdding(true) }}><Icon icon={UserPlus} size="sm" />Add members</Button>
          <Button size="sm" variant="ghost" onClick={() => void getLink()}><Icon icon={Link2} size="sm" />Invite link</Button>
        </div>
      )}
      {link && (
        <div className="grp__link">
          <span className="d-mono">{link}</span>
          <Button size="sm" variant="ghost" iconOnly aria-label="Copy the link" onClick={() => void navigator.clipboard.writeText(link).then(() => toast('Copied.'))}><Icon icon={Copy} size="sm" /></Button>
          <Button size="sm" variant="ghost" iconOnly aria-label="A new link (the old one stops working)" onClick={() => void getLink(true)}><Icon icon={RefreshCw} size="sm" /></Button>
        </div>
      )}
      <div><Button size="sm" variant="ghost" className="grp__leave" onClick={() => setLeaving(true)}><Icon icon={LogOut} size="sm" />Leave the group</Button></div>
      {adding && (
        <Dialog open onOpenChange={(o) => !o && setAdding(false)} title={`Add to ${name}`} actions={<><Button onClick={() => setAdding(false)}>Cancel</Button><Button variant="primary" disabled={busy || !added.length} onClick={() => void change({ add: added }, added.length === 1 ? 'Added.' : `${added.length} added.`).then((ok) => ok && setAdding(false))}>Add</Button></>}>
          <People account={account} picked={added} onPick={setAdded} except={members.map((m) => m.id)} />
        </Dialog>
      )}
      {leaving && <Dialog open onOpenChange={(o) => !o && setLeaving(false)} title={`Leave ${name}?`} text="You no longer get its messages; the others are told you left."
        actions={<><Button onClick={() => setLeaving(false)}>Stay</Button><Button variant="danger" onClick={() => void change({ leave: true }, `You left ${name}.`).then((ok) => { setLeaving(false); if (ok) onLeft() })}>Leave</Button></>} />}
    </div>
  )
}

/** What can be done with one member of a group. */
export const memberMenu = (account: string, chat: string, m: { id: string; admin?: boolean }, onChanged: () => void) => {
  const change = (what: Record<string, unknown>, done: string) =>
    void coreSend<{ problems?: string[] | null }>('PATCH', `${base(account)}/groups/${encodeURIComponent(chat)}`, what).then(
      (r) => { if (r.problems?.length) toast(`Not done: ${r.problems.join('; ')}.`, undefined, 'task-failed'); else toast(done); onChanged() },
      (e: Error) => toast(`Not done. ${e.message}`, undefined, 'task-failed'),
    )
  return [
    m.admin ? { label: 'Dismiss as admin', onSelect: () => change({ demote: [m.id] }, 'No longer an admin.') } : { label: 'Make admin', onSelect: () => change({ promote: [m.id] }, 'Made an admin.') },
    { kind: 'sep' as const },
    { label: 'Remove from the group', danger: true, onSelect: () => change({ remove: [m.id] }, 'Removed.') },
  ]
}
