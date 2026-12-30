/* Groups, as the services' own apps make and keep them (DECISIONS G31): a new group with its name and its first
   members; and, in a group's details, its name and description changed, members added, removed or made admins,
   its picture, what its members may do, who asks to join it (WhatsApp), its invite link, and leaving it; and joining one by
   its link. What only admins may do is offered to them; what the service refuses all the same is said. */
import { useEffect, useRef, useState } from 'react'
import { Camera, Check, Copy, Link2, LogOut, Pencil, RefreshCw, Search, SlidersHorizontal, UserPlus, X } from 'lucide-react'
import { coreGet, coreSend } from '@/data/core'
import { toast } from '@/data/toasts'
import { Button, Dialog, Glyph, Icon, Menu, Signal, Toggle } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { plural, shortTime } from '@/ui/format'
import { Some } from '@/ui/list'
import { upload } from './box'
import type { Chat } from './chat'
import { contactSub, PickRow, useContacts } from './pickers'
import { Picture } from './picture'
import './dialogs.css'

const base = (id: string) => `/linked/${encodeURIComponent(id)}`

/** People to pick, from the person's contacts. */
function People({ account, picked, onPick, except, first = false }: { account: string; picked: string[]; onPick: (ids: string[]) => void; except?: string[]; /** The keyboard begins here. */ first?: boolean }) {
  const [q, setQ] = useState('')
  const shown = useContacts(account, q, except)
  return (
    <>
      <label className="d-input-wrap"><Icon icon={Search} /><input className="d-input" autoFocus={first} type="search" placeholder="Search your contacts" value={q} onChange={(e) => setQ(e.target.value)} /></label>
      <ul className="d-list pk__list scr__scroll">
        {shown === null && <li className="app-empty"><Glyph name="task-running" busy /> Reading your contacts…</li>}
        <Some of={shown ?? []} first={40}>{(c) => {
          const on = picked.includes(c.id)
          return <PickRow key={c.id} face={<Picture account={account} who={c.id} name={c.name} />} name={c.name} sub={contactSub(c)} on={on} onPick={() => onPick(on ? picked.filter((x) => x !== c.id) : [...picked, c.id])} />
        }}</Some>
        {shown?.length === 0 && <li className="app-empty">{q ? 'No contact is called that.' : 'No contacts to add.'}</li>}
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
      <label className="d-field"><span className="d-field__label">Its name</span><input className="d-input" autoFocus value={name} maxLength={100} onChange={(e) => setName(e.target.value)} placeholder="Weekend walks" /></label>
      <People account={account} picked={members} onPick={setMembers} />
    </Dialog>
  )
}

/** A group that a link leads to: what it is first, then in it, or waiting for its admins to say yes (WhatsApp). */
export function JoinDialog({ account, service, given, onJoined, onClose }: { account: string; service: string; /** A link that was pressed: looked at right away. */ given?: string; onJoined: (chat: string) => void; onClose: () => void }) {
  const [link, setLink] = useState(given ?? '')
  const [it, setIt] = useState<{ id: string; name?: string | null; about?: string | null; members?: number | null; asks?: boolean; inside?: boolean; person?: boolean } | null>(null)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const telegram = service === 'telegram'
  const go = async (join: boolean) => {
    setBusy(true); setProblem(null)
    try {
      if (join && it?.person) { onJoined((await coreSend<{ id: string }>('POST', `${base(account)}/chats`, { q: it.id })).id); onClose(); return }
      if (!join) setIt(await coreSend('POST', `${base(account)}/invite`, { link: link.trim(), join: false }))
      else {
        const r = await coreSend<{ chat?: string | null; waits?: boolean }>('POST', `${base(account)}/invite`, { link: link.trim(), join: true })
        if (r.chat && !r.waits) onJoined(r.chat)
        else toast(`You asked to join ${it?.name || 'the group'}. It comes here once an admin says yes.`)
        onClose()
      }
    } catch (e) { setProblem((e as Error).message) }
    setBusy(false)
  }
  useEffect(() => { if (given) void go(false) }, [given])
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={it?.person ? 'Somebody on Telegram' : telegram ? 'Join a group or channel' : 'Join a group by its link'}
      actions={<><Button onClick={onClose}>Cancel</Button>{it ? (it.inside ? <Button variant="primary" onClick={() => { onJoined(it.id); onClose() }}>Open it</Button> : <Button variant="primary" disabled={busy} onClick={() => void go(true)}>{it.person ? 'Open the chat' : busy ? 'Joining…' : it.asks ? 'Ask to join' : 'Join'}</Button>) : <Button variant="primary" disabled={busy || !link.trim()} onClick={() => void go(false)}>{busy ? 'Looking…' : 'Look at it'}</Button>}</>}>
      <label className="d-field"><span className="d-field__label">{telegram ? 'Its link, or @ and its name' : 'The link'}</span><input className="d-input" autoFocus value={link} spellCheck={false} placeholder={telegram ? 'https://t.me/… or @name' : 'https://chat.whatsapp.com/…'} onChange={(e) => { setLink(e.target.value); setIt(null); setProblem(null) }} onKeyDown={(e) => { if (e.key === 'Enter' && link.trim() && !it && !busy) { e.preventDefault(); void go(false) } }} /></label>
      {it && (
        <div className="grp__found">
          <strong dir="auto">{it.name || 'A group'}</strong>
          <span className="d-text-tertiary">{[it.members ? plural(it.members, 'member') : '', it.inside ? 'You are in it' : it.asks ? 'Its admins let people in' : ''].filter(Boolean).join(' · ')}</span>
          {it.about && <p dir="auto">{it.about}</p>}
        </div>
      )}
      {problem && <Signal level="caution">{problem}</Signal>}
    </Dialog>
  )
}

