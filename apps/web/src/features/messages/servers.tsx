/* Discord's servers as Discord's own app lays them out (DECISIONS G64): in the person's order, with their folders and
   pictures; and the channels of one, in the groups and the order its owners gave them, each thread the person follows under
   its channel. A channel they may not see is left out; a group that is folded still shows what is new in it.

   Rows that Demido kept before it knew of any of this name their server by its name alone, and are shown by what they are. */
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { AtSign, Folder as FolderIcon, FolderOpen, UsersRound } from 'lucide-react'
import { coreGet, onCoreEvent } from '@/data/core'
import { refresh, useRead } from '@/data/read'
import { setSetting, useSetting } from '@/data/settings'
import { Icon, type MenuEntry } from '@/ui'
import { Group, List, Place as PlaceRow, Some } from '@/ui/list'
import { api } from './carried'
import { base, type Chat } from './chat'
import { mutedNow } from './mute'

/** One of a server's own emoji. `usable`: Discord lets this account send it there. */
export interface ServerEmoji { id: string; name: string; moving?: boolean; usable?: boolean }
export interface Server {
  id: string
  name: string
  position: number
  said: {
    icon?: string | null
    folder?: { id: string; name?: string | null; color?: number | null } | null
    groups?: { id: string; name: string; muted_until?: number }[]
    /** `named`: anyone may mention it. */
    roles?: Record<string, { name: string; color?: number | null; named?: boolean }>
    mine?: string[]
    emoji?: ServerEmoji[]
    /** With Nitro, any server's emoji go anywhere. */
    anywhere?: boolean
    muted_until?: number
    owner?: boolean
  }
}
const NONE: Server[] = []
/** The person's own chats, in the place of a server. */
export const HOME = 'home'
/** Their friends, in the place of a server. */
export const FRIENDS = 'friends'

/** The servers of a Discord account in the person's order, and after them those known by their channels alone. */
export function useServers(account: string, on: boolean, chats: Chat[]): Server[] {
  const key = `linked/${account}/servers`
  const told = useRead<Server[]>(on ? key : null, () => coreGet<Server[]>(`${base(account)}/servers`)).data ?? NONE
  useEffect(() => (on ? onCoreEvent('linked.places', (e) => { if (e.subject === account) refresh(key) }) : undefined), [account, on])
  const named = on ? [...new Set(chats.filter((c) => c.place && !c.extra?.server).map((c) => c.place!))].join('\n') : ''
  return useMemo(() => {
    const all = [...told].sort((a, b) => a.position - b.position || a.name.localeCompare(b.name))
    const known = new Set(all.map((s) => s.name))
    return [...all, ...named.split('\n').filter((n) => n && !known.has(n)).map((n): Server => ({ id: `~${n}`, name: n, position: Infinity, said: {} }))]
  }, [told, named])
}
/** Which server a chat is of; none for one of the person's own. */
export function serverOf(c: Chat, servers: Server[]): string | null {
  if (!c.place && !c.extra?.server) return null
  return c.extra?.server ?? servers.find((s) => s.name === c.place)?.id ?? `~${c.place}`
}

/** A server's sign, from the first letters of its name. */
const initials = (name: string) => {
  const words = name.split(/\s+/).map((w) => [...w].find((c) => /[\p{L}\p{N}]/u.test(c))).filter(Boolean)
  return (words.length > 1 ? words.slice(0, 2).join('') : [...name].slice(0, 2).join('')).toLocaleUpperCase()
}
const gone = new Set<string>()
/** A server's picture, or its letters. */
export function ServerFace({ account, server: s }: { account: string; server: Server }) {
  const src = s.said.icon ? api(`${base(account)}/pictures/${encodeURIComponent(`server:${s.id}:${s.said.icon}`)}`) : null
  const [failed, setFailed] = useState<string | null>(() => (src && gone.has(src) ? src : null))
  return <span className="chats__server" aria-hidden="true">{src && failed !== src ? <img src={src} alt="" loading="lazy" draggable={false} onError={() => { gone.add(src); setFailed(src) }} /> : initials(s.name)}</span>
}

