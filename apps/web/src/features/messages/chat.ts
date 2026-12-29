/* A chat, a message and what they hold, as the core gives them, and the few words that are said about them. */
import type { MenuEntry } from '@/ui'
import { clock, daysAgo, moment, shortTime } from '@/ui/format'
import type { Link, Media } from './carried'
import type { Entity } from './words'

export type { Media } from './carried'

/** A button under a bot's message. */
export interface BotButton { text: string; kind: string; url?: string; data?: string; copy?: string }
export interface Extra { ttl?: number; expires?: number; counts?: { emoji: string; count: number }[]; topic?: string; comments?: { count: number; group: string }; entities?: Entity[]; buttons?: BotButton[][]; keyboard?: { rows?: { text: string }[][]; hide?: boolean; placeholder?: string }; link?: Link; album?: string; service?: boolean; views?: number; post?: boolean; author?: string; mentions?: string[] }
export interface Member { id: string; name?: string | null; admin?: boolean }
export interface Chat {
  account: string; id: string; name: string
  kind: 'direct' | 'group' | 'channel' | 'voice' | 'community' | 'secret'
  place: string | null; last_at: number | null; last_text: string
  unread: number; pinned: boolean; archived: boolean; muted_until: number; about: string | null; members: Member[] | null; marked: boolean
  extra: { bot?: boolean; contact?: boolean; own?: boolean; blocked?: boolean; username?: string | null; community?: string | null; announcements?: boolean; general?: boolean; followers?: number | null; verified?: boolean; role?: string | null; forum?: boolean; secret?: { state: 'asked' | 'requested' | 'ready' | 'closed' | 'elsewhere'; peer: string; ttl: number; creator: boolean } } | null
}
export interface Line {
  chat: string; id: string; from_id: string; from_name: string; mine: boolean; text: string; at: number; media: Media | null; file: boolean
  quote: { id: string; from_id?: string | null; text?: string } | null
  reactions: { from_id: string; from_name?: string; mine?: boolean; emoji: string }[]
  edited: boolean; deleted: boolean; forwarded: boolean; state: string | null; extra: Extra | null; starred: boolean; pinned: boolean
  /** Messages after this one, and before the next, are missing. */
  gap?: boolean
}
/** A Telegram forum's topic, as Telegram lists it (G39). */
export interface Topic { id: string; title: string; color: number; emoji?: string | null; closed: boolean; pinned: boolean; hidden: boolean; unread: number; top: string }
export interface Folder { id: number; title: string; emoji?: string | null; include: string[]; pinned: string[]; exclude: string[]; contacts?: boolean; non_contacts?: boolean; groups?: boolean; channels?: boolean; bots?: boolean; exclude_muted?: boolean; exclude_read?: boolean; exclude_archived?: boolean }
export interface Presence { online: boolean; last_seen: number | null }
/** Who somebody is, or what a group is, as the service says it now. */
export interface Info { about?: string | null; phone?: string | null; username?: string | null; members?: Member[]; business?: boolean; blocked?: boolean; followers?: number | null }

/** What is shown large, over everything. */
export type Show = (src: string, kind: 'image' | 'video') => void
export type MenuOf = (c: Chat) => MenuEntry[]

export const base = (account: string) => `/linked/${encodeURIComponent(account)}`
export const chatPath = (account: string, chat: string) => `${base(account)}/chats/${encodeURIComponent(chat)}`
export const linePath = (account: string, l: { chat: string; id: string }) => `${chatPath(account, l.chat)}/messages/${encodeURIComponent(l.id)}`

export const nameOf = (c: { id: string; name: string }) => (c.id.endsWith('@lid') && c.name === c.id.split('@')[0] ? 'Not in your contacts' : c.name)
/** Somebody of a group: their name, or their number. */
export const memberName = (m: Member) => m.name ?? (m.id.endsWith('@s.whatsapp.net') ? `+${m.id.split('@')[0]}` : 'Not in your contacts')
/** When somebody was last there: "last seen today at 14:02", "last seen Fri at 14:02". */
const lastSeen = (at: number) => `last seen ${daysAgo(at) < 2 ? moment(at, true) : `${shortTime(at)} at ${clock(at)}`}`
export const seenAt = (p: Presence | null) => (!p ? null : p.online ? 'online' : p.last_seen ? lastSeen(p.last_seen) : null)

/** A secret chat's timer, as a person says it; and the timers offered, as Telegram's apps offer them. */
export const lasting = (s: number) => {
  const [n, unit] = s < 60 ? [s, 'second'] : s < 3600 ? [Math.round(s / 60), 'minute'] : s < 86400 ? [Math.round(s / 3600), 'hour'] : s < 604800 ? [Math.round(s / 86400), 'day'] : [Math.round(s / 604800), 'week']
  return `${n} ${unit}${n === 1 ? '' : 's'}`
}
export const TIMERS = [0, 5, 30, 60, 3600, 86400, 604800]

/** A name for one short line that cannot end itself with "…", as an empty box cannot. */
export const brief = (name: string, most = 32) => { const all = [...name]; return all.length > most ? `${all.slice(0, most - 1).join('').trimEnd()}…` : name }
/** Whether a bubble shows a picture, close to its edges. */
export const hasPicture = (l: { media: Media | null; deleted?: boolean }) => !!l.media && !l.deleted && !l.media.round && ['image', 'video', 'gif'].includes(l.media.kind)
/** Which way words run, by their first letter: a message's time stands after its last word at either end. */
export const wayOf = (words: string) => (/^[^\p{L}]*[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufefc]/u.test(words) ? 'rtl' : 'ltr')

const KINDS: Record<string, string> = { image: 'Photo', video: 'Video', gif: 'GIF', voice: 'Voice message', audio: 'Audio', document: 'Document', location: 'Location', contact: 'Contact' }
/** What a message carries, in a word or two. */
export const carries = (m: Media) => (m.kind === 'poll' ? m.question ?? 'Poll' : m.kind === 'sticker' ? `${m.emoji ?? ''} Sticker`.trim() : m.kind === 'document' ? m.name ?? 'Document' : KINDS[m.kind] ?? 'A file')
export const visual = (l: Line) => !!l.media && ['image', 'video'].includes(l.media.kind) && !l.media.round && !l.deleted

/** Whether a chat is in one of the person's Telegram folders, by its own rules. */
export function inFolder(f: Folder, c: Chat) {
  if (f.exclude.includes(c.id)) return false
  if (f.include.includes(c.id) || f.pinned.includes(c.id)) return true
  if (f.exclude_archived && c.archived) return false
  if (f.exclude_muted && c.muted_until !== 0) return false
  if (f.exclude_read && !c.unread && !c.marked) return false
  const bot = !!c.extra?.bot
  if (c.kind === 'group') return !!f.groups
  if (c.kind === 'channel') return !!f.channels
  if (bot) return !!f.bots
  return c.extra?.contact ? !!f.contacts : !!f.non_contacts
}

/** A WhatsApp channel: followed, not a chat of the person's own; only its owner and admins post there (G38). */
export const isFollowed = (service: string, c: Chat | null) => service === 'whatsapp' && c?.kind === 'channel'
/** Chats that can be cleared and deleted: not a WhatsApp channel, and not a Telegram supergroup. */
export const isOwn = (service: string, c: Chat) => !isFollowed(service, c) && !(service === 'telegram' && c.id.startsWith('-100'))