/** Those who ask to join a group whose admins let people in. */
function Requests({ account, chat, onChanged }: { account: string; chat: string; onChanged: () => void }) {
  const [who, setWho] = useState<{ id: string; name?: string | null; at?: number | null }[] | null>(null)
  const [busy, setBusy] = useState('')
  const at = `${base(account)}/groups/${encodeURIComponent(chat)}/requests`
  useEffect(() => { let alive = true; void coreGet<typeof who>(at).then((w) => { if (alive) setWho(w) }, () => { if (alive) setWho([]) }); return () => { alive = false } }, [at])
  if (!who?.length) return null
  const answer = async (id: string, yes: boolean) => {
    setBusy(id)
    try { await coreSend('POST', at, { who: [id], yes }); setWho((w) => w && w.filter((x) => x.id !== id)); if (yes) onChanged() } catch (e) { toast(`Not done. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy('')
  }
  return (
    <section className="grp__asks" aria-label="Asking to join">
      <p className="d-list__label">Asking to join</p>
      <ul className="d-list">
        {who.map((w) => (
          <li key={w.id} className="grp__ask">
            <Picture account={account} who={w.id} name={w.name ?? '?'} size="sm" />
            <span className="grp__asker"><span dir="auto">{w.name ?? 'Not in your contacts'}</span>{w.at && <span className="d-text-tertiary">{shortTime(w.at)}</span>}</span>
            <Button size="sm" variant="ghost" iconOnly disabled={busy === w.id} aria-label={`Turn away ${w.name ?? 'them'}`} onClick={() => void answer(w.id, false)}><Icon icon={X} size="sm" /></Button>
            <Button size="sm" disabled={busy === w.id} onClick={() => void answer(w.id, true)}><Icon icon={Check} size="sm" />Let in</Button>
          </li>
        ))}
      </ul>
    </section>
  )
}

/** What a WhatsApp group's admins decide for it. */
const RULES = [
  { key: 'only_admins_write', label: 'Only admins write in it' },
  { key: 'only_admins_edit', label: 'Only admins change its name, picture and description' },
  { key: 'everyone_adds', label: 'Every member may add people' },
  { key: 'asks_to_join', label: 'Admins let in those who come by the link' },
] as const

/** A group's own part of its details: what can be done with it. `about`: its description, or null where it was not read;
    `admin`: whether the person is one of its admins, or null where that is not known. */
export function GroupManage({ account, service, chat: c, about, members, admin, onChanged, onLeave }: { account: string; service: string; chat: Chat; about: string | null; members: { id: string; name?: string | null; admin?: boolean }[]; admin: boolean | null; onChanged: () => void; onLeave: () => void }) {
  const { id: chat, name } = c, rules = c.extra ?? {}
  const mayEdit = admin !== false || !rules.only_admins_edit, mayAdd = admin !== false || service !== 'whatsapp' || rules.everyone_adds !== false
  const picture = useRef<HTMLInputElement>(null)
  const [ruling, setRuling] = useState(false)
  const [editing, setEditing] = useState(false)
  /** What the person wrote for them; null: they are as the group has them. */
  const [newName, setNewName] = useState<string | null>(null)
  const [newAbout, setNewAbout] = useState<string | null>(null)
  const [adding, setAdding] = useState(false)
  const [added, setAdded] = useState<string[]>([])
  const [link, setLink] = useState<string | null>(null)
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
  const newPicture = async (file: File) => {
    let given: string
    setBusy(true)
    try { given = await upload(account, file) } catch (e) { setBusy(false); toast(`The picture is not changed. ${(e as Error).message}`, undefined, 'task-failed'); return }
    await change({ picture: given }, 'The picture is changed.')
  }
  const getLink = async (reset = false) => {
    try { setLink(await coreGet<string>(`${base(account)}/groups/${encodeURIComponent(chat)}/link${reset ? '?reset=true' : ''}`)) } catch (e) { toast(`No link. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  return (
    <div className="grp">
      {editing ? (
        <form className="app-stack" style={{ gap: 'var(--d-space-8)' }} onSubmit={(e) => { e.preventDefault(); void change({ name: newName !== name ? newName ?? undefined : undefined, about: newAbout !== (about ?? '') ? newAbout ?? undefined : undefined }, 'The group is changed.').then((ok) => ok && setEditing(false)) }}>
          <label className="d-field"><span className="d-field__label">Name</span><input className="d-input" value={newName ?? name} maxLength={100} onChange={(e) => setNewName(e.target.value)} /></label>
          <label className="d-field"><span className="d-field__label">Description</span><textarea className="d-input" rows={3} value={newAbout ?? about ?? ''} placeholder={about === null ? 'It was not read. What you write here takes its place.' : undefined} maxLength={2048} onChange={(e) => setNewAbout(e.target.value)} /></label>
          <div className="app-row"><Button size="sm" onClick={() => setEditing(false)}>Cancel</Button><Button size="sm" variant="primary" type="submit" disabled={busy}>Save</Button></div>
        </form>
      ) : (
        <div className="grp__actions">
          {mayEdit && <Button size="sm" variant="ghost" onClick={() => { setNewName(null); setNewAbout(null); setEditing(true) }}><Icon icon={Pencil} size="sm" />Name and description</Button>}
          {mayEdit && <Menu items={[
            { label: 'Choose a picture…', onSelect: () => picture.current?.click() },
            { label: 'Take the picture away', onSelect: () => void change({ picture: '' }, 'The picture is taken away.') },
          ]} trigger={<Button size="sm" variant="ghost" disabled={busy}><Icon icon={Camera} size="sm" />Picture</Button>} />}
          {mayAdd && <Button size="sm" variant="ghost" onClick={() => { setAdded([]); setAdding(true) }}><Icon icon={UserPlus} size="sm" />Add members</Button>}
          {(admin !== false || service !== 'whatsapp') && <Button size="sm" variant="ghost" onClick={() => void getLink()}><Icon icon={Link2} size="sm" />Invite link</Button>}
          {admin && service === 'whatsapp' && !rules.announcements && <Button size="sm" variant="ghost" pressed={ruling} onClick={() => setRuling(!ruling)}><Icon icon={SlidersHorizontal} size="sm" />What members may do</Button>}
          <input ref={picture} type="file" accept="image/jpeg,image/png" hidden onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ''; if (f) void newPicture(f) }} />
        </div>
      )}
      {ruling && (
        <div className="grp__rules" role="group" aria-label="What members may do">
          {RULES.map((r) => <Toggle key={r.key} label={r.label} checked={Boolean(rules[r.key])} disabled={busy} onChange={(on) => void change({ [r.key]: on }, on ? `${r.label}.` : `No longer: ${r.label.toLowerCase()}.`)} />)}
        </div>
      )}
      {admin && service === 'whatsapp' && rules.asks_to_join && <Requests account={account} chat={chat} onChanged={onChanged} />}
      {link && (
        <div className="grp__link">
          <span className="d-mono">{link}</span>
          <Button size="sm" variant="ghost" iconOnly aria-label="Copy the link" onClick={() => void copyText(link)}><Icon icon={Copy} size="sm" /></Button>
          <Button size="sm" variant="ghost" iconOnly aria-label="A new link (the old one stops working)" onClick={() => void getLink(true)}><Icon icon={RefreshCw} size="sm" /></Button>
        </div>
      )}
      <div><Button size="sm" variant="ghost" className="grp__leave" onClick={onLeave}><Icon icon={LogOut} size="sm" />Leave the group</Button></div>
      {adding && (
        <Dialog open onOpenChange={(o) => !o && setAdding(false)} title={`Add to ${name}`} actions={<><Button onClick={() => setAdding(false)}>Cancel</Button><Button variant="primary" disabled={busy || !added.length} onClick={() => void change({ add: added }, added.length === 1 ? 'Added.' : `${added.length} added.`).then((ok) => ok && setAdding(false))}>Add</Button></>}>
          <People first account={account} picked={added} onPick={setAdded} except={members.map((m) => m.id)} />
        </Dialog>
      )}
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
