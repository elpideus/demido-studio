/* The rows of the chat list (DECISIONS G63): a chat with who wrote last and what, how far the person's own got, how much is
   unread and whether it names them; a message that was found or starred; a channel of a Discord server with who is talking
   in it. */
import { memo, type ReactNode } from 'react'
import { AtSign, BadgeCheck, BarChart3, BellOff, CircleAlert, CircleHelp, Clock, FileText, Hash, Heart, ImageIcon, Lock, MapPin, Megaphone, MessageSquareText, MessagesSquare, Mic, Music, Pin, Timer, UserRound, Video, Volume2, type LucideIcon } from 'lucide-react'
import { Icon, type MenuEntry } from '@/ui'
import { count, shortCount, shortTime } from '@/ui/format'
import { Row, Unread } from '@/ui/list'
import { carries, memberName, nameOf, type Chat, type Line } from './chat'
import { LateMark } from './later'
import type { Unsent } from './outbox'
import { ChatFace, Picture, Ticks } from './picture'
import { plainWords } from './words'
import './list.css'

/** What the core writes before what a message carries (its `preview`): shown as a sign, as the services' apps do. */
const SIGNS: [string, LucideIcon][] = [['📷 Photo', ImageIcon], ['🎥 Video', Video], ['🎤 Voice message', Mic], ['🎵 Audio', Music], ['📄 ', FileText], ['📊 ', BarChart3], ['📍 Location', MapPin], ['👤 ', UserRound]]
function Said({ text }: { text: string }) {
  const sign = SIGNS.find(([start]) => text.startsWith(start))
  if (!sign) return <>{text}</>
  const [mark, ...rest] = text.split(' ')
  return <><Icon icon={sign[1]} size="sm" /> {rest.join(' ') || mark}</>
}

/** What a channel or a thread of a server is, as a sign. */
export const channelSign = (c: Chat): LucideIcon => (c.kind === 'voice' ? Volume2 : c.kind === 'forum' ? MessagesSquare : c.extra?.parent || (c.kind === 'channel' && !c.name.startsWith('#')) ? MessageSquareText : c.extra?.announcements ? Megaphone : Hash)
/** The first of somebody's names, as a list has room for. */
const firstName = (name: string) => name.trim().split(/\s+/)[0] ?? ''
/** How often what is unread names the person: beside how much there is, as WhatsApp and Telegram show it. */
const Named = ({ n }: { n: number }) => <span className="d-unread chats__named" role="img" aria-label={n === 1 ? 'You were mentioned' : `You were mentioned ${count(n)} times`}><Icon icon={AtSign} size="sm" />{n > 1 && shortCount(n)}</span>

const saidOf = (i: Unsent) => i.look.text || (i.look.media ? carries(i.look.media) : '')

export interface ChatRowProps {
  chat: Chat
  current: boolean
  account: string
  /** A Discord server's channel: its name alone. */
  channel?: boolean
  /** "typing…", "Mara is typing…". */
  typing: string | null
  /** What did not go says so before anything else; what is on its way is what was said last. */
  stuck?: Unsent
  going?: Unsent
  draft: string
  late: boolean
  /** The community it is in, where that is not said already. */
  place: string
  pictures: number
  service: string
  /** Now: a mute may have an end. */
  muted: boolean
  nameFor: (id?: string | null) => string
  onOpen: (id: string) => void
  /** What can be done with it. Stable. */
  menuOf?: (c: Chat) => MenuEntry[]
}

