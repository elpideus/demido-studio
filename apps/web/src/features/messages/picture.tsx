/* Faces in the chat apps: a profile picture, fetched once and those that are missing remembered; letters or a sign where
   there is none; and the ticks of the person's own messages. */
import { useEffect, useState } from 'react'
import { Check, CheckCheck, Megaphone, UsersRound } from 'lucide-react'
import { Icon } from '@/ui'
import { Face } from '@/ui/list'
import { api } from './carried'
import { base, nameOf, type Chat } from './chat'

type Size = 'sm' | 'md' | 'lg' | 'xl'
const missing = new Set<string>()

/** `version` goes up when a picture changed at the service. */
export function Picture({ account, who, name, group, channel, size = 'md', version = 0 }: { account: string; who: string; name: string; group?: boolean; channel?: boolean; size?: Size; version?: number }) {
  const key = `${account}/${who}/${version}`
  const [none, setNone] = useState(missing.has(key))
  useEffect(() => setNone(missing.has(key)), [key])
  if (none) return <Face name={name} seed={seedOf(who)} size={size} icon={channel ? Megaphone : group ? UsersRound : undefined} />
  return (
    <span className="d-face" data-size={size} aria-hidden="true">
      <img src={api(`${base(account)}/pictures/${encodeURIComponent(who)}${version ? `?v=${version}` : ''}`)} alt="" loading="lazy" draggable={false} onError={() => { missing.add(key); setNone(true) }} />
    </span>
  )
}

/** A chat's own face. */
export const ChatFace = ({ account, chat: c, size, version }: { account: string; chat: Chat; size?: Size; version?: number }) => (
  <Picture account={account} who={c.extra?.secret?.peer ?? c.id} name={nameOf(c)} group={c.kind !== 'direct' && c.kind !== 'secret'} channel={c.kind === 'channel'} size={size} version={version} />
)

/** The colour a person's name has in a group, always the same one. */
export const hueOf = (who: string) => ([...who].reduce((n, c) => (n * 31 + c.codePointAt(0)!) % 360, 7) * 137) % 360
/** For their face the same colour: the shared `Face` takes the hue from its seed, and ids that count up are all but one
    colour there. */
const seedOf = (who: string) => String.fromCodePoint(((hueOf(who) + 143) % 360) + 360)

export function Ticks({ state }: { state: string | null }) {
  if (!state) return null
  if (state === 'sent') return <Icon icon={Check} size="sm" label="Sent" />
  const seen = state === 'read' || state === 'played'
  return <span className="wa__ticks" data-seen={seen ? '' : undefined}><Icon icon={CheckCheck} size="sm" label={seen ? 'Read' : 'Delivered'} /></span>
}
