/* A Discord account's friends (DECISIONS G71): those who ask to be one first, then who is online, who is not, whom the
   person asked, and whom they blocked. Discord tells all of it when the account connects. Pressing a friend opens the chat
   with them, also where there was none yet. */
import { useEffect, useState } from 'react'
import { Ban, Check, MessageCircle, Undo2, UserMinus, X } from 'lucide-react'
import { coreGet, coreSend, onCoreEvent } from '@/data/core'
import { change as changeHere, refresh, useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Dialog, Icon, Skeleton, type MenuEntry } from '@/ui'
import { Group, List, Row, Some } from '@/ui/list'
import { base } from './chat'
import { STATUS } from './members'
import { Picture } from './picture'

export interface Friend { id: string; name: string; username?: string | null; state: 'friend' | 'asks' | 'asked' | 'blocked'; status?: string | null }
const keyOf = (account: string) => `linked/${account}/friends`

/** The friends of an account, as Discord says them; `why`: they were not read. */
export function useFriends(account: string, on: boolean): { friends?: Friend[]; why?: string } {
  const key = keyOf(account)
  const { data, error } = useRead<Friend[]>(on ? key : null, () => coreGet<Friend[]>(`${base(account)}/friends`))
  useEffect(() => (on ? onCoreEvent('linked.friends', (e) => { if (e.subject === account) refresh(key) }) : undefined), [account, on])
  // Who comes and goes is told of everyone the person shares a server with: only friends are shown here.
  useEffect(() => (on && data ? onCoreEvent('linked.presence', (e) => { if (e.subject === account && data.some((f) => f.id === e.data.who)) refresh(key) }) : undefined), [account, on, data])
  return { friends: data, why: error ?? undefined }
}

const isOn = (f: Friend) => Boolean(f.status) && f.status !== 'offline' && f.status !== 'invisible'

