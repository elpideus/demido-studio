/* A chat, a message and what they hold, as the core gives them, and the few words that are said about them. */
import type { MenuEntry } from '@/ui'
import { clock, daysAgo, moment, shortTime } from '@/ui/format'
import type { Link, Media } from './carried'
import { mutedNow } from './mute'
import type { Entity } from './words'

export type { Media } from './carried'

/** A button under a bot's message. */
export interface BotButton { text: string; kind: string; url?: string; data?: string; copy?: string }
/** What a bot or a program shows in a frame of its own under its words (Discord). */
export interface Card { title?: string | null; text?: string | null; color?: number | null; by?: string | null; foot?: string | null; fields?: { name?: string | null; value?: string | null; inline?: boolean }[]; /** Where its title leads; it has a picture. */ url?: string; photo?: boolean }
export interface Extra {
  /** It names the person, as its service says; with whom else, and what they are called (Discord). */
  for_me?: boolean | 'quietly'; everyone?: boolean; names?: Record<string, string>
  /** The files of one Discord message after its first; the thread begun on it. */
  more?: Media[]; cards?: Card[]; thread?: { id: string; name: string; count?: number | null }
  /** Somebody kept it where the others disappear (WhatsApp). */
  stays?: boolean
  ttl?: number; expires?: number; counts?: { emoji: string; count: number }[]; topic?: string; comments?: { count: number; group: string }; entities?: Entity[]; buttons?: BotButton[][]; keyboard?: { rows?: { text: string }[][]; hide?: boolean; placeholder?: string }; link?: Link; album?: string; service?: boolean; views?: number; post?: boolean; author?: string; mentions?: string[]
}
export interface Member { id: string; name?: string | null; admin?: boolean }
/** A forum's tag. `guarded`: the server's moderators set it. */
export interface Tag { id: string; name: string; emoji?: string | null; guarded?: boolean }
export interface Chat {
  account: string; id: string; name: string
  kind: 'direct' | 'group' | 'channel' | 'voice' | 'community' | 'secret' | 'forum'
  place: string | null; last_at: number | null; last_text: string
  /** Who wrote last: their name, or that it was the person, and then how far it got. */
  last_from?: string; last_mine?: boolean; last_state?: string | null
  /** How many of the unread ones name the person. */
  mentions?: number
  /** Its place among the person's favourites (WhatsApp); how long its messages stay, in seconds (0: for good). */
  favourite?: number | null; lasting?: number
  /** The message up to which it was read, where the service says so (Discord). */
  read_to?: string | null
  unread: number; pinned: boolean; archived: boolean; muted_until: number; about: string | null; members: Member[] | null; marked: boolean
  extra: { /** Whom a direct chat is with, where that is not its own id (Discord). */ with?: string; bot?: boolean; contact?: boolean; own?: boolean; blocked?: boolean; username?: string | null; community?: string | null; announcements?: boolean; general?: boolean; followers?: number | null; verified?: boolean; role?: string | null; forum?: boolean
    /** A channel's place in its Discord server: the server, the group, its order; one the person does not see, or may not write in. */
    server?: string; group?: string; order?: number; hidden?: boolean; closed?: boolean; muted_with?: 'group' | 'server'
    /** A thread or a post: of which channel, whether the person follows it, whether it has ended. */
    parent?: string; joined?: boolean; over?: boolean; tags?: Tag[]
    /** An open Telegram group or channel the person is not in: it was only looked at. */
    left?: boolean
    /** What the admins of a WhatsApp group decided. */
    only_admins_write?: boolean; only_admins_edit?: boolean; everyone_adds?: boolean; asks_to_join?: boolean
    secret?: { state: 'asked' | 'requested' | 'ready' | 'closed' | 'elsewhere'; peer: string; ttl: number; creator: boolean } } | null
}
export interface Line {
  chat: string; id: string; from_id: string; from_name: string; mine: boolean; text: string; at: number; media: Media | null; file: boolean
  quote: { id: string; from_id?: string | null; text?: string } | null
  /** `count`: that many more, of whom the service does not say who they are. */
  reactions: { from_id: string; from_name?: string; mine?: boolean; emoji: string; count?: number }[]
  edited: boolean; deleted: boolean; forwarded: boolean; state: string | null; extra: Extra | null; starred: boolean; pinned: boolean
  /** When it disappears for everyone, where its chat's messages do (WhatsApp, Telegram). */
  expires?: number | null
  /** Messages after this one, and before the next, are missing. */
  gap?: boolean
}
/** A Telegram forum's topic, as Telegram lists it (G39). */
export interface Topic { id: string; title: string; color: number; emoji?: string | null; closed: boolean; pinned: boolean; hidden: boolean; unread: number; top: string }
export interface Folder { id: number; title: string; emoji?: string | null; include: string[]; pinned: string[]; exclude: string[]; contacts?: boolean; non_contacts?: boolean; groups?: boolean; channels?: boolean; bots?: boolean; exclude_muted?: boolean; exclude_read?: boolean; exclude_archived?: boolean }
/** Whether a message's number is after another's, where a service numbers them in order: a longer number is a later one. */
export const isAfter = (id: string, than: string) => id.length - than.length > 0 || (id.length === than.length && id > than)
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

