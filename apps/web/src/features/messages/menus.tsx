/* What can be done with a chat, a Discord server and a message, as the entries of their menus. What each does is
   conversation.tsx's; here is what is offered, by service and by what it is, as the services' own apps offer it. */
import { Archive, ArchiveRestore, BellOff, Bookmark, BookmarkMinus, Check, CheckCheck, Copy, Download, Forward, Heart, HeartOff, Link2, ListChecks, MessageCircle, MessageSquarePlus, Pencil, Pin, PinOff, Reply, SquareCheck, SquareX, Star, StarOff, Timer, Trash2, UserRound, type LucideIcon } from 'lucide-react'
import { Icon, type MenuEntry } from '@/ui'
import { carries, filesOf, mayStay, STAYS, staying, type Chat, type ChatChange, type Line } from './chat'
import { mutedNow, muteEntry } from './mute'
import type { Server } from './servers'

const sign = (icon: LucideIcon) => <Icon icon={icon} size="sm" />

export interface ChatDoes { set: (c: Chat, change: ChatChange) => void; read: (c: Chat) => void; follow: (c: Chat, on: boolean) => void; link: (c: Chat) => void }

/** Muting: not where a Discord server or a group of its channels is muted as a whole, which is undone there. */
const muting = (service: string, c: Chat, set: (until: number) => void): MenuEntry => (c.extra?.muted_with && mutedNow(c.muted_until)
  ? { label: `Muted with its ${c.extra.muted_with}`, lead: sign(BellOff), disabled: true }
  : muteEntry(service, c.muted_until, set))

export function chatEntries(c: Chat, service: string, isMe: (id: string) => boolean, does: ChatDoes): MenuEntry[] {
  const mute = muting(service, c, (muted_until) => does.set(c, { muted_until }))
  if (service === 'discord') {
    return [
      ...(c.unread > 0 ? [{ label: 'Mark as read', lead: sign(Check), onSelect: () => does.read(c) }] : []),
      mute,
      ...(c.extra?.parent ? [{ label: c.extra.joined ? 'Leave the thread' : 'Follow the thread', lead: sign(c.extra.joined ? SquareX : SquareCheck), onSelect: () => does.follow(c, !c.extra?.joined) }] : []),
      ...(c.extra?.server ? [{ label: 'Copy the link', lead: sign(Link2), onSelect: () => does.link(c) }] : []),
    ]
  }
  return [
    { label: c.pinned ? 'Unpin' : 'Pin', lead: sign(c.pinned ? PinOff : Pin), onSelect: () => does.set(c, { pinned: !c.pinned }) },
    mute,
    { label: c.archived ? 'Unarchive' : 'Archive', lead: sign(c.archived ? ArchiveRestore : Archive), onSelect: () => does.set(c, { archived: !c.archived }) },
    ...(service === 'whatsapp' && c.kind !== 'channel' ? [{ label: c.favourite != null ? 'Take out of favourites' : 'Add to favourites', lead: sign(c.favourite != null ? HeartOff : Heart), onSelect: () => does.set(c, { favourite: c.favourite == null }) }] : []),
    c.unread || c.marked
      ? { label: 'Mark as read', lead: sign(Check), onSelect: () => { does.read(c); if (c.marked) does.set(c, { marked: false }) } }
      : { label: 'Mark as unread', lead: sign(MessageCircle), onSelect: () => does.set(c, { marked: true }) },
    ...(mayStay(service, c, isMe) ? [{ kind: 'more' as const, label: 'Messages disappear', hint: c.lasting ? staying(c.lasting) : 'Off', lead: sign(Timer), items: STAYS[service]!.map((s): MenuEntry => ({ label: staying(s), checked: (c.lasting ?? 0) === s, onSelect: () => does.set(c, { lasting: s }) })) }] : []),
  ]
}

export function serverEntries(s: Server, unread: boolean, does: { read: (s: Server) => void; mute: (s: Server, until: number, group?: string) => void }): MenuEntry[] {
  // One known by its name alone has no number to ask Discord with.
  if (s.id.startsWith('~')) return []
  return [
    { label: 'Mark the server as read', lead: sign(CheckCheck), disabled: !unread, onSelect: () => does.read(s) },
    muteEntry('discord', s.said.muted_until ?? 0, (until) => does.mute(s, until), 'Mute the server'),
  ]
}

/** WhatsApp lets a pinned message go by itself. */
const PINNED: [string, number][] = [['For a day', 86_400], ['For a week', 604_800], ['For 30 days', 2_592_000]]

