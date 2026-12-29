/* A Discord server's member list (DECISIONS G48), beside the channel as in Discord's own app: the roles shown apart,
   highest first, then Online, then Offline. The core asks Discord as Discord documents it for a person's account:
   every member for someone who may manage roles, kick or ban there; else the 10,000 who joined most recently,
   1,000 at a time; and up to 100 by a name typed. A member opens a direct message with them. */
import { useEffect, useRef, useState } from 'react'
import { AtSign, Copy, MessageCircle, Search, X } from 'lucide-react'
import { coreGet, coreSend } from '@/data/core'
import { toast } from '@/data/toasts'
import { Button, Glyph, Icon, Menu } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { Picture } from './conversation'

interface Member { id: string; name: string; username?: string | null; bot: boolean; status: string; color: number; roles: string[] }
interface Group { name: string; color: number; members: Member[] }
interface List { server: string; count: number | null; how: 'all' | 'recent' | 'search' | 'seen'; shown: number; next: string | null; groups: Group[] }

const enc = encodeURIComponent
const STATUS: Record<string, string> = { online: 'Online', idle: 'Away', dnd: 'Do not disturb', offline: 'Offline' }
const hex = (c: number) => (c ? `#${c.toString(16).padStart(6, '0')}` : undefined)

/** Pages of recent members laid one after the other, each person once, in Discord's groups. */
function merge(a: Group[], b: Group[]): Group[] {
  const seen = new Set(a.flatMap((g) => g.members.map((m) => m.id)))
  const out = a.map((g) => ({ ...g, members: [...g.members] }))
  for (const g of b) {
    const fresh = g.members.filter((m) => !seen.has(m.id))
    const into = out.find((x) => x.name === g.name)
    if (into) into.members.push(...fresh)
    else out.push({ ...g, members: fresh })
  }
  const rank = (n: string) => (n === 'Offline' ? 2 : n === 'Online' ? 1 : 0)
  return out.sort((x, y) => rank(x.name) - rank(y.name))
}

export function MemberList({ account, chat, version, onClose, onOpened }: { account: string; chat: string; version: number; onClose: () => void; onOpened: (chat: string) => void }) {
  const [q, setQ] = useState('')
  const [list, setList] = useState<List | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const url = `/linked/${enc(account)}/chats/${enc(chat)}/members`
  const asked = useRef(url)

  useEffect(() => {
    let alive = true
    setProblem(null)
    // Another server's members are never shown under this one's name.
    if (asked.current !== url) setList(null)
    asked.current = url
    const t = window.setTimeout(() => {
      setBusy(true)
      void coreGet<List>(`${url}${q.trim() ? `?q=${enc(q.trim())}` : ''}`).then((l) => { if (!alive) return; setList(l); setBusy(false) }, (e: Error) => { if (!alive) return; setProblem(e.message); setList(null); setBusy(false) })
    }, q ? 300 : 0)
    return () => { alive = false; window.clearTimeout(t) }
  }, [url, q])

  const more = async () => {
    if (!list?.next) return
    setBusy(true)
    try {
      const page = await coreGet<List>(`${url}?after=${enc(list.next)}`)
      if (asked.current !== url) return
      setList({ ...page, shown: list.shown + page.shown, groups: merge(list.groups, page.groups) })
    } catch (e) { toast(`Not read. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(false)
  }
  const message = (m: Member) => void coreSend<{ id: string }>('POST', `/linked/${enc(account)}/people/${enc(m.id)}/direct`).then((c) => onOpened(c.id), (e: Error) => toast(`Not opened. ${e.message}`, undefined, 'task-failed'))

  const said = !list ? '' : list.how === 'all' ? `Every member${list.count ? ` · ${list.count.toLocaleString()}` : ''}`
    : list.how === 'search' ? `Found by name · ${list.shown}`
    : list.how === 'seen' ? 'Those seen speaking here: Discord did not list the members'
    : `The ${list.shown.toLocaleString()} who joined most recently${list.count ? `, of ${list.count.toLocaleString()}` : ''}`

  return (
    <aside className="wa__details dc__list" aria-label="Members">
      <div className="app-side__head"><span className="d-type-headline">Members</span><Button size="sm" variant="ghost" iconOnly aria-label="Close the member list" onClick={onClose}><Icon icon={X} /></Button></div>
      <label className="d-input-wrap"><Icon icon={Search} /><input className="d-input" type="search" placeholder="Find a member by name" aria-label="Find a member" value={q} onChange={(e) => setQ(e.target.value)} /></label>
      <div className="dc__list-scroll">
        {list && <p className="d-type-caption d-text-tertiary dc__list-how">{said}</p>}
        {problem && <p className="app-empty">Not read: {problem}</p>}
        {!list && !problem && <p className="app-empty"><Glyph name="task-running" busy /> Asking Discord…</p>}
        {list?.groups.map((g) => (
          <section key={g.name} aria-label={g.name}>
            <p className="dc__cat">{g.name} — {g.members.length}</p>
            {g.members.map((m) => (
              <Menu key={m.id} align="start" trigger={
                <button type="button" className="dc__person dc__member" data-status={m.status === 'invisible' ? 'offline' : m.status}>
                  <span className="dc__face"><Picture account={account} who={m.id} name={m.name} version={version} /><i aria-label={STATUS[m.status] ?? m.status} /></span>
                  <span className="dc__member-name" style={{ color: hex(m.color) }}>{m.name}</span>
                  {m.bot && <span className="d-badge d-badge--outline">bot</span>}
                </button>
              } items={[
                { kind: 'label', label: `${m.name}${m.username ? ` · @${m.username}` : ''}${m.roles.length ? ` · ${m.roles.join(', ')}` : ''}` },
                ...(m.bot ? [] : [{ label: 'Message', lead: <Icon icon={MessageCircle} size="sm" />, onSelect: () => message(m) }]),
                ...(m.username ? [{ label: 'Copy the username', lead: <Icon icon={AtSign} size="sm" />, onSelect: () => void copyText(m.username!) }] : []),
                { label: 'Copy the user id', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(m.id) },
              ]} />
            ))}
          </section>
        ))}
        {list && !list.groups.length && <p className="app-empty">{q ? 'No member’s name starts with that.' : 'No members were listed.'}</p>}
        {list?.next && !q && <Button size="sm" variant="ghost" disabled={busy} onClick={() => void more()}>{busy ? 'Reading…' : 'Show 1,000 more'}</Button>}
      </div>
    </aside>
  )
}
