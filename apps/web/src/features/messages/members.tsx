/* A Discord server's member list (DECISIONS G48), beside the channel as in Discord's own app: the roles shown apart,
   highest first, then Online, then Offline. The core asks Discord as Discord documents it for a person's account:
   every member for someone who may manage roles, kick or ban there; else the 10,000 who joined most recently,
   1,000 at a time; and up to 100 by a name typed. A member opens a direct message with them. */
import { useEffect, useRef, useState, type CSSProperties } from 'react'
import { AtSign, Copy, MessageCircle } from 'lucide-react'
import { coreGet, coreSend } from '@/data/core'
import { toast } from '@/data/toasts'
import { Button, Glyph, Icon, Menu, Skeleton } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { plural } from '@/ui/format'
import { Find, Group as Heading, List as Rows, Some } from '@/ui/list'
import { Picture } from './picture'
import './members.css'

interface Member { id: string; name: string; username?: string | null; bot: boolean; status: string; color: number; roles: string[] }
interface Group { name: string; color: number; members: Member[] }
interface List { server: string; count: number | null; how: 'all' | 'recent' | 'search' | 'seen'; shown: number; next: string | null; groups: Group[] }

const enc = encodeURIComponent
export const STATUS: Record<string, string> = { online: 'Online', idle: 'Away', dnd: 'Do not disturb', offline: 'Offline' }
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

export function MemberList({ account, chat, version, onOpened }: { account: string; chat: string; version: number; onOpened: (chat: string) => void }) {
  const [q, setQ] = useState('')
  const [list, setList] = useState<List | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [tries, setTries] = useState(0)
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
  }, [url, q, tries])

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

  const said = !list ? '' : list.how === 'all' ? (list.count ? `All ${plural(list.count, 'member')}` : 'Every member')
    : list.how === 'search' ? `${plural(list.shown, 'member')} found by name`
    : list.how === 'seen' ? 'Those seen speaking here: Discord did not list the members'
    : `The ${plural(list.shown, 'member')} who joined last${list.count ? `, of ${plural(list.count, 'member').split(' ')[0]}` : ''}`

  return (
    <div className="dc__list">
      <Find main={false} value={q} onChange={setQ} label="Find a member" busy={busy} />
      {list && <p className="dc__list-how">{said}</p>}
      {problem && <div className="chats__problem"><p>The members were not read. {problem}</p><Button size="sm" onClick={() => setTries((n) => n + 1)}>Try again</Button></div>}
      {!list && !problem && <Skeleton rows={8} lead />}
      <Rows label="Members">
        {list?.groups.map((g) => (
          <Heading key={g.name} label={g.name} end={g.members.length} fold={`members.${g.name}`}>
            <Some of={g.members} first={100}>{(m) => (
              <Menu key={m.id} align="start" trigger={
                <button type="button" className="d-row dc__member" data-item={m.name} data-status={m.status === 'invisible' ? 'offline' : m.status}>
                  <span className="d-row__lead dc__face"><Picture account={account} who={m.id} name={m.name} size="sm" version={version} /><i role="img" aria-label={STATUS[m.status] ?? m.status} /></span>
                  <span className="d-row__text"><span className="d-row__title" dir="auto" style={{ '--_c': hex(m.color) } as CSSProperties} data-role={m.color ? '' : undefined}>{m.name}</span></span>
                  {m.bot && <span className="d-badge d-badge--outline">bot</span>}
                </button>
              } items={[
                { kind: 'label', label: `${m.name}${m.username ? ` · @${m.username}` : ''}${m.roles.length ? ` · ${m.roles.join(', ')}` : ''}` },
                ...(m.bot ? [] : [{ label: 'Message', lead: <Icon icon={MessageCircle} size="sm" />, onSelect: () => message(m) }]),
                ...(m.username ? [{ label: 'Copy the username', lead: <Icon icon={AtSign} size="sm" />, onSelect: () => void copyText(m.username!) }] : []),
                { label: 'Copy the user id', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(m.id) },
              ]} />
            )}</Some>
          </Heading>
        ))}
      </Rows>
      {list && !list.groups.length && <p className="app-empty">{q ? 'No member’s name starts with that.' : 'No members were listed.'}</p>}
      {list?.next && !q && <Button size="sm" variant="ghost" disabled={busy} onClick={() => void more()}>{busy ? <><Glyph name="task-running" busy />Reading…</> : 'Show 1,000 more'}</Button>}
    </div>
  )
}