export interface LineMay {
  answer: boolean; forward: boolean; pin: boolean; star: boolean; edit: boolean; forget: boolean; remove: boolean
  /** What is copied of it: its words, with the names in them. */
  words: string
  /** Who read it can be asked; there is a chat with who wrote it; a thread can begin at it; it has an address of its own. */
  readers: boolean; person: string | null; thread: boolean; link: boolean
  /** The chat can be marked unread from it on. */
  unread: boolean
}
export interface LineDoes {
  answer: (l: Line) => void; forward: (l: Line) => void; copy: (words: string) => void; pin: (l: Line, lasts?: number) => void; star: (l: Line) => void; stay: (l: Line, on: boolean) => void
  fave: (l: Line) => void; save: (l: Line) => void; edit: (l: Line) => void; several: (l: Line) => void; readers: (l: Line) => void; person: (l: Line) => void; thread: (l: Line) => void; link: (l: Line) => void; unread: (l: Line) => void
  forget: (l: Line) => void; remove: (l: Line) => void
}

export function lineEntries(l: Line, service: string, selected: string, secret: boolean, may: LineMay, does: LineDoes): MenuEntry[] {
  if (l.extra?.service) return []
  const telegram = service === 'telegram', whatsapp = service === 'whatsapp'
  const pin: MenuEntry = !l.pinned && whatsapp
    ? { kind: 'more', label: 'Pin', lead: sign(Pin), items: PINNED.map(([label, lasts]) => ({ label, onSelect: () => does.pin(l, lasts) })) }
    : { label: l.pinned ? 'Unpin' : 'Pin', lead: sign(l.pinned ? PinOff : Pin), onSelect: () => does.pin(l) }
  return [
    ...(may.answer ? [{ label: 'Reply', lead: sign(Reply), onSelect: () => does.answer(l) }] : []),
    ...(may.person ? [{ label: `Write to ${may.person}`, lead: sign(UserRound), onSelect: () => does.person(l) }] : []),
    ...(may.thread ? [{ label: 'Begin a thread…', lead: sign(MessageSquarePlus), onSelect: () => does.thread(l) }] : []),
    ...(may.unread ? [{ label: 'Mark as unread from here', lead: sign(MessageCircle), onSelect: () => does.unread(l) }] : []),
    ...(may.forward ? [{ label: 'Forward…', lead: sign(Forward), onSelect: () => does.forward(l) }] : []),
    ...(l.text ? [{ label: selected ? 'Copy what is selected' : 'Copy', lead: sign(Copy), onSelect: () => does.copy(selected || may.words) }] : []),
    ...(may.link ? [{ label: 'Copy the link', lead: sign(Link2), onSelect: () => does.link(l) }] : []),
    ...(may.pin ? [pin] : []),
    ...(may.star ? [{ label: telegram ? 'Save to Saved Messages' : l.starred ? 'Unstar' : 'Star', lead: sign(l.starred ? StarOff : Star), onSelect: () => does.star(l) }] : []),
    ...(whatsapp && !l.deleted && (l.expires || l.extra?.stays) ? [{ label: l.extra?.stays ? 'Let it disappear' : 'Keep it for everyone', lead: sign(l.extra?.stays ? BookmarkMinus : Bookmark), onSelect: () => does.stay(l, !l.extra?.stays) }] : []),
    ...(whatsapp && l.media?.kind === 'sticker' && !l.deleted ? [{ label: 'Add to favourite stickers', lead: sign(Star), onSelect: () => does.fave(l) }] : []),
    ...(l.media && !['location', 'contact', 'poll'].includes(l.media.kind) ? [l.extra?.more?.length
      ? { kind: 'more' as const, label: 'Save', lead: sign(Download), items: filesOf(l).map((f): MenuEntry => ({ label: f.media?.name ?? carries(f.media!), onSelect: () => does.save(f) })) }
      : { label: 'Save', lead: sign(Download), onSelect: () => does.save(l) }] : []),
    ...(may.edit ? [{ label: 'Edit', lead: sign(Pencil), onSelect: () => does.edit(l) }] : []),
    ...(may.readers ? [{ label: 'Who has read it…', lead: sign(CheckCheck), onSelect: () => does.readers(l) }] : []),
    { label: 'Choose several…', lead: sign(ListChecks), onSelect: () => does.several(l) },
    ...(may.forget || may.remove ? [{ kind: 'sep' as const }] : []),
    ...(may.forget ? [{ label: 'Delete for me', lead: sign(Trash2), onSelect: () => does.forget(l) }] : []),
    ...(may.remove ? [{ label: secret ? 'Delete on both sides…' : 'Delete for everyone…', lead: sign(Trash2), danger: true, onSelect: () => does.remove(l) }] : []),
  ]
}