/** Drawn again only when something of this chat changed. */
export const ChatRow = memo(function ChatRow({ chat: c, current, account, channel, typing, stuck, going, draft, late, place, pictures, service, muted, nameFor, onOpen, menuOf }: ChatRowProps) {
  const name = nameOf(c)
  const news = c.unread > 0 || c.marked
  const named = c.unread > 0 ? c.mentions ?? 0 : 0
  const badge = (
    <>
      {late && <LateMark />}
      {muted && <Icon icon={BellOff} size="sm" label="Muted" />}
      {Boolean(c.lasting) && !channel && <Icon icon={Timer} size="sm" label="Its messages disappear" />}
      {c.favourite != null && <Icon icon={Heart} size="sm" label="One of your favourites" />}
      {c.pinned && <Icon icon={Pin} size="sm" label="Pinned" />}
      {named > 0 && <Named n={named} />}
      {/* Discord says that a channel has something new, and counts only what names the person. */}
      {channel ? news && !named && <span className="d-unread chats__dot" data-muted={muted ? '' : undefined} role="img" aria-label={c.unread > 0 ? 'New messages' : 'Marked unread'} />
        : c.unread > 0 ? <Unread n={c.unread} muted={muted} /> : c.marked ? <span className="d-unread chats__dot" data-muted={muted ? '' : undefined} role="img" aria-label="Marked unread" /> : null}
    </>
  )
  if (channel) {
    return (
      <>
        <Row name={name} title={name.replace(/^#/, '')} lead={<span className="chats__hash" data-under={c.extra?.parent ? '' : undefined}><Icon icon={channelSign(c)} /></span>} current={current} strong={news} quiet={muted} onSelect={() => onOpen(c.id)} menu={menuOf?.(c)} menuLabel={`What to do with ${name}`}
          end={stuck ? <Stuck item={stuck} /> : typing ? <span className="chats__typing">{typing}</span> : draft ? <span className="wa__draft">Draft</span> : undefined} badge={late || muted || news ? <span className="chats__marks">{badge}</span> : undefined} />
        {c.kind === 'voice' && c.members?.map((m) => (
          <div key={m.id} className="chats__inside" title={`In ${name} now`}><Picture account={account} who={m.id} name={m.name ?? m.id} size="sm" version={pictures} /><span dir="auto">{m.name ?? 'Somebody'}</span></div>
        ))}
      </>
    )
  }
  // Who wrote last: the person themselves, or in a group whoever it was. How far theirs got is told by its ticks, where the
  // service tells it. A name keeps its own direction, and the line that of its words.
  const byMe = c.last_mine && Boolean(c.last_text)
  const by = byMe ? (c.kind === 'direct' || c.kind === 'secret') && service !== 'discord' ? '' : 'You'
    : c.last_from && c.last_text && c.kind !== 'direct' && c.kind !== 'secret' && c.kind !== 'channel' ? firstName(c.last_from) : ''
  const sub: ReactNode = stuck ? <><Stuck item={stuck} /> {saidOf(stuck)}</>
    : typing ? <span className="chats__typing">{typing}</span>
    : going ? <><Icon icon={Clock} size="sm" label="Being sent" /> {saidOf(going)}</>
    : draft ? <><span className="wa__draft">Draft:</span> {draft}</>
    : c.kind === 'voice' && c.members?.length ? `In it now: ${c.members.map(memberName).join(', ')}`
    : c.last_text || place ? <>{place && <span className="chats__place"><bdi>{place}</bdi>{c.last_text && ' · '}</span>}{byMe && service !== 'discord' && <Ticks state={c.last_state ?? null} />}{by && <span className="chats__by"><bdi>{by}</bdi>: </span>}<Said text={plainWords(c.last_text, service, nameFor)} /></>
    : <span className="chats__none">Nothing said yet</span>
  const marks = c.kind === 'secret' || c.extra?.announcements || c.extra?.verified
  return (
    <Row name={name} lead={<ChatFace account={account} chat={c} version={pictures} />} current={current} strong={news} onSelect={() => onOpen(c.id)}
      title={marks ? (
        <span className="chats__name">
          {c.kind === 'secret' && <Icon icon={Lock} size="sm" label="Secret chat" />}{c.extra?.announcements && <Icon icon={Megaphone} size="sm" label="Announcements" />}
          <span>{name}</span>{c.extra?.verified && <Icon icon={BadgeCheck} size="sm" label="Verified" />}
        </span>
      ) : name}
      sub={sub} end={c.last_at ? <span data-news={news && !muted ? '' : undefined}>{shortTime(c.last_at)}</span> : undefined} badge={<span className="chats__marks">{badge}</span>} menu={menuOf?.(c)} menuLabel={`What to do with ${name}`} />
  )
})

/** One of the person's messages in this chat did not go, or may not have. */
const Stuck = ({ item }: { item: Unsent }) => <span className="wa__stuck" data-tone={item.state === 'unknown' ? 'unsure' : undefined}><Icon icon={item.state === 'unknown' ? CircleHelp : CircleAlert} size="sm" label={item.state === 'unknown' ? 'May not have arrived:' : 'Not sent:'} /></span>

/** A message that was found, or starred: the chat it is in, and its words. */
export function LineRow({ line: l, account, chat, service, find, nameFor, onOpen }: { line: Line; account: string; chat: Chat | undefined; service: string; find?: string; nameFor: (id?: string | null) => string; onOpen: (l: Line) => void }) {
  const name = nameOf({ id: l.chat, name: chat?.name ?? l.chat })
  const said = plainWords(l.text, service, nameFor) || (l.media ? carries(l.media) : '')
  return (
    <Row name={name} title={name} lead={chat ? <ChatFace account={account} chat={chat} /> : undefined} end={shortTime(l.at)} onSelect={() => onOpen(l)}
      sub={<>{l.mine ? 'You: ' : chat && chat.kind !== 'direct' && l.from_name ? `${firstName(l.from_name)}: ` : ''}{find ? <Found text={said} what={find} tight /> : said}</>} />
  )
}

/** Words with what was searched for marked in them, beginning near it; `tight`: where few words fit. */
export function Found({ text, what, tight }: { text: string; what: string; tight?: boolean }) {
  const at = what.trim() ? text.toLocaleLowerCase().indexOf(what.trim().toLocaleLowerCase()) : -1
  if (at < 0) return <>{text}</>
  const from = at > (tight ? 8 : 24) ? text.lastIndexOf(' ', at - (tight ? 2 : 12)) + 1 : 0
  const end = at + what.trim().length
  return <>{from > 0 && '… '}{text.slice(from, at)}<mark className="chats__found">{text.slice(at, end)}</mark>{text.slice(end)}</>
}