export function FriendList({ account, friends, why, find, version, onWrite }: { account: string; friends?: Friend[]; why?: string; /** Only those whose name holds this. */ find: string; version: number; onWrite: (who: string) => void }) {
  const [busy, setBusy] = useState('')
  const [asked, setAsked] = useState<{ who: Friend; what: 'remove' | 'block' } | null>(null)
  const key = keyOf(account)
  const at = `${base(account)}`
  /** `state`: what they are once it is done, shown at once; none: they are not in the list any more. */
  const change = async (f: Friend, send: () => Promise<unknown>, state: Friend['state'] | null, done: string) => {
    setBusy(f.id)
    try {
      await send()
      changeHere<Friend[]>(key, (was) => was?.flatMap((x) => (x.id !== f.id ? [x] : state ? [{ ...x, state }] : [])))
      toast(done); refresh(key)
    } catch (e) { toast(`Not done. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy('')
  }
  const answer = (f: Friend, on: boolean, done: string) => void change(f, () => coreSend('PUT', `${at}/friends/${encodeURIComponent(f.id)}`, { on }), on ? 'friend' : null, done)
  const block = (f: Friend, on: boolean) => void change(f, () => coreSend('POST', `${at}/people/${encodeURIComponent(f.id)}/block`, { on }), on ? 'blocked' : null, on ? `${f.name} is blocked.` : `${f.name} is unblocked.`)
  if (!friends) return why ? <div className="chats__problem"><p>Your friends were not read. {why}</p><Button size="sm" onClick={() => refresh(key)}>Try again</Button></div> : <Skeleton rows={6} lead />
  const shown = friends.filter((f) => !find || `${f.name} ${f.username ?? ''}`.toLocaleLowerCase().includes(find))
  const of = (state: Friend['state']) => shown.filter((f) => f.state === state)
  const mates = of('friend'), online = mates.filter(isOn), away = mates.filter((f) => !isOn(f)), asks = of('asks')
  const face = (f: Friend) => <span className="dc__face" data-status={f.status === 'invisible' ? 'offline' : f.status ?? undefined}><Picture account={account} who={f.id} name={f.name} version={version} />{f.status && <i role="img" aria-label={STATUS[f.status] ?? STATUS.offline} />}</span>
  const under = (f: Friend) => (f.status && isOn(f) ? STATUS[f.status] : null) ?? (f.username ? `@${f.username}` : undefined)
  const row = (f: Friend, menu: MenuEntry[]) => (
    <Row key={f.id} title={f.name} sub={under(f)} lead={face(f)} opens={f.state === 'friend'} onSelect={f.state === 'friend' ? () => onWrite(f.id) : undefined} menu={menu} menuLabel={`What to do with ${f.name}`} />
  )
  const friend = (f: Friend) => row(f, [
    { label: 'Write a message', lead: <Icon icon={MessageCircle} size="sm" />, onSelect: () => onWrite(f.id) },
    { kind: 'sep' },
    { label: 'Remove from friends…', lead: <Icon icon={UserMinus} size="sm" />, danger: true, onSelect: () => setAsked({ who: f, what: 'remove' }) },
    { label: 'Block…', lead: <Icon icon={Ban} size="sm" />, danger: true, onSelect: () => setAsked({ who: f, what: 'block' }) },
  ])
  return (
    <List label="Friends">
      {asks.length > 0 && (
        <Group label="Asking to be your friend" end={asks.length}>
          {asks.map((f) => (
            <div key={f.id} className="grp__ask chats__asks">
              {face(f)}
              <span className="grp__asker"><span dir="auto">{f.name}</span>{f.username && <span className="d-text-tertiary">@{f.username}</span>}</span>
              <Button size="sm" variant="ghost" iconOnly disabled={busy === f.id} aria-label={`Say no to ${f.name}`} onClick={() => answer(f, false, `You said no to ${f.name}. They are not told.`)}><Icon icon={X} size="sm" /></Button>
              <Button size="sm" disabled={busy === f.id} aria-label={`Accept ${f.name}`} onClick={() => answer(f, true, `${f.name} is your friend now.`)}><Icon icon={Check} size="sm" />Accept</Button>
            </div>
          ))}
        </Group>
      )}
      {online.length > 0 && <Group label="Online" end={online.length}><Some of={online}>{friend}</Some></Group>}
      {away.length > 0 && <Group label="Offline" end={away.length} fold={`friends.${account}.offline`}><Some of={away}>{friend}</Some></Group>}
      {of('asked').length > 0 && <Group label="You asked" end={of('asked').length}>{of('asked').map((f) => row(f, [{ label: 'Take it back', lead: <Icon icon={Undo2} size="sm" />, onSelect: () => answer(f, false, `${f.name} is no longer asked.`) }]))}</Group>}
      {of('blocked').length > 0 && <Group label="Blocked" end={of('blocked').length} fold={`friends.${account}.blocked`}>{of('blocked').map((f) => row(f, [{ label: 'Unblock', lead: <Icon icon={Ban} size="sm" />, onSelect: () => block(f, false) }]))}</Group>}
      {!shown.length && <p className="app-empty">{find ? 'Nobody of that name.' : 'No friends on Discord yet.'}</p>}
      {!find && <p className="chats__aside">To ask somebody new, use Discord’s own app: it checks there that you are a person.</p>}
      {asked && <Dialog open onOpenChange={(o) => !o && setAsked(null)} title={asked.what === 'block' ? `Block ${asked.who.name}?` : `Remove ${asked.who.name} from your friends?`}
        text={asked.what === 'block' ? 'They can no longer write to you, and are no longer your friend.' : 'They are not told. To be friends again, one of you has to ask.'}
        actions={<><Button onClick={() => setAsked(null)}>Cancel</Button><Button variant="danger" onClick={() => { const { who, what } = asked; setAsked(null); if (what === 'block') block(who, true); else answer(who, false, `${who.name} is no longer your friend.`) }}>{asked.what === 'block' ? 'Block' : 'Remove'}</Button></>} />}
    </List>
  )
}