/** What can be changed of a chat, at its service and on all the person's devices. */
export interface ChatChange { pinned?: boolean; archived?: boolean; muted?: boolean; muted_until?: number; marked?: boolean; lasting?: number; favourite?: boolean }
/** How long new messages of a chat may stay before they disappear for everyone, as each service offers it (0: for good). */
export const STAYS: Record<string, number[]> = { whatsapp: [0, 86400, 604800, 7776000], telegram: [0, 86400, 604800, 2678400] }
const STAYED: Record<number, string> = { 0: 'Off', 86400: 'After a day', 604800: 'After a week', 2678400: 'After a month', 7776000: 'After 90 days' }
export const staying = (s: number) => STAYED[s] ?? `After ${lasting(s)}`

/** A name for one short line that cannot end itself with "…", as an empty box cannot. */
export const brief = (name: string, most = 32) => { const all = [...name]; return all.length > most ? `${all.slice(0, most - 1).join('').trimEnd()}…` : name }
/** Whether a bubble shows a picture, close to its edges. */
export const hasPicture = (l: { media: Media | null; deleted?: boolean }) => !!l.media && !l.deleted && !l.media.round && ['image', 'video', 'gif'].includes(l.media.kind)
/** Which way words run, by their first letter: a message's time stands after its last word at either end. */
export const wayOf = (words: string) => (/^[^\p{L}]*[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufefc]/u.test(words) ? 'rtl' : 'ltr')

const KINDS: Record<string, string> = { image: 'Photo', video: 'Video', gif: 'GIF', voice: 'Voice message', audio: 'Audio', document: 'Document', location: 'Location', contact: 'Contact' }
/** What a message carries, in a word or two. */
export const carries = (m: Media) => (m.kind === 'poll' ? m.question ?? 'Poll' : m.kind === 'sticker' ? `${m.emoji ?? ''} Sticker`.trim() : m.kind === 'document' ? m.name ?? 'Document' : KINDS[m.kind] ?? 'A file')
export const visual = (l: Pick<Line, 'media'> & { deleted?: boolean }) => !!l.media && ['image', 'video'].includes(l.media.kind) && !l.media.round && !l.deleted

/** Each file of a message as a message of its own: a Discord message carries up to ten, and the core serves each. */
export const filesOf = (l: Line): Line[] => (l.extra?.more?.length ? [l, ...l.extra.more.map((media, i): Line => ({ ...l, id: `${l.id}_${i + 1}`, media, text: '', extra: null }))] : [l])

/** Whether a chat is in one of the person's Telegram folders, by its own rules. */
export function inFolder(f: Folder, c: Chat) {
  if (f.exclude.includes(c.id)) return false
  if (f.include.includes(c.id) || f.pinned.includes(c.id)) return true
  if (f.exclude_archived && c.archived) return false
  if (f.exclude_muted && mutedNow(c.muted_until)) return false
  if (f.exclude_read && !c.unread && !c.marked) return false
  const bot = !!c.extra?.bot
  if (c.kind === 'group') return !!f.groups
  if (c.kind === 'channel') return !!f.channels
  if (bot) return !!f.bots
  return c.extra?.contact ? !!f.contacts : !!f.non_contacts
}

/** A WhatsApp channel: followed, not a chat of the person's own; only its owner and admins post there (G38). */
export const isFollowed = (service: string, c: Chat | null) => service === 'whatsapp' && c?.kind === 'channel'
/** Whether how long its messages stay is the person's to say: in a chat with one person, and in a group they may change. */
export const mayStay = (service: string, c: Chat, me: (id: string) => boolean) => Boolean(STAYS[service]) && !c.extra?.own && !c.extra?.bot && (c.kind === 'direct' || (c.kind === 'group' && !c.extra?.announcements && (!c.extra?.only_admins_edit || Boolean(c.members?.find((m) => me(m.id))?.admin))))
/** Chats that can be cleared and deleted: not a WhatsApp channel, and not a Telegram supergroup. */
export const isOwn = (service: string, c: Chat) => !isFollowed(service, c) && !(service === 'telegram' && c.id.startsWith('-100'))