/** What is new in some chats: how often the person is named, and whether there is anything else they did not mute. */
const newsOf = (chats: Chat[]) => {
  const seen = chats.filter((c) => c.unread > 0 && !c.extra?.hidden)
  return { named: seen.reduce((n, c) => n + (c.mentions ?? 0), 0), any: seen.some((c) => !mutedNow(c.muted_until)) }
}
const Dot = () => <span className="d-unread chats__dot" role="img" aria-label="New messages" />

/** The servers as places of the app. Direct messages first. */
export function ServerPlaces({ account, servers, chats, current, friends, onPick, menuOf }: { account: string; servers: Server[]; chats: Chat[]; /** The friends, at `FRIENDS`: how many ask to be one. */ friends: number; /** None: another page is shown. */ current: string | null; onPick: (id: string) => void; menuOf: (s: Server) => MenuEntry[] }) {
  const by = useMemo(() => { const m = new Map<string, Chat[]>(); for (const c of chats) { const id = serverOf(c, servers) ?? HOME; m.get(id)?.push(c) ?? m.set(id, [c]) } return m }, [chats, servers])
  const one = (s: Server, sub = false) => {
    const { named, any } = newsOf(by.get(s.id) ?? [])
    return <PlaceRow key={s.id} icon={<ServerFace account={account} server={s} />} name={s.name} sub={sub} count={named} tone="danger" end={!named && any && !mutedNow(s.said.muted_until) ? <Dot /> : undefined} current={current === s.id} opens={false} onSelect={() => onPick(s.id)} menu={menuOf(s)} />
  }
  // Those of one folder stand together, where the first of them stands.
  const parts: (Server | { folder: NonNullable<Server['said']['folder']>; its: Server[] })[] = []
  for (const s of servers) {
    const f = s.said.folder, last = f && parts.find((p) => 'its' in p && p.folder.id === f.id)
    if (last && 'its' in last) last.its.push(s)
    else parts.push(f ? { folder: f, its: [s] } : s)
  }
  return (
    <List label="Servers">
      <PlaceRow icon={AtSign} name="Direct messages" count={(by.get(HOME) ?? []).filter((c) => c.unread > 0 || c.marked).length} current={current === HOME} opens={false} onSelect={() => onPick(HOME)} />
      <PlaceRow icon={UsersRound} name="Friends" count={friends || undefined} tone="danger" current={current === FRIENDS} opens={false} onSelect={() => onPick(FRIENDS)} />
      {servers.length > 0 && <Group label="Servers">
        {parts.map((p) => ('its' in p ? <ServerFolder key={`f${p.folder.id}`} account={account} folder={p.folder} its={p.its} current={current} news={newsOf(p.its.flatMap((s) => by.get(s.id) ?? []))}>{(s) => one(s, true)}</ServerFolder> : one(p)))}
      </Group>}
    </List>
  )
}

/** Servers the person put together. Shut, it says what is new in them. */
function ServerFolder({ account, folder, its, current, news, children }: { account: string; folder: NonNullable<Server['said']['folder']>; its: Server[]; current: string | null; news: { named: number; any: boolean }; children: (s: Server) => ReactNode }) {
  const key = `ui.shut.servers.${account}.${folder.id}`
  const shut = useSetting<boolean>(key, false)
  const name = folder.name || its.map((s) => s.name).join(', ')
  return (
    <>
      <PlaceRow icon={<span className="chats__server chats__server--folder" style={folder.color ? { color: `#${folder.color.toString(16).padStart(6, '0')}` } : undefined} aria-hidden="true"><Icon icon={shut ? FolderIcon : FolderOpen} /></span>} name={name} opens={false} onSelect={() => setSetting(key, shut ? undefined : true)}
        count={shut ? news.named : undefined} tone="danger" end={shut && !news.named && news.any ? <Dot /> : undefined} />
      {(shut ? its.filter((s) => s.id === current) : its).map(children)}
    </>
  )
}

const isVoice = (c: Chat) => c.kind === 'voice'
/** The order of a server's channels: as its owners put them, those for talking after those for writing. */
const inPlace = (a: Chat, b: Chat) => Number(isVoice(a)) - Number(isVoice(b)) || (a.extra?.order ?? 0) - (b.extra?.order ?? 0) || a.id.length - b.id.length || (a.id < b.id ? -1 : 1)
/** Channels by what they are, for those kept before their groups were known. */
const KINDS = [
  { id: 'text', name: 'Text channels', of: (c: Chat) => !isVoice(c) && c.name.startsWith('#') },
  { id: 'threads', name: 'Threads', of: (c: Chat) => !isVoice(c) && !c.name.startsWith('#') },
  { id: 'voice', name: 'Voice channels', of: isVoice },
]
/** Whether Discord's app lists it: a channel the person may see, a thread or post they follow, or one that names them. */
const listed = (c: Chat, open: string | null) => c.id === open || (!c.extra?.hidden && (!c.extra?.parent || (Boolean(c.extra.joined) && !c.extra.over) || (c.unread > 0 && (c.mentions ?? 0) > 0)))

/** The channels of a server. `finding`: words are looked for, so a thread that has them is shown also when it is not followed. */
export function Channels({ account, server, chats, open, finding, row, menuOf }: { account: string; server: Server | undefined; chats: Chat[]; open: string | null; finding: boolean; row: (c: Chat) => ReactNode; menuOf: (group: { id: string; name: string; muted_until?: number }) => MenuEntry[] }) {
  if (!server) return null
  const fold = (id: string) => `ui.shut.chats.${account}.${server.id}.${id}`
  const its = chats.filter((c) => (finding ? !c.extra?.hidden || c.id === open : listed(c, open)))
  if (!its.some((c) => c.extra?.server)) {
    return KINDS.map((k) => { const of = its.filter(k.of); return of.length ? <Category key={k.id} name={k.name} fold={fold(k.id)} finding={finding} of={of} open={open} row={row} /> : null })
  }
  const threads = its.filter((c) => c.extra?.parent), channels = its.filter((c) => !c.extra?.parent).sort(inPlace)
  const there = new Set(channels.map((c) => c.id))
  const withThreads = (group: string | undefined) => {
    const of = channels.filter((c) => c.extra?.group === group)
    const alone = threads.filter((t) => !there.has(t.extra!.parent!) && t.extra?.group === group)
    return [...of.flatMap((c) => [c, ...threads.filter((t) => t.extra?.parent === c.id).sort((a, b) => (b.last_at ?? 0) - (a.last_at ?? 0))]), ...alone]
  }
  const groups = server.said.groups ?? [], known = new Set(groups.map((g) => g.id))
  // One whose group is not known stands with those that have none.
  const loose = [...withThreads(undefined), ...channels.filter((c) => c.extra?.group && !known.has(c.extra.group))]
  return (
    <>
      <Some of={loose}>{row}</Some>
      {groups.map((g) => { const of = withThreads(g.id); return of.length ? <Category key={g.id} name={g.name} fold={fold(g.id)} finding={finding} of={of} open={open} row={row} menu={menuOf(g)} /> : null })}
    </>
  )
}

/** A group of channels. Folded, it shows what is new in it and what is open. */
function Category({ name, fold, finding, of, open, row, menu }: { name: string; fold: string; finding: boolean; of: Chat[]; open: string | null; row: (c: Chat) => ReactNode; menu?: MenuEntry[] }) {
  const shut = useSetting<boolean>(fold, false) && !finding
  const few = shut ? of.filter((c) => c.id === open || (c.unread > 0 && (!mutedNow(c.muted_until) || (c.mentions ?? 0) > 0))) : of
  return (
    <>
      <Group label={name} end={of.length} open={!shut} onToggle={() => setSetting(fold, shut ? undefined : true)} menu={menu} />
      <Some of={few}>{row}</Some>
    </>
  )
}
