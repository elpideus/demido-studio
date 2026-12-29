/* A chat app's chats and conversations, for real (DECISIONS G21, G24, G30): what WhatsApp's and Telegram's own apps
   show, kept by the core and fetched through it.

   The list: profile pictures, pinned first, archived apart, muted, unread or marked unread, typing, drafts;
   filtered (all, unread, groups, and Telegram's own folders); starred messages; a new chat by number or username.
   A conversation: days, an unread marker, bubbles with their formatting and what they carry (photos and videos
   with their thumbnails, albums, GIFs, stickers of every kind, round videos, voice messages, audio, documents,
   places, contacts, polls to vote in, a link's preview), a bot's buttons and keyboard, service messages, replies,
   reactions, edits and deletions, views, ticks; who is online; the pinned messages; a search within the chat.
   The person replies, reacts, forwards, pins, stars, edits, deletes (for everyone or for themselves), sends photos,
   videos, files, stickers, GIFs and polls, records voice messages, marks a chat unread, clears or deletes it,
   blocks someone. What others write is shown as data, and links in it open in the person's own browser. */
import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  Archive, ArchiveRestore, ArrowDown, ArrowLeft, BadgeCheck, BarChart3, BellOff, Ban, Check, CheckCheck, ChevronDown, CircleAlert, CircleHelp, Clock, Copy, Download, Eye, UserCog, Users, Volume2, FileText, Forward, Hash, ImageIcon, Info, MessageSquarePlus, MessagesSquare,
  Lock, Megaphone, MessageCircle, Mic, Paperclip, Phone, Timer, Pencil, Pin, PinOff, Play, RefreshCw, Reply, Search, SendHorizontal, Smile, Star, StarOff, Trash2, UsersRound, Video, X,
} from 'lucide-react'
import { coreGet, coreSend, CoreProblem, onCoreEvent } from '@/data/core'
import { draftOf, dropDraft, useDraft } from '@/data/drafts'
import { change, known, readNow, refresh, useRead } from '@/data/read'
import { AskBeside } from '@/features/sessions/ask-beside'
import { toast } from '@/data/toasts'
import { openMicrophone } from '@/data/voice'
import { Button, ContextMenu, Dialog, Empty, Glyph, Icon, Menu, Switch, Tip, useAttended, useOwnDocument, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { isSend } from '@/ui/keys'
import { EmojiButton, ReactionButton } from '@/ui/emoji'
import { changeWaiting, editOf, facts, inChat as inChatOf, keyFor, keyUsed, linesKey as linesKeyOf, listKey as listKeyOf, NO_FILES, replyOf, storiesKey as storiesKeyOf, takeOut, upload, useWaiting, wordsOf, type Place } from './box'
import { Avatar } from './avatar'
import { Album, api, Carried, fileUrl, length, LinkCard, Lightbox, size, thumbCame, thumbUrl, type Carrier, type Link, type Media } from './carried'
import { prepare, type Pending } from './files'
import { ProfileDialog } from './account'
import { GroupManage, memberMenu, NewGroupDialog } from './groups'
import { filled, Gap, joined, type GapState } from './gaps'
import { asks, LateBar, LateMark, ScheduledList, useLate, type Scheduled } from './later'
import { apart, lookedAt, ownFile, sendOut, useUnsent, waitsFor, type Unsent } from './outbox'
import { ForwardDialog, NewChatDialog, PollDialog, ScheduleDialog } from './pickers'
import { StandingLine, StandingMark, standingOf } from './standing'
import { posters, StoriesRow, StoryComposer, StoryViewer, type Story } from './stories'
import { faveSticker, StickerButton, type Chosen } from './stickers'
import { ReactionFace, Words, type Entity } from './words'
import { Comments } from './comments'
import { MemberList } from './members'
import { startCall } from './calls'
import { UnsentRow, UnsentStory } from './unsent'
import type { Service } from './services'
import type { LinkedAccount } from './linked'

export type { Media } from './carried'
interface Button_ { text: string; kind: string; url?: string; data?: string; copy?: string }
interface Extra { ttl?: number; expires?: number; counts?: { emoji: string; count: number }[]; topic?: string; comments?: { count: number; group: string }; entities?: Entity[]; buttons?: Button_[][]; keyboard?: { rows?: { text: string }[][]; hide?: boolean; placeholder?: string }; link?: Link; album?: string; service?: boolean; views?: number; post?: boolean; author?: string; mentions?: string[] }
export interface Chat { account: string; id: string; name: string; kind: 'direct' | 'group' | 'channel' | 'voice' | 'community' | 'secret'; place: string | null; last_at: number | null; last_text: string; unread: number; pinned: boolean; archived: boolean; muted_until: number; about: string | null; members: { id: string; name?: string | null; admin?: boolean }[] | null; marked: boolean; extra: { bot?: boolean; contact?: boolean; own?: boolean; blocked?: boolean; username?: string | null; community?: string | null; announcements?: boolean; general?: boolean; followers?: number | null; verified?: boolean; role?: string | null; forum?: boolean; secret?: { state: 'asked' | 'requested' | 'ready' | 'closed' | 'elsewhere'; peer: string; ttl: number; creator: boolean } } | null }
export interface Line { chat: string; id: string; from_id: string; from_name: string; mine: boolean; text: string; at: number; media: Media | null; file: boolean; quote: { id: string; from_id?: string | null; text?: string } | null; reactions: { from_id: string; from_name?: string; mine?: boolean; emoji: string }[]; edited: boolean; deleted: boolean; forwarded: boolean; state: string | null; extra: Extra | null; starred: boolean; pinned: boolean; /** Messages after this one, and before the next, are missing. */ gap?: boolean }
/** A Telegram forum's topic, as Telegram lists it (G39). */
interface Topic { id: string; title: string; color: number; emoji?: string | null; closed: boolean; pinned: boolean; hidden: boolean; unread: number; top: string }
interface Folder { id: number; title: string; emoji?: string | null; include: string[]; pinned: string[]; exclude: string[]; contacts?: boolean; non_contacts?: boolean; groups?: boolean; channels?: boolean; bots?: boolean; exclude_muted?: boolean; exclude_read?: boolean; exclude_archived?: boolean }
interface Presence { online: boolean; last_seen: number | null }

const base = (id: string) => `/linked/${encodeURIComponent(id)}`
const nameOf = (c: { id: string; name: string }) => (c.id.endsWith('@lid') && c.name === c.id.split('@')[0] ? 'Not in your contacts' : c.name)
const clock = (ms: number) => new Date(ms).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })
const daysAgo = (ms: number) => Math.floor((new Date().setHours(0, 0, 0, 0) - new Date(ms).setHours(0, 0, 0, 0)) / 86_400_000)
const listTime = (ms: number | null) => {
  if (!ms) return ''
  const days = daysAgo(ms)
  return days === 0 ? clock(ms) : days === 1 ? 'Yesterday' : days < 7 ? new Date(ms).toLocaleDateString(undefined, { weekday: 'long' }) : new Date(ms).toLocaleDateString()
}
const dayOf = (ms: number) => {
  const days = daysAgo(ms)
  return days === 0 ? 'Today' : days === 1 ? 'Yesterday' : new Date(ms).toLocaleDateString(undefined, { weekday: days < 7 ? 'long' : undefined, day: 'numeric', month: 'long', year: days > 300 ? 'numeric' : undefined })
}
const seenAt = (p: Presence | null) => {
  if (!p) return null
  if (p.online) return 'online'
  if (!p.last_seen) return null
  const d = daysAgo(p.last_seen)
  return `last seen ${d === 0 ? 'today' : d === 1 ? 'yesterday' : new Date(p.last_seen).toLocaleDateString()} at ${clock(p.last_seen)}`
}
/** A secret chat's timer, as a person says it; and the timers offered, as Telegram's apps offer them. */
const lasting = (s: number) => {
  const [n, unit] = s < 60 ? [s, 'second'] : s < 3600 ? [Math.round(s / 60), 'minute'] : s < 86400 ? [Math.round(s / 3600), 'hour'] : s < 604800 ? [Math.round(s / 86400), 'day'] : [Math.round(s / 604800), 'week']
  return `${n} ${unit}${n === 1 ? '' : 's'}`
}
const TIMERS = [0, 5, 30, 60, 3600, 86400, 604800]
const count = (n: number) => (n >= 10_000 ? `${Math.floor(n / 1000)}K` : n >= 1000 ? `${(n / 1000).toFixed(1)}K` : `${n}`)
const toB64 = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes))
const visual = (l: Line) => !!l.media && ['image', 'video'].includes(l.media.kind) && !l.media.round && !l.deleted

/* ───────── profile pictures: fetched once, the missing ones remembered ───────── */
const noPicture = new Set<string>()
export function Picture({ account, who, name, group, large, version = 0 }: { account: string; who: string; name: string; group?: boolean; large?: boolean; version?: number }) {
  const key = `${account}/${who}/${version}`
  const [failed, setFailed] = useState(noPicture.has(key))
  useEffect(() => setFailed(noPicture.has(key)), [key])
  if (failed) return <Avatar name={name} group={group} size={large ? 'xl' : undefined} />
  return <img className={`d-avatar msgs__avatar wa__picture${large ? ' msgs__avatar--xl' : ''}`} src={api(`${base(account)}/pictures/${encodeURIComponent(who)}${version ? `?v=${version}` : ''}`)} alt="" loading="lazy" onError={() => { noPicture.add(key); setFailed(true) }} />
}

function Ticks({ state }: { state: string | null }) {
  if (!state) return null
  if (state === 'sent') return <Icon icon={Check} size="sm" label="Sent" />
  const seen = state === 'read' || state === 'played'
  return <span className={seen ? 'wa__ticks wa__ticks--seen' : 'wa__ticks'}><Icon icon={CheckCheck} size="sm" label={seen ? 'Read' : 'Delivered'} /></span>
}

/** A voice message recorded here: Opus, as WhatsApp's own; the core puts Chromium's WebM into Ogg. */
function useRecorder() {
  const [recording, setRecording] = useState(false)
  const [seconds, setSeconds] = useState(0)
  const [levels, setLevels] = useState<number[]>([])
  const parts = useRef<{ recorder: MediaRecorder; stream: MediaStream; chunks: Blob[]; levels: number[]; timer: number; started: number; context: AudioContext } | null>(null)
  /** Counts the starts and the stops: a start the browser is still asking about is over once this has moved on. */
  const run = useRef(0)
  const start = async () => {
    const mine = ++run.current
    const stream = await openMicrophone(() => run.current !== mine)
    if (!stream) return false
    try {
      const type = ['audio/ogg;codecs=opus', 'audio/webm;codecs=opus', 'audio/mp4'].find((t) => MediaRecorder.isTypeSupported(t))
      const recorder = new MediaRecorder(stream, type ? { mimeType: type, audioBitsPerSecond: 32000 } : undefined)
      const context = new AudioContext()
      const analyser = context.createAnalyser()
      analyser.fftSize = 512
      context.createMediaStreamSource(stream).connect(analyser)
      const buffer = new Uint8Array(analyser.fftSize)
      const state = { recorder, stream, chunks: [] as Blob[], levels: [] as number[], timer: 0, started: Date.now(), context }
      recorder.ondataavailable = (e) => e.data.size && state.chunks.push(e.data)
      state.timer = window.setInterval(() => {
        analyser.getByteTimeDomainData(buffer)
        let sum = 0
        for (const v of buffer) sum += ((v - 128) / 128) ** 2
        state.levels.push(Math.min(100, Math.round(Math.sqrt(sum / buffer.length) * 300)))
        setLevels(state.levels.slice(-40))
        setSeconds(Math.floor((Date.now() - state.started) / 1000))
      }, 100)
      recorder.start(250)
      parts.current = state
    } catch (e) {
      stream.getTracks().forEach((t) => t.stop())
      throw e
    }
    setRecording(true); setSeconds(0); setLevels([])
    return true
  }
  /** Ends it, the microphone at once; `keep`: gives what was recorded. */
  const stop = (keep: boolean) => new Promise<Pending | null>((resolve) => {
    run.current++
    const p = parts.current
    if (!p) { resolve(null); return }
    parts.current = null
    window.clearInterval(p.timer)
    const seconds = Math.max(1, Math.round((Date.now() - p.started) / 1000))
    p.recorder.onstop = () => {
      p.stream.getTracks().forEach((t) => t.stop())
      void p.context.close()
      if (!keep || !p.chunks.length) { resolve(null); return }
      const type = p.recorder.mimeType || 'audio/webm'
      const blob = new Blob(p.chunks, { type })
      // WhatsApp's waveform: 64 values from 0 to 100.
      const wave = new Uint8Array(64)
      for (let i = 0; i < 64; i++) wave[i] = p.levels[Math.floor((i * p.levels.length) / 64)] ?? 0
      const ext = type.includes('ogg') ? 'ogg' : type.includes('mp4') ? 'm4a' : 'webm'
      resolve({ file: new File([blob], `voice.${ext}`, { type }), kind: 'voice', seconds, waveform: toB64(wave) })
    }
    p.recorder.stop()
    setRecording(false)
  })
  return { recording, seconds, levels, start, stop }
}

interface Info { about?: string | null; phone?: string | null; username?: string | null; members?: { id: string; name?: string | null; admin?: boolean }[]; business?: boolean; blocked?: boolean; followers?: number | null }

/* ───────── the details of a chat: picture, about, members, what was shared, and what to do ───────── */
function Details({ account, service, chat, lines, version, presence, onClose, onOpen, onSet, onAsk, onLeft }: { account: string; service: string; chat: Chat; lines: Line[]; version: number; presence: string | null; onClose: () => void; onOpen: (src: string, kind: 'image' | 'video') => void; onSet: (change: { pinned?: boolean; archived?: boolean; muted?: boolean }) => void; onAsk: (what: 'clear' | 'delete' | 'block' | 'unblock' | 'unfollow') => void; onLeft: () => void }) {
  const [tab, setTab] = useState<'media' | 'docs' | 'links'>('media')
  const { data: info, again } = useRead<Info>(`linked/${account}/people/${chat.id}`, () => coreGet<Info>(`${base(account)}/people/${encodeURIComponent(chat.id)}`))
  const media = lines.filter((l) => l.media && ['image', 'video', 'gif'].includes(l.media.kind) && !l.deleted)
  const docs = lines.filter((l) => l.media?.kind === 'document')
  const links = lines.flatMap((l) => (l.text.match(/https?:\/\/[^\s<>"]+/g) ?? []).map((u) => ({ u, l })))
  const members = info?.members ?? chat.members ?? []
  const muted = chat.muted_until !== 0
  const blocked = info?.blocked ?? chat.extra?.blocked ?? false
  // A WhatsApp channel: followed, not a chat of the person's own (G38).
  const waChannel = service === 'whatsapp' && chat.kind === 'channel'
  const followers = info?.followers ?? chat.extra?.followers
  return (
    <aside className="wa__details" aria-label="Details">
      <div className="app-side__head"><span className="d-type-headline">{chat.kind === 'group' ? 'Group info' : chat.kind === 'channel' ? 'Channel info' : 'Contact info'}</span><Button size="sm" variant="ghost" iconOnly aria-label="Close" onClick={onClose}><Icon icon={X} /></Button></div>
      <div className="wa__details-scroll">
        <div className="wa__details-who">
          <Picture account={account} who={chat.id} name={nameOf(chat)} group={chat.kind !== 'direct'} large version={version} />
          <strong className="d-type-title-3">{nameOf(chat)}</strong>
          <span className="d-text-secondary">{waChannel ? <>{chat.extra?.verified && <Icon icon={BadgeCheck} size="sm" label="Verified by WhatsApp" />} Channel{followers != null && ` · ${count(followers)} followers`}</> : chat.kind === 'group' ? `${chat.place ? `${chat.place} community` : 'Group'} · ${members.length} members` : [info?.username, info?.phone ?? (chat.id.endsWith('@s.whatsapp.net') ? `+${chat.id.split('@')[0]}` : '')].filter(Boolean).join(' · ')}</span>
          {presence && <span className="d-type-caption d-text-tertiary">{presence}</span>}
        </div>
        {(info?.about ?? chat.about) && <p className="wa__details-about" style={{ whiteSpace: 'pre-wrap' }}><Words text={(info?.about ?? chat.about) as string} service="plain" /></p>}
        {/* Muting, pinning and archiving a chat, its group, clearing, blocking: WhatsApp's and Telegram's (G36). */}
        {service !== 'discord' && chat.kind !== 'secret' && <div className="wa__details-actions">
          <Button size="sm" variant="ghost" onClick={() => onSet({ muted: !muted })}><Icon icon={BellOff} size="sm" />{muted ? 'Unmute' : 'Mute'}</Button>
          <Button size="sm" variant="ghost" onClick={() => onSet({ pinned: !chat.pinned })}><Icon icon={chat.pinned ? PinOff : Pin} size="sm" />{chat.pinned ? 'Unpin' : 'Pin'}</Button>
          <Button size="sm" variant="ghost" onClick={() => onSet({ archived: !chat.archived })}><Icon icon={chat.archived ? ArchiveRestore : Archive} size="sm" />{chat.archived ? 'Unarchive' : 'Archive'}</Button>
        </div>}
        {chat.kind === 'group' && service !== 'discord' && <GroupManage account={account} chat={chat.id} name={chat.name} about={info?.about ?? chat.about} members={info?.members ?? chat.members ?? []} onChanged={() => void again()} onLeft={onLeft} />}
        <div className="wa__tabs" role="tablist">
          {(['media', 'docs', 'links'] as const).map((t) => <button key={t} type="button" role="tab" aria-selected={tab === t} onClick={() => setTab(t)}>{t === 'media' ? `Media ${media.length}` : t === 'docs' ? `Docs ${docs.length}` : `Links ${links.length}`}</button>)}
        </div>
        {tab === 'media' && <div className="wa__grid">{media.map((l) => {
          const pic = (service === 'telegram' || service === 'discord') && l.media!.preview ? thumbUrl(account, l.chat, l.id) : l.media!.kind === 'image' ? fileUrl(account, l.chat, l.id) : l.media!.thumb ? `data:image/jpeg;base64,${l.media!.thumb}` : null
          return <button key={l.id} type="button" onClick={() => onOpen(fileUrl(account, l.chat, l.id), l.media!.kind === 'image' ? 'image' : 'video')}>{pic ? <img src={pic} alt="" loading="lazy" /> : <span className="wa__grid-video"><Icon icon={Play} /></span>}</button>
        })}{!media.length && <p className="app-empty">No photos or videos here.</p>}</div>}
        {tab === 'docs' && <div className="app-stack">{docs.map((l) => <Carried key={l.id} line={l} account={account} service={service} onOpen={onOpen} />)}{!docs.length && <p className="app-empty">No documents here.</p>}</div>}
        {tab === 'links' && <ul className="d-list">{links.map(({ u, l }, i) => <li key={`${l.id}-${i}`} className="d-row d-row--compact"><span className="d-row__text"><a href={u} target="_blank" rel="noreferrer noopener" className="d-row__title" style={{ overflowWrap: 'anywhere' }}>{u}</a><span className="d-row__sub">{l.mine ? 'You' : l.from_name} · {listTime(l.at)}</span></span></li>)}{!links.length && <li className="app-empty">No links here.</li>}</ul>}
        {chat.kind === 'group' && members.length > 0 && (
          <>
            <p className="d-list__label">{members.length} members</p>
            <ul className="d-list">
              {members.map((m) => (
                <li key={m.id} className="d-row d-row--compact">
                  <span className="d-row__lead"><Picture account={account} who={m.id} name={m.name ?? m.id.split('@')[0]} version={version} /></span>
                  <span className="d-row__text"><span className="d-row__title">{m.name ?? (m.id.endsWith('@s.whatsapp.net') ? `+${m.id.split('@')[0]}` : 'Not in your contacts')}</span></span>
                  {m.admin && <span className="d-badge d-badge--outline">admin</span>}
                  <Menu align="end" trigger={<Button size="sm" variant="ghost" iconOnly aria-label={`What to do with ${m.name ?? 'this member'}`}><Icon icon={ChevronDown} size="sm" /></Button>} items={memberMenu(account, chat.id, m, () => void again())} />
                </li>
              ))}
            </ul>
          </>
        )}
        {service !== 'discord' && <div className="wa__details-danger">
          {waChannel && <Button size="sm" variant="ghost" onClick={() => onAsk('unfollow')}><Icon icon={Trash2} size="sm" />Unfollow {nameOf(chat)}</Button>}
          {!waChannel && !(service === 'telegram' && chat.id.startsWith('-100')) && <Button size="sm" variant="ghost" onClick={() => onAsk('clear')}><Icon icon={Trash2} size="sm" />Clear chat</Button>}
          {chat.kind === 'direct' && !chat.extra?.own && <Button size="sm" variant="ghost" onClick={() => onAsk(blocked ? 'unblock' : 'block')}><Icon icon={Ban} size="sm" />{blocked ? 'Unblock' : 'Block'} {nameOf(chat)}</Button>}
          {!waChannel && !(service === 'telegram' && chat.id.startsWith('-100')) && <Button size="sm" variant="ghost" onClick={() => onAsk('delete')}><Icon icon={Trash2} size="sm" />{chat.kind === 'secret' ? 'End the secret chat and delete it' : 'Delete chat'}</Button>}
        </div>}
      </div>
    </aside>
  )
}

/** Whether a chat is in one of the person's Telegram folders, by its own rules. */
function inFolder(f: Folder, c: Chat) {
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

const NO_CHATS: Chat[] = []
const NO_LINES: Line[] = []
const NO_FOLDERS: Folder[] = []
const NO_TOPICS: Topic[] = []
const NO_STORIES: Story[] = []
const NO_SCHEDULED: Scheduled[] = []
const NO_UNSENT: Unsent[] = []

/** The chats and the open one, as the service lays them out. `accounts`: all those of the service, where there are
    several. `onLinkAgain`: for an account whose link the service ended. */
export function Chats({ account, accounts, svc, onRemove, onAccount, onLinkAgain }: { account: LinkedAccount; accounts?: LinkedAccount[]; svc: Service; onRemove: () => void; onAccount?: (id: string) => void; onLinkAgain?: () => void }) {
  // WhatsApp and Telegram do everything here; Discord (G36) carries files and voice, replies, reactions, edits,
  // deletions, pins, typing and older messages too, but has no stories, polls, stickers to send, stars,
  // forwarding, scheduling, chat folders or profile settings here.
  const full = svc.id !== 'discord'
  const discord = svc.id === 'discord'
  const telegram = svc.id === 'telegram'
  const doc = useOwnDocument()
  const [open, setOpen] = useState<string | null>(null)
  // A Telegram forum's topic shown alone (none: all of them, as one chat); of the chat it was chosen in, and no other.
  const [chosen, setChosen] = useState<{ chat: string; topic: string | null } | null>(null)
  const topic = chosen && chosen.chat === open ? chosen.topic : null
  // Everything of a conversation is read and kept under its own name (the account, the chat, the topic), so an answer
  // that comes late can only be shown in the chat it is of.
  const all = `linked/${account.id}/`
  const listKey = listKeyOf(account.id)
  const inChat = (chat: string) => inChatOf(account.id, chat)
  const linesKey = (chat: string, topic: string | null) => linesKeyOf({ account: account.id, chat, topic })
  const chatBase = (chat: string) => `${base(account.id)}/chats/${encodeURIComponent(chat)}`
  const msgBase = (l: { chat: string; id: string }) => `${chatBase(l.chat)}/messages/${encodeURIComponent(l.id)}`
  const linesPath = (chat: string, topic: string | null, more: Record<string, string> = {}) => `${chatBase(chat)}/messages?${new URLSearchParams({ ...more, ...(topic ? { topic } : {}) })}`
  const chats = useRead<Chat[]>(listKey, () => coreGet<Chat[]>(`${base(account.id)}/chats`)).data ?? NO_CHATS
  const chat = chats.find((c) => c.id === open) ?? null
  const here = open ? linesKey(open, topic) : null
  const hereNow = useRef(here)
  hereNow.current = here
  const openNow = useRef(open)
  openNow.current = open
  // The older ones already shown stay above the newest 200.
  const { data: read, error: unread } = useRead<Line[]>(here, () => coreGet<Line[]>(linesPath(open!, topic)).then((l) => joined(known<Line[]>(here!), l)))
  const lines = read ?? NO_LINES
  const place: Place = { account: account.id, chat: open ?? '', topic }
  const [q, setQ] = useState('')
  const [found, setFound] = useState<Line[] | null>(null)
  const [archived, setArchived] = useState(false)
  const [filter, setFilter] = useState('all')
  const folders = useRead<Folder[]>(telegram ? `${all}folders` : null, () => coreGet<Folder[]>(`${base(account.id)}/folders`)).data ?? NO_FOLDERS
  const [starredView, setStarredView] = useState<Line[] | null>(null)
  const [server, setServer] = useState('home')
  // A message of the person's being changed: its words are apart from what is being written, which waits under them.
  const [edited, setEditing] = useState<Line | null>(null)
  const editing = edited && edited.chat === open ? edited : null
  const [text, setText] = useDraft(editing ? editOf(place, editing.id) : wordsOf(place), editing ? editing.text : '')
  const [replyTo, setReplyTo] = useDraft<Line | null>(replyOf(place), null)
  const pending = useWaiting((s) => s[wordsOf(place)]) ?? NO_FILES
  // What is on its way or did not go, of this account; and of this chat, what is not one of its lines yet.
  const outbox = useUnsent()
  const unsent = useMemo(() => { const own = Object.values(outbox).filter((i) => i.account === account.id).sort((a, b) => a.at - b.at); return own.length ? own : NO_UNSENT }, [outbox, account.id])
  const unsentHere = useMemo(() => (open ? unsent.filter((i) => i.what === 'message' && i.chat === open && (!topic || i.topic === topic)) : NO_UNSENT), [unsent, open, topic])
  const onTheirWay = useMemo(() => apart(unsentHere, lines), [unsentHere, lines])
  const standing = standingOf(account)
  const [saving, setSaving] = useState(false)
  const [viewing, setViewing] = useState<{ src: string; kind: 'image' | 'video' } | null>(null)
  const [details, setDetails] = useState(false)
  // The one ask panel (I26), in the same place as the details.
  const [askOpen, setAskOpen] = useState(false)
  // A Telegram forum's topics; a post's comments (G39).
  const topicsKey = open && telegram && chat?.extra?.forum ? `${inChat(open)}topics` : null
  const topics = useRead<Topic[]>(topicsKey, () => coreGet<Topic[]>(`${chatBase(open!)}/topics`)).data ?? NO_TOPICS
  const [commentsOn, setCommentsOn] = useState<Line | null>(null)
  const commentsNow = useRef<string | undefined>(undefined)
  commentsNow.current = commentsOn?.id
  // A Discord server's member list beside its channels, shown as Discord shows it until hidden (G48).
  const [membersOn, setMembersOn] = useState(true)
  const [secretAsk, setSecretAsk] = useState(false)
  const [typing, setTyping] = useState<Record<string, { state: string; who: string; until: number }>>({})
  const [pictures, setPictures] = useState(0)
  const [olderIn, setOlderIn] = useState<Record<string, 'loading' | 'asked'>>({})
  const older = (here && olderIn[here]) || 'idle'
  /** How the asking for a gap's messages stands, by the place and the message before it. */
  const [gaps, setGaps] = useState<Record<string, GapState>>({})
  const [deleting, setDeleting] = useState<Line | null>(null)
  const [forwarding, setForwarding] = useState<Line | null>(null)
  const [polling, setPolling] = useState(false)
  const [starting, setStarting] = useState(false)
  const [asking, setAsking] = useState<'clear' | 'delete' | 'block' | 'unblock' | 'unfollow' | null>(null)
  const presence = useRead<Presence | null>(open && chat?.kind === 'direct' ? `${inChat(open)}presence` : null, () => coreGet<Presence | null>(`${base(account.id)}/presence/${encodeURIComponent(open!)}`)).data ?? null
  // Telegram is asked for its pinned messages. The others' come with the messages, and those older than what is shown
  // are asked for.
  const askedPinned = useRead<Line[]>(open ? `${inChat(open)}pinned` : null, () => coreGet<Line[]>(`${chatBase(open!)}/pinned`)).data ?? NO_LINES
  const pinnedLines = useMemo(() => (telegram || !lines.length ? askedPinned : [...lines.filter((l) => l.pinned && !l.deleted).sort((a, b) => b.at - a.at), ...askedPinned.filter((l) => l.at < lines[0].at)]), [telegram, lines, askedPinned])
  const [pinnedAt, setPinnedAt] = useState(0)
  const [marker, setMarker] = useState<{ in: string; id: string; n: number } | null>(null)
  const unreadFrom = marker && marker.in === here ? marker : null
  const [below, setBelow] = useState(0)
  const [away, setAway] = useState(false)
  const [finding, setFinding] = useState<string | null>(null)
  const [foundHere, setFoundHere] = useState<Line[] | null>(null)
  const [answer, setAnswer] = useState<string | null>(null)
  const storiesKey = storiesKeyOf(account.id)
  const stories = useRead<Story[]>(full ? storiesKey : null, () => coreGet<Story[]>(`${base(account.id)}/stories`)).data ?? NO_STORIES
  const [storyOpen, setStoryOpen] = useState<string | null>(null)
  const [storyNew, setStoryNew] = useState(false)
  const [profileOpen, setProfileOpen] = useState(false)
  const [groupNew, setGroupNew] = useState(false)
  const [scheduling, setScheduling] = useState(false)
  const scheduled = useRead<Scheduled[]>(open && full ? `${inChat(open)}scheduled` : null, () => coreGet<Scheduled[]>(`${chatBase(open!)}/scheduled`)).data ?? NO_SCHEDULED
  const [scheduledOpen, setScheduledOpen] = useState(false)
  const late = useLate(account.id, svc.id === 'whatsapp')
  const [storyAgain, setStoryAgain] = useState<Unsent | null>(null)
  const thread = useRef<HTMLDivElement>(null)
  const atBottom = useRef(true)
  const files = useRef<HTMLInputElement>(null)
  const lastTyping = useRef(0)
  const recorder = useRecorder()
  // A message to bring into view once its chat is read: a search's, or a starred one.
  const [going, setGoing] = useState<{ chat: string; id: string } | null>(null)
  const [, drawAgain] = useState(0)

  const readChats = () => readNow(listKey)
  const readLines = (chat: string) => refresh(`${inChat(chat)}lines/`)
  const readPinned = (chat: string) => refresh(`${inChat(chat)}pinned`)
  const readScheduled = (chat: string) => refresh(`${inChat(chat)}scheduled`)
  const readStories = () => refresh(storiesKey)
  const standingNow = useRef(standing)
  standingNow.current = standing
  /** Has the core ask the service itself for the newest, and then reads what it kept of them. By itself (`asked` false)
      it says nothing where the account is not connected: that is said already, and once it is, the core reads them. */
  const askNewest = (chat: string, topic: string | null, asked = false) => {
    const key = linesKey(chat, topic)
    return coreGet<Line[]>(linesPath(chat, topic, { fresh: 'true' })).then(() => readNow(key), (e: Error) => { if (hereNow.current === key && (asked || !standingNow.current)) toast(`Not read. ${e.message}`, undefined, 'task-failed') })
  }
  const markRead = (chat: string, topic: string | null) => void coreSend('POST', `${chatBase(chat)}/read${topic ? `?topic=${encodeURIComponent(topic)}` : ''}`).then(() => refresh(listKey), () => {})

  useEffect(() => {
    if (telegram) void coreGet(`${base(account.id)}/stories?fresh=true`).then(readStories, () => {})
    const offs = [
      onCoreEvent('linked.chats', (e) => { if (e.subject === account.id) refresh(listKey) }),
      onCoreEvent('linked.message', (e) => { if (e.subject === account.id) refresh(listKey) }),
      onCoreEvent('linked.typing', (e) => {
        if (e.subject !== account.id) return
        const d = e.data as { chat: string; from_id: string; state: string }
        setTyping((t) => ({ ...t, [d.chat]: { state: d.state, who: d.from_id, until: d.state === 'paused' ? 0 : Date.now() + 8000 } }))
      }),
      onCoreEvent('linked.picture', (e) => { if (e.subject === account.id) setPictures((v) => v + 1) }),
      onCoreEvent('linked.story', (e) => { if (e.subject === account.id) readStories() }),
    ]
    const tick = window.setInterval(() => setTyping((t) => (Object.values(t).some((x) => x.until && x.until < Date.now()) ? Object.fromEntries(Object.entries(t).filter(([, x]) => x.until > Date.now())) : t)), 2000)
    return () => { offs.forEach((o) => o()); window.clearInterval(tick) }
  }, [account.id])

  // What comes is read by the person only when they have it before them: this window in front, and its newest in view.
  // Until then it stays unread, for the others too, who are told when it was read.
  const attended = useAttended()
  const attendedNow = useRef(attended)
  attendedNow.current = attended
  /** The place something came to that was not read yet. */
  const came = useRef<string | null>(null)
  const seen = () => {
    if (!open || !came.current || came.current !== hereNow.current || !attendedNow.current || !atBottom.current) return
    came.current = null
    markRead(open, topic)
  }

  // A chat, or a topic of one, is opened: at its newest, asked of the service itself, and marked read.
  useEffect(() => {
    if (!open || !here) return
    const c = chats.find((x) => x.id === open)
    const waiting = topic ? 0 : c?.unread ?? 0
    setBelow(0); setMarker(null)
    atBottom.current = true
    void askNewest(open, topic).then(() => {
      // The unread marker: before the first of the newest ones others wrote, as many as were unread.
      if (!waiting) return
      const theirs = (known<Line[]>(here) ?? []).filter((l) => !l.mine && !l.extra?.service)
      const first = theirs[Math.max(0, theirs.length - waiting)]
      if (first && hereNow.current === here) setMarker({ in: here, id: first.id, n: waiting })
    })
    markRead(open, topic)
    came.current = null
    return onCoreEvent('linked.message', (e) => {
      if (e.subject !== account.id || e.data.chat !== open) return
      readLines(open)
      if (e.data.mine || e.data.changed || e.data.receipt) return
      if (!atBottom.current) setBelow((n) => n + 1)
      came.current = here
      seen()
    })
  }, [here])
  useEffect(seen, [attended])

  useEffect(() => {
    if (!open) return
    setEditing(null); setFinding(null); setPinnedAt(0); setCommentsOn(null)
    if (chats.find((x) => x.id === open)?.marked) void coreSend('PATCH', chatBase(open), { marked: false }).catch(() => {})
    const offs = [
      onCoreEvent('linked.presence', (e) => { if (e.subject === account.id && e.data.who === open) change<Presence>(`${inChat(open)}presence`, () => e.data as unknown as Presence) }),
      onCoreEvent('linked.scheduled', (e) => { if (e.subject === account.id && e.data.chat === open) readScheduled(open) }),
      onCoreEvent('linked.thumb', (e) => {
        if (e.subject !== account.id) return
        thumbCame(account.id, String(e.data.chat), String(e.data.id))
        if (e.data.chat === open) drawAgain((n) => n + 1)
      }),
    ]
    return () => offs.forEach((o) => o())
  }, [open])

  // What does not go is said beside it here, and in a notice when this chat is not before the person.
  useEffect(() => lookedAt({ account: account.id, at: (i) => attendedNow.current && i.chat === openNow.current && (i.what === 'message' || commentsNow.current === i.post), go: openChat }), [account.id])
  // The connection is back: what could not be loaded without it is asked for again.
  useEffect(() => { if (!standing) setGaps((g) => (Object.values(g).includes('failed') ? Object.fromEntries(Object.entries(g).filter(([, s]) => s !== 'failed')) : g)) }, [!standing])

  // A voice message being recorded belongs to where it was begun. Left, or the whole screen closed, the microphone goes
  // off, and what was said waits there with the files to send.
  useEffect(() => {
    if (!open) return
    const [name, chat] = [wordsOf(place), open]
    return () => void recorder.stop(true).then((p) => {
      if (!p) return
      changeWaiting(name, (was) => [...was, p])
      void coreSend('POST', `${chatBase(chat)}/typing`, { state: 'paused' }).catch(() => {})
    })
  }, [here])

  /** Where a message was on the screen before others were put above it. */
  const kept = useRef<{ id: string; top: number } | null>(null)
  /** Notes the topmost message in view: it stays where it is, whatever comes in above it. */
  const keepPlace = () => {
    const el = thread.current
    if (!el || atBottom.current) return
    const from = el.getBoundingClientRect().top
    const row = [...el.querySelectorAll('[id^="m-"]')].find((x) => x.getBoundingClientRect().bottom > from)
    kept.current = row ? { id: row.id, top: row.getBoundingClientRect().top } : null
  }
  useLayoutEffect(() => {
    const was = kept.current
    kept.current = null
    const row = was && thread.current?.querySelector(`#${CSS.escape(was.id)}`)
    if (row) thread.current!.scrollTop += row.getBoundingClientRect().top - was.top
  }, [lines])
  // So too when the room for it changes (a bar comes above it, the window is made smaller), or a picture comes in it.
  useEffect(() => {
    const el = thread.current, Watch = doc.defaultView?.ResizeObserver
    if (!el || !Watch) return
    const watch = new Watch(() => { if (atBottom.current) el.scrollTop = el.scrollHeight })
    watch.observe(el)
    if (el.firstElementChild) watch.observe(el.firstElementChild)
    return () => watch.disconnect()
  }, [here, doc])
  // Kept at the newest, unless the person scrolled up to read. What is said under a message that did not go counts too.
  const tail = onTheirWay.map((i) => `${i.key}${i.state}`).join()
  useEffect(() => { if (atBottom.current) thread.current?.scrollTo({ top: thread.current.scrollHeight }) }, [lines.length, here, tail])

  useEffect(() => {
    if (!q.trim()) { setFound(null); return }
    let alive = true
    const t = window.setTimeout(() => void coreGet<Line[]>(`${base(account.id)}/search?q=${encodeURIComponent(q.trim())}`).then((l) => { if (alive) setFound(l) }, () => { if (alive) setFound([]) }), 300)
    return () => { alive = false; window.clearTimeout(t) }
  }, [q])
  useEffect(() => {
    if (!finding?.trim() || !open) { setFoundHere(null); return }
    let alive = true
    const t = window.setTimeout(() => void coreGet<Line[]>(`${base(account.id)}/search?q=${encodeURIComponent(finding.trim())}&chat=${encodeURIComponent(open)}`).then((l) => { if (alive) setFoundHere(l) }, () => { if (alive) setFoundHere([]) }), 250)
    return () => { alive = false; window.clearTimeout(t) }
  }, [finding, open])
  useEffect(() => {
    if (!going || going.chat !== open || !read) return
    setGoing(null)
    jumpTo(going.id)
  }, [going, open, read])

  const jumpTo = (id: string) => {
    const el = thread.current?.querySelector(`#${CSS.escape(`m-${id}`)}`)
    if (!el) { toast('It is older than what is shown: scroll up to bring it.'); return }
    el.scrollIntoView({ block: 'center', behavior: 'smooth' })
    el.classList.add('wa__row--found')
    window.setTimeout(() => el.classList.remove('wa__row--found'), 1600)
  }

  /** A forum's topic shown alone, read as Telegram's apps read one; or all of them again (`null`). */
  const chooseTopic = (t: string | null) => {
    if (!open || t === topic) return
    setChosen({ chat: open, topic: t })
    if (t && topicsKey) change<Topic[]>(topicsKey, (all) => all?.map((x) => (x.id === t ? { ...x, unread: 0 } : x)))
  }
  const topicTitle = (l: Line) => (telegram && chat?.extra?.forum && !topic ? topics.find((t) => t.id === (l.extra?.topic ?? '1'))?.title : undefined)
  const shownTopic = topics.find((t) => t.id === topic)

  const loadOlder = async () => {
    if (!open || !here || older === 'loading' || !lines.length) return
    const say = (state: 'loading' | 'asked' | null) => setOlderIn((all) => { const { [here]: _, ...rest } = all; return state ? { ...rest, [here]: state } : rest })
    say('loading')
    try {
      const got = await coreGet<Line[]>(linesPath(open, topic, { before: String(lines[0].at) }))
      if (!got.length) { say('asked'); return }
      if (hereNow.current === here) keepPlace()
      change<Line[]>(here, (was) => was && [...got.filter((g) => !was.some((x) => x.id === g.id)), ...was])
      say(null)
    } catch { say(null) }
  }

  /** Loads what is missing after a message, from the newer end of the gap: `before` is the time of the one after it. */
  const loadGap = async (l: Line, before: number) => {
    if (!open || !here) return
    const name = `${here}#${l.id}`
    const say = (state: GapState | null) => setGaps((all) => { const { [name]: _, ...rest } = all; return state ? { ...rest, [name]: state } : rest })
    say('loading')
    try {
      const got = await coreGet<Line[]>(linesPath(open, topic, { before: String(before) }))
      const had = new Set((known<Line[]>(here) ?? []).map((x) => x.id))
      if (hereNow.current === here) keepPlace()
      change<Line[]>(here, (was) => was && filled(was, got))
      // Some came, or there are none: what is still missing is asked for when it is in view. Else nobody could be asked.
      say(got.some((g) => !had.has(g.id) || (g.id === l.id && !g.gap)) ? null : got.length ? 'failed' : 'asked')
    } catch { say('failed') }
  }

  const tellTyping = (state: 'typing' | 'recording' | 'paused') => {
    if (!open) return
    if (state === 'typing' && Date.now() - lastTyping.current < 4000) return
    lastTyping.current = state === 'typing' ? Date.now() : 0
    void coreSend('POST', `${chatBase(open)}/typing`, { state }).catch(() => {})
  }

  /** Something went to a place: it is read again, and followed down to when the person is still there. */
  const sent = (to: Place = place) => {
    const key = linesKey(to.chat, to.topic)
    if (hereNow.current === key) { atBottom.current = true; setBelow(0) }
    void readNow(key)
    refresh(listKey)
  }

  /** Saves the message being changed. It stays open until the service took it. */
  const saveEdit = async (l: Line) => {
    const name = editOf(place, l.id)
    const words = draftOf(name, l.text)
    if (saving || !words.trim()) return
    setSaving(true)
    try {
      await coreSend('PATCH', msgBase(l), { text: words })
      dropDraft(name)
      setEditing((now) => (now?.id === l.id && now.chat === l.chat ? null : now))
      sent({ ...place, chat: l.chat })
    } catch (e) { toast(`Not changed. ${(e as Error).message}`, undefined, 'task-failed') }
    setSaving(false)
  }

  /** Sends one message to a place: it is in its chat from this moment (outbox.ts). */
  const put = (to: Place, name: string, body: Record<string, unknown>, look: Unsent['look'], more: { reply?: Line | null; file?: Pending; path?: string; told?: (key: string) => string } = {}) => {
    sendOut({
      ...to, what: 'message', name, path: more.path ?? `${chatBase(to.chat)}/send`,
      body: { ...body, quote: more.reply?.id, topic: to.topic ?? undefined },
      look: { ...look, quote: more.reply ? { who: more.reply.mine ? 'You' : more.reply.from_name || nameFor(more.reply.from_id), text: preview(more.reply) } : null },
      reply: more.reply ?? null, file: more.file, told: more.told,
    })
    if (hereNow.current === linesKey(to.chat, to.topic)) { atBottom.current = true; setBelow(0) }
  }

  /** Sends what is written: words, or each file waiting (the words with the first that can carry them), or a voice
      message. Each file is a message of its own. */
  const send = (voice?: Pending | null, silent = false) => {
    if (!open || !chat) return
    if (editing) return void saveEdit(editing)
    // As it is this moment, not as it was last drawn: a second press finds an empty box.
    let words = voice ? '' : draftOf(wordsOf(place), '')
    const files = voice ? [voice] : useWaiting.getState()[wordsOf(place)] ?? NO_FILES
    if (!files.length && !words.trim()) return
    let reply = draftOf<Line | null>(replyOf(place), null)
    if (voice) dropDraft(replyOf(place))
    else takeOut(place)
    const how = { silent: silent || undefined }
    for (const file of files) {
      const caption = file.kind === 'voice' ? '' : words
      if (caption) words = ''
      put(place, nameOf(chat), { ...how, text: caption }, { text: caption, media: { ...facts(file), size: file.file.size } }, { reply, file })
      if (file.preview) URL.revokeObjectURL(file.preview)
      reply = null
    }
    if (words.trim()) put(place, nameOf(chat), { ...how, text: words }, { text: words, media: null }, { reply })
    tellTyping('paused')
  }

  /** A sticker or a GIF from the panel: of the person's sets, seen in a chat, or made from a picture. */
  const sendChosen = (c: Chosen) => {
    if (!open || !chat) return
    const reply = draftOf<Line | null>(replyOf(place), null)
    dropDraft(replyOf(place))
    if (c.file) put(place, nameOf(chat), {}, { text: '', media: { kind: 'sticker', width: 512, height: 512 } }, { reply, file: { file: c.file, kind: 'sticker', width: 512, height: 512 } })
    else put(place, nameOf(chat), { sticker: c.sticker, emoji: c.emoji, again: c.again, gif: c.gif }, { text: '', media: { kind: c.look?.gif ? 'gif' : 'sticker', format: c.look?.format, emoji: c.look?.emoji }, src: c.look?.src }, { reply })
  }

  /** The message goes on to other chats: one message of its own in each. */
  const forward = (l: Line, to: string[]) => {
    for (const id of to) {
      const c = chats.find((x) => x.id === id)
      put({ account: account.id, chat: id, topic: null }, c ? nameOf(c) : id, { to: [id] }, { text: l.text, media: l.media, forwarded: true, of: { chat: l.chat, id: l.id } }, { path: `${msgBase(l)}/forward`, told: (key) => `${key}:${l.id}:${id}` })
    }
    // Its own chat shows it; for others, the person is told where it goes.
    if (to.length > 1 || to[0] !== open) toast(to.length > 1 ? `Forwarding to ${to.length} chats.` : `Forwarding to ${nameOf(chats.find((c) => c.id === to[0]) ?? { id: to[0], name: to[0] })}.`, to.length === 1 ? { label: 'Open', run: () => openChat(to[0]) } : undefined)
  }

  /** What is written (and the one file waiting, if any) sent later, at its time. The words stay in the box until it is
      scheduled; asked for twice (the answer did not come), its key has the core schedule it once. */
  const laterFiles = useRef(new Map<string, Promise<string>>())
  const schedule = async (at: number) => {
    if (!open) return
    if (pending.length > 1) throw new Error('Schedule one file at a time.')
    const [file] = pending
    const name = `later/${account.id}/${open}/${topic ?? ''}`
    const key = keyFor(name, { at, text, quote: replyTo?.id, file: file && [file.file.name, file.file.size, file.file.lastModified] })
    // Given once, also when it is asked for again: another file is another message.
    if (file && !laterFiles.current.has(key)) laterFiles.current.set(key, upload(account.id, file.file).catch((e) => { laterFiles.current.delete(key); throw e }))
    await coreSend('POST', `${chatBase(open)}/schedule`, { at, text, quote: replyTo?.id, topic: topic ?? undefined, file: file ? { ...facts(file), upload: await laterFiles.current.get(key) } : undefined, key })
    keyUsed(name)
    laterFiles.current.delete(key)
    takeOut(place)
    toast(`Scheduled for ${new Date(at).toLocaleString(undefined, { weekday: 'short', hour: '2-digit', minute: '2-digit' })}.`)
    readScheduled(open)
  }
  const scheduledNow = (x: Scheduled) => {
    void coreSend('POST', `${chatBase(x.chat)}/scheduled/${encodeURIComponent(x.id)}/send`).then(() => sent({ ...place, chat: x.chat, topic: null }), (e: Error) => toast(e instanceof CoreProblem && e.code === 'not_known' ? 'It is not known whether this arrived. Look in the chat before you send it again.' : `Not sent. ${e.message}`, undefined, 'task-failed')).then(() => readScheduled(x.chat))
  }
  const scheduledGone = (x: Scheduled) => void coreSend('DELETE', `${chatBase(x.chat)}/scheduled/${encodeURIComponent(x.id)}`).then(() => readScheduled(x.chat), failed('Not deleted.'))

  /** Files to send, waiting small above the message box until Send: several at once, up to 30. */
  const attach = async (list: FileList | File[] | null) => {
    if (waChannel) { toast('Demido posts words to a WhatsApp channel; files there are not built yet.'); return }
    const all = list ? Array.from(list) : []
    if (files.current) files.current.value = ''
    const big = all.filter((f) => f.size > 100 * 1024 * 1024)
    if (big.length) toast(`${big.map((f) => f.name).join(', ')}: a file sent from Demido is 100 MB at most.`, undefined, 'task-failed')
    const name = wordsOf(place)
    const ready = await Promise.all(all.filter((f) => f.size <= 100 * 1024 * 1024).map(prepare))
    changeWaiting(name, (p) => [...p, ...ready].slice(0, 30))
  }

  const failed = (what: string) => (e: Error) => toast(`${what} ${e.message}`, undefined, 'task-failed')
  const react = (l: Line, emoji: string) => {
    const mine = l.reactions.find((r) => r.mine)
    void coreSend('POST', `${msgBase(l)}/react`, { emoji: mine?.emoji === emoji ? '' : emoji }).then(() => readLines(l.chat), failed('Not sent.'))
  }
  const vote = (l: Line) => async (options: string[]) => { await coreSend('POST', `${msgBase(l)}/vote`, { options }); readLines(l.chat) }
  const pin = (l: Line) => void coreSend('POST', `${msgBase(l)}/pin`, { on: !l.pinned }).then(() => { readLines(l.chat); readPinned(l.chat) }, failed(l.pinned ? 'Not unpinned.' : 'Not pinned.'))
  const star = (l: Line) => void coreSend('POST', `${msgBase(l)}/star`, { on: !l.starred }).then(() => { readLines(l.chat); if (telegram && !l.starred) toast('Saved to your Saved Messages.') }, failed('Not done.'))
  const forget = (l: Line) => void coreSend('DELETE', `${msgBase(l)}?for_me=true`).then(() => {
    if (here) change<Line[]>(here, (all) => all?.filter((x) => x.id !== l.id || x.chat !== l.chat))
    readLines(l.chat)
  }, failed('Not deleted.'))
  const press = async (l: Line, b: Button_) => {
    if (b.kind === 'url' && b.url) { window.open(b.url, '_blank', 'noopener'); return }
    if (b.kind === 'copy' && b.copy) { void copyText(b.copy); return }
    if (b.kind !== 'callback' || !b.data) { toast('This button opens something of Telegram’s own: use it in Telegram.'); return }
    try {
      const a = await coreSend<{ message?: string | null; alert?: boolean; url?: string | null }>('POST', `${msgBase(l)}/press`, { data: b.data })
      if (a.url) window.open(a.url, '_blank', 'noopener')
      if (a.message) { if (a.alert) setAnswer(a.message); else toast(a.message) }
      readLines(l.chat)
    } catch (e) { toast(`The bot did not answer. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const setChat = (chat: Chat, change: { pinned?: boolean; archived?: boolean; muted?: boolean; marked?: boolean }) => void coreSend('PATCH', chatBase(chat.id), change).then(() => readChats(), failed('Not changed.'))
  const remove = async (l: Line) => {
    setDeleting(null)
    await coreSend('DELETE', msgBase(l)).then(() => readLines(l.chat), failed('Not deleted.'))
  }
  const doAsked = async () => {
    if (!chat || !asking) return
    const what = asking
    setAsking(null)
    try {
      if (what === 'block' || what === 'unblock') await coreSend('POST', `${base(account.id)}/people/${encodeURIComponent(chat.id)}/block`, { on: what === 'block' })
      else if (what === 'unfollow') await coreSend('PATCH', `${base(account.id)}/groups/${encodeURIComponent(chat.id)}`, { leave: true })
      else await coreSend('POST', `${chatBase(chat.id)}/clear`, { delete: what === 'delete' })
      if (what === 'delete' || what === 'unfollow') { setOpen((now) => (now === chat.id ? null : now)); setDetails(false) } else if (what === 'clear') { change<Line[]>(linesKey(chat.id, topic), () => []); readLines(chat.id) }
      toast(what === 'block' ? `${nameOf(chat)} is blocked.` : what === 'unblock' ? `${nameOf(chat)} is unblocked.` : what === 'unfollow' ? `You no longer follow ${nameOf(chat)}.` : what === 'clear' ? 'The chat is cleared.' : 'The chat is deleted.')
      void readChats()
    } catch (e) { toast(`Not done. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const openChat = (id: string) => {
    setOpen(id); setDetails(false); setStarredView(null)
  }

  const places = useMemo(() => [...new Set(chats.filter((c) => c.place).map((c) => c.place!))], [chats])
  const inPlace = chats.filter((c) => !discord || (server === 'home' ? !c.place : c.place === server))
  const folder = filter.startsWith('f:') ? folders.find((f) => `f:${f.id}` === filter) : undefined
  // A WhatsApp community is not a conversation: its groups are, named with it (G38).
  const communities = chats.filter((c) => c.kind === 'community')
  const shown = inPlace.filter((c) => {
    if (c.kind === 'community') return false
    if (folder) { if (!inFolder(folder, c)) return false } else if (archived ? !c.archived : c.archived) return false
    if (filter === 'unread' && !c.unread && !c.marked) return false
    if (filter === 'groups' && c.kind !== 'group') return false
    if (filter === 'channels' && c.kind !== 'channel') return false
    if (filter === 'communities' && !c.extra?.community) return false
    return !q || nameOf(c).toLowerCase().includes(q.toLowerCase()) || c.last_text.toLowerCase().includes(q.toLowerCase())
  })
  const sections: { id: string; label?: string; chats: Chat[] }[] = filter === 'communities'
    ? communities.map((m) => ({ id: m.id, label: nameOf(m), chats: shown.filter((c) => c.extra?.community === m.id).sort((a, b) => Number(!!b.extra?.announcements) - Number(!!a.extra?.announcements)) })).filter((x) => x.chats.length)
    : [{ id: 'all', chats: shown }]
  const archivedCount = inPlace.filter((c) => c.archived).length
  // A WhatsApp channel shows its posts' reactions as counts, and only its owner and admins post there (G38).
  const waChannel = svc.id === 'whatsapp' && chat?.kind === 'channel'
  const readOnly = waChannel && !['owner', 'admin'].includes(chat?.extra?.role ?? '')
  // A Telegram secret chat (G45): read here only; written in only once it is going.
  const secretChat = chat?.kind === 'secret'
  const secretState = chat?.extra?.secret?.state
  const byId = useMemo(() => new Map(lines.map((l) => [l.id, l])), [lines])
  const me = lines.find((l) => l.mine)?.from_id
  const nameFor = (id?: string | null) => (!id ? '' : id === me || (!!account.handle && id.split('@')[0] === account.handle.replace(/\D/g, '')) ? account.name : chats.find((c) => c.id === id)?.name ?? lines.find((l) => l.from_id === id && l.from_name)?.from_name ?? id.split('@')[0])
  const typingIn = (id: string) => { const t = typing[id]; return t && t.until > Date.now() ? (t.state === 'recording' ? 'recording audio…' : 'typing…') : null }
  const keyboard = useMemo(() => {
    const k = [...lines].reverse().find((l) => !l.mine && l.extra?.keyboard)
    return k?.extra?.keyboard && !k.extra.keyboard.hide ? k.extra.keyboard : null
  }, [lines])

  const menuFor = (c: Chat): MenuEntry[] => [
    { label: c.pinned ? 'Unpin' : 'Pin', lead: <Icon icon={c.pinned ? PinOff : Pin} size="sm" />, onSelect: () => setChat(c, { pinned: !c.pinned }) },
    { label: c.muted_until ? 'Unmute' : 'Mute', lead: <Icon icon={BellOff} size="sm" />, onSelect: () => setChat(c, { muted: !c.muted_until }) },
    { label: c.archived ? 'Unarchive' : 'Archive', lead: <Icon icon={c.archived ? ArchiveRestore : Archive} size="sm" />, onSelect: () => setChat(c, { archived: !c.archived }) },
    c.unread || c.marked
      ? { label: 'Mark as read', lead: <Icon icon={CheckCheck} size="sm" />, onSelect: () => { markRead(c.id, null); if (c.marked) setChat(c, { marked: false }) } }
      : { label: 'Mark as unread', lead: <Icon icon={CheckCheck} size="sm" />, onSelect: () => setChat(c, { marked: true }) },
  ]
  const lineMenu = (l: Line): MenuEntry[] => l.extra?.service ? [] : [
    ...(!l.deleted && !waChannel ? [{ label: 'Reply', lead: <Icon icon={Reply} size="sm" />, onSelect: () => { setReplyTo(l); setEditing(null) } }] : []),
    ...(full && !l.deleted && !secretChat ? [{ label: 'Forward…', lead: <Icon icon={Forward} size="sm" />, onSelect: () => setForwarding(l) }] : []),
    ...(l.text ? [{ label: 'Copy', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(l.text) }] : []),
    ...(!l.deleted && !waChannel && !secretChat ? [{ label: l.pinned ? 'Unpin' : 'Pin', lead: <Icon icon={l.pinned ? PinOff : Pin} size="sm" />, onSelect: () => pin(l) }] : []),
    ...(full && !l.deleted && !waChannel && !secretChat ? [{ label: telegram ? 'Save to Saved Messages' : l.starred ? 'Unstar' : 'Star', lead: <Icon icon={l.starred ? StarOff : Star} size="sm" />, onSelect: () => star(l) }] : []),
    ...(account.service === 'whatsapp' && l.media?.kind === 'sticker' && !l.deleted ? [{ label: 'Add to favourite stickers', lead: <Icon icon={Star} size="sm" />, onSelect: () => void faveSticker(account.id, { chat: l.chat, msg: l.id }, true).catch(failed('Not added.')) }] : []),
    ...(l.media && !['location', 'contact', 'poll'].includes(l.media.kind) ? [{ label: 'Save', lead: <Icon icon={Download} size="sm" />, onSelect: () => window.open(fileUrl(account.id, l.chat, l.id, true), '_blank', 'noopener') }] : []),
    ...(l.mine && !l.deleted && !l.media && !secretChat && (discord || Date.now() - l.at < (telegram ? 48 * 3600_000 : 15 * 60_000)) ? [{ label: 'Edit', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => { setEditing(l) } }] : []),
    { kind: 'sep' as const },
    ...(full && !waChannel && !(telegram && l.chat.startsWith('-100')) ? [{ label: 'Delete for me', lead: <Icon icon={Trash2} size="sm" />, onSelect: () => forget(l) }] : []),
    ...((l.mine || secretChat) && !l.deleted ? [{ label: secretChat ? 'Delete on both sides…' : 'Delete for everyone…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setDeleting(l) }] : []),
  ]

  /* the conversation, day by day; photos and videos sent together as an album; where some are missing, that is said */
  const rows: ReactNode[] = []
  const gapAfter = (l: Line) => {
    if (!l.gap || !here) return
    const next = lines[lines.indexOf(l) + 1]
    const before = next?.at ?? Date.now()
    rows.push(<Gap key={`gap-${l.id}`} state={gaps[`${here}#${l.id}`]} before={before} onLoad={() => void loadGap(l, before)} />)
  }
  let day = ''
  const used = new Set<string>()
  lines.forEach((l, i) => {
    if (used.has(l.id)) return
    const d = dayOf(l.at)
    if (d !== day) { day = d; rows.push(<div key={`day-${l.at}`} className="wa__day"><span>{d}</span></div>) }
    if (unreadFrom?.id === l.id) rows.push(<div key="unread" className="wa__unread-sep"><span>{unreadFrom.n === 1 ? '1 unread message' : `${count(unreadFrom.n)} unread messages`}</span></div>)
    if (l.extra?.service) {
      if (l.text) rows.push(<div key={l.id} id={`m-${l.id}`} className="wa__service"><span>{l.text}</span></div>)
      gapAfter(l)
      return
    }
    // An album: Telegram says which; WhatsApp's are four or more sent one after the other.
    let album: Line[] = []
    if (visual(l)) {
      const same = (x: Line) => visual(x) && x.from_id === l.from_id && x.mine === l.mine && (l.extra?.album ? x.extra?.album === l.extra.album : !telegram && x.at - l.at < 120_000 && !x.quote)
      let j = i
      while (j < lines.length && same(lines[j]) && (j === i || !lines[j - 1].gap) && (j === i || !lines[j - 1].text || telegram)) j++
      album = lines.slice(i, j)
      if (album.length < (telegram ? 2 : 4)) album = []
      album.forEach((a) => used.add(a.id))
    }
    const last = album.length ? album[album.length - 1] : l
    const caption = album.length ? album.find((a) => a.text) : l
    const first = i === 0 || lines[i - 1].from_id !== l.from_id || lines[i - 1].mine !== l.mine || dayOf(lines[i - 1].at) !== d || !!lines[i - 1].extra?.service
    const quoted = l.quote ? byId.get(l.quote.id) : undefined
    const bare = l.media && l.media.kind === 'sticker' && !l.text
    const round = l.media?.round
    const extra = l.extra ?? {}
    rows.push(
      <ContextMenu key={l.id} items={lineMenu(l)}>
        <div className="wa__row" data-mine={l.mine ? '' : undefined} data-first={first ? '' : undefined} id={`m-${l.id}`}>
          {!l.mine && chat?.kind === 'group' && (first ? <Picture account={account.id} who={l.from_id} name={l.from_name || nameFor(l.from_id)} version={pictures} /> : <span className="wa__gap" />)}
          <div className="wa__stack">
            <div className={`wa__bubble${bare || round ? ' wa__bubble--bare' : ''}${album.length ? ' wa__bubble--album' : ''}`}>
              {first && !l.mine && chat?.kind === 'group' && <span className="wa__who">{l.from_name || nameFor(l.from_id)}</span>}
              {l.forwarded && <span className="wa__forwarded"><Icon icon={Forward} size="sm" />Forwarded</span>}
              {l.quote && (
                <button type="button" className="wa__quote" onClick={() => jumpTo(l.quote!.id)}>
                  <strong>{quoted?.mine ? 'You' : quoted?.from_name || nameFor(l.quote.from_id)}</strong>
                  <span>{quoted ? (quoted.text || (quoted.media ? `[${quoted.media.kind}]` : '')) : l.quote.text}</span>
                </button>
              )}
              {l.deleted ? <p className="wa__deleted">{l.mine ? 'You deleted this message.' : 'This message was deleted.'}</p> : (
                <>
                  {album.length ? <Album lines={album as Carrier[]} account={account.id} service={svc.id} onOpen={(src, kind) => setViewing({ src, kind })} /> : <Carried line={l} account={account.id} service={svc.id} local={ownFile(account.id, l.chat, l.id)} onOpen={(src, kind) => setViewing({ src: src.startsWith('blob:') ? fileUrl(account.id, l.chat, l.id) : src, kind })} onVote={vote(l)} />}
                  {/^\[(a picture|a video|a voice message|a file|a sticker|a picture or a file)\]$/.test(l.text) && !l.media
                    ? <p className="wa__deleted">{l.text.slice(1, -1).replace(/^a /, 'A ')}, kept before Demido kept files: open it on your phone.</p>
                    : caption?.text && <p className="wa__text"><Words text={caption.text} entities={caption.extra?.entities} mentions={caption.extra?.mentions} nameFor={nameFor} service={svc.id} /></p>}
                  {extra.link && <LinkCard link={extra.link} picture={telegram && extra.link.photo ? thumbUrl(account.id, l.chat, l.id) : undefined} />}
                </>
              )}
              <span className="wa__meta">
                {last.pinned && <Icon icon={Pin} size="sm" label="Pinned" />}
                {last.starred && <Icon icon={Star} size="sm" label="Starred" />}
                {extra.views != null && <span className="wa__views"><Icon icon={Eye} size="sm" />{count(extra.views)}</span>}
                {extra.author && `${extra.author} · `}
                {topicTitle(l) && <span className="wa__topic-tag">{topicTitle(l)} · </span>}
                {extra.ttl ? <span className="wa__views" title={extra.expires ? 'Disappears soon' : `Disappears ${extra.ttl} seconds after it is seen`}><Icon icon={Timer} size="sm" />{extra.ttl < 60 ? `${extra.ttl}s` : extra.ttl < 3600 ? `${Math.round(extra.ttl / 60)}m` : extra.ttl < 86400 ? `${Math.round(extra.ttl / 3600)}h` : `${Math.round(extra.ttl / 86400)}d`}</span> : null}
                {last.edited && !last.deleted && 'Edited · '}{clock(last.at)}{last.mine && <Ticks state={last.state} />}
              </span>
              {!l.deleted && (
                <span className="wa__actions">
                  {!secretChat && <ReactionButton align={l.mine ? 'end' : 'start'} trigger={<Icon icon={Smile} size="sm" />} chosen={l.reactions.find((r) => r.mine)?.emoji} onPick={(e) => react(l, e)} />}
                  {!waChannel && <button type="button" className="wa__action" aria-label="Reply" onClick={() => { setReplyTo(l); setEditing(null) }}><Icon icon={Reply} size="sm" /></button>}
                  <Menu align={l.mine ? 'end' : 'start'} trigger={<button type="button" className="wa__action" aria-label="More"><Icon icon={ChevronDown} size="sm" /></button>} items={lineMenu(l)} />
                </span>
              )}
            </div>
            {extra.buttons && extra.buttons.length > 0 && !l.deleted && (
              <div className="wa__buttons">
                {extra.buttons.map((row, r) => <div key={r} className="wa__buttons-row">{row.map((b, k) => <button key={k} type="button" className="wa__button" disabled={b.kind === 'disabled'} onClick={() => void press(l, b)}>{b.text}{b.kind === 'url' && ' ↗'}</button>)}</div>)}
              </div>
            )}
            {telegram && extra.comments && (
              <button type="button" className="wa__comments-open" onClick={() => { setCommentsOn(l); setDetails(false) }}>
                <Icon icon={MessageCircle} size="sm" />{extra.comments.count ? `${count(extra.comments.count)} ${extra.comments.count === 1 ? 'comment' : 'comments'}` : 'Leave a comment'}
              </button>
            )}
            {extra.counts ? (extra.counts.length > 0 || l.reactions.some((r) => r.mine)) && (
              <div className="wa__reactions">
                {/* A channel's: counts, the person's own among them (G38). */}
                {[...extra.counts, ...l.reactions.filter((r) => r.mine && !extra.counts!.some((c) => c.emoji === r.emoji)).map((r) => ({ emoji: r.emoji, count: 1 }))].map((c) => {
                  const mine = l.reactions.some((r) => r.mine && r.emoji === c.emoji)
                  return <Tip key={c.emoji} label={`${c.count} ${c.count === 1 ? 'reaction' : 'reactions'}${mine ? ', yours among them' : ''}`}><button type="button" className="wa__reaction" data-mine={mine ? '' : undefined} onClick={() => react(l, c.emoji)}><ReactionFace emoji={c.emoji} /><span>{count(c.count)}</span></button></Tip>
                })}
              </div>
            ) : l.reactions.length > 0 && (
              <div className="wa__reactions">
                {[...new Set(l.reactions.map((r) => r.emoji))].map((e) => {
                  const by = l.reactions.filter((r) => r.emoji === e)
                  return <Tip key={e} label={by.map((r) => (r.mine ? 'You' : r.from_name || nameFor(r.from_id))).join(', ')}><button type="button" className="wa__reaction" data-mine={by.some((r) => r.mine) ? '' : undefined} onClick={() => full && react(l, e)}><ReactionFace emoji={e} />{by.length > 1 && <span>{by.length}</span>}</button></Tip>
                })}
              </div>
            )}
          </div>
        </div>
      </ContextMenu>,
    )
    gapAfter(last)
  })
  // What is on its way, and what did not go: after everything else, in the order it was written.
  onTheirWay.forEach((i, n) => {
    const d = dayOf(i.at)
    if (d !== day && !(lines.length && i.at < lines[lines.length - 1].at)) { day = d; rows.push(<div key={`day-${i.key}`} className="wa__day"><span>{d}</span></div>) }
    rows.push(<UnsentRow key={i.key} item={i} first={n === 0 && !lines[lines.length - 1]?.mine} service={svc.id} serviceName={svc.name} standing={standing} waits={Boolean(waitsFor(i, unsentHere))} onOpen={(src, kind) => setViewing({ src, kind })} />)
  })

  const chatRow = (c: Chat) => {
    const its = wordsOf({ account: account.id, chat: c.id, topic: null })
    const waiting = c.id !== open ? useWaiting.getState()[its]?.length ?? 0 : 0
    const draft = c.id !== open ? draftOf(its, '').trim() || (waiting ? (waiting === 1 ? '1 file to send' : `${waiting} files to send`) : '') : ''
    // What did not go says so before anything else; what is on its way is what was said last.
    const its_ = unsent.filter((i) => i.what !== 'story' && i.chat === c.id && i.became === null)
    const stuck = its_.find((i) => i.state === 'failed' || i.state === 'unknown')
    const going = its_.at(-1)
    const said = (i: Unsent) => i.look.text || (i.look.media ? `[${i.look.media.kind}]` : '')
    // A community's group says its community, but where the list is laid out by community already.
    const place = !discord && c.place && filter !== 'communities' ? c.place : ''
    return (
      <li key={c.id}>
        <ContextMenu items={full && c.kind !== 'secret' ? menuFor(c) : null}>
          <button type="button" className="d-row" aria-current={c.id === open} onClick={() => openChat(c.id)}>
            <span className="d-row__lead">{c.kind === 'voice' ? <Icon icon={Volume2} /> : c.kind === 'channel' && discord ? <Icon icon={Hash} /> : <Picture account={account.id} who={c.extra?.secret?.peer ?? c.id} name={nameOf(c)} group={c.kind !== 'direct' && c.kind !== 'secret'} version={pictures} />}</span>
            <span className="d-row__text">
              <span className="d-row__title" style={{ fontWeight: c.unread || c.marked ? 'var(--d-font-weight-semibold)' : undefined }}>
                {c.kind === 'secret' && <Icon icon={Lock} size="sm" label="Secret chat" />}{c.extra?.announcements && <Icon icon={Megaphone} size="sm" label="Announcements" />}{nameOf(c)}{c.extra?.verified && <Icon icon={BadgeCheck} size="sm" label="Verified" />}
              </span>
              <span className="d-row__sub" data-typing={typingIn(c.id) && !stuck ? '' : undefined}>{stuck ? <><span className="wa__stuck" data-tone={stuck.state === 'unknown' ? 'unsure' : undefined}><Icon icon={stuck.state === 'unknown' ? CircleHelp : CircleAlert} size="sm" label={stuck.state === 'unknown' ? 'May not have arrived:' : 'Not sent:'} /></span> {said(stuck)}</> : typingIn(c.id) ?? (going ? <><Icon icon={Clock} size="sm" label="Being sent" /> {said(going)}</> : draft ? <><span className="wa__draft">Draft:</span> {draft}</> : c.kind === 'voice' && c.members?.length ? `In it now: ${c.members.map((m) => m.name ?? m.id).join(', ')}` : [place, c.last_text].filter(Boolean).join(' · '))}</span>
            </span>
            <span className="d-row__meta wa__meta-list">
              <span data-unread={c.unread || c.marked ? '' : undefined}>{listTime(c.last_at)}</span>
              <span className="app-row" style={{ gap: 4 }}>{late.has(c.id) && <LateMark />}{c.muted_until !== 0 && <Icon icon={BellOff} size="sm" label="Muted" />}{c.pinned && <Icon icon={Pin} size="sm" label="Pinned" />}{c.unread ? <span className="d-badge wa__unread">{count(c.unread)}</span> : c.marked ? <span className="d-badge wa__unread wa__unread--dot" aria-label="Marked unread" /> : null}</span>
            </span>
          </button>
        </ContextMenu>
      </li>
    )
  }
  const pinnedNow = pinnedLines[pinnedAt % Math.max(1, pinnedLines.length)]
  const preview = (l: Line) => l.text.replace(/([*_~`])(\S(?:.*?\S)?)\1/g, '$2') || (l.media ? (l.media.kind === 'poll' ? `📊 ${l.media.question ?? 'Poll'}` : l.media.kind === 'sticker' ? `${l.media.emoji ?? ''} Sticker` : `[${l.media.kind}]`) : '')
  const secretSaid = chat?.kind === 'secret' ? `Secret chat · read in Demido only${chat.extra?.secret?.ttl ? ` · disappears ${lasting(chat.extra.secret.ttl)} after seen` : ''}` : null
  // Shown when nothing else is beside the chat, in a server's channel.
  const showMembers = discord && membersOn && !!chat?.place && !details && !commentsOn && !askOpen
  const head = chat && (typingIn(chat.id) ?? secretSaid ?? ((chat.place && (discord ? chat.place : `${chat.place} community`)) || (chat.kind === 'group' ? (chat.members?.length ? chat.members.map((m) => m.name ?? '').filter(Boolean).slice(0, 6).join(', ') || `${chat.members.length} members` : 'a group') : chat.kind === 'channel' ? (chat.extra?.followers != null ? `${count(chat.extra.followers)} followers` : 'a channel') : chat.extra?.bot ? 'bot' : seenAt(presence) ?? 'Click for contact info')))

  return (
    <div className="msgs__body wa" data-layout={discord ? 'discord' : 'chat'} data-open={chat ? '' : undefined} data-details={(details || commentsOn || askOpen || showMembers) && chat ? '' : undefined}>
      {discord && (
        <nav className="dc__servers" aria-label="Servers">
          <Tip side="right" label="Direct messages"><button type="button" className="dc__server" aria-current={server === 'home'} onClick={() => setServer('home')}><Icon icon={MessagesSquare} /></button></Tip>
          {places.map((p) => <Tip key={p} side="right" label={p}><button type="button" className="dc__server" aria-current={server === p} data-unread={chats.some((c) => c.place === p && c.unread) ? '' : undefined} onClick={() => setServer(p)}>{p.slice(0, 2).toUpperCase()}</button></Tip>)}
        </nav>
      )}
      <aside className="app-side" aria-label={`${svc.name} chats`}>
        <div className="app-row">
          {accounts && accounts.length > 1 && !starredView && !archived ? (
            // Several of the person's accounts at this service: each with how it stands.
            <span className="acs"><Menu trigger={<Button size="sm" variant="ghost" aria-label={`Account: ${account.name}. Choose another`}><span className="acs__name">{account.name}</span><Icon icon={ChevronDown} size="sm" /></Button>}
              items={accounts.map((a) => ({ label: <span className="acs__one">{a.name}<span className="d-text-tertiary">{a.handle}</span><StandingMark of={a} /></span>, lead: a.id === account.id ? <Icon icon={Check} size="sm" label="Shown now" /> : <span className="acs__none" />, onSelect: () => onAccount?.(a.id) }))} />
              {accounts.some((a) => a.id !== account.id) && accounts.filter((a) => a.id !== account.id).map((a) => <StandingMark key={a.id} of={a} />)}</span>
          ) : <span className="d-type-headline" style={{ flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis' }}>{starredView ? 'Starred messages' : archived ? 'Archived' : discord && server !== 'home' ? server : account.name}</span>}
          {(archived || starredView) && <Button size="sm" variant="ghost" onClick={() => { setArchived(false); setStarredView(null) }}>Back</Button>}
          {full && !starredView && <Menu align="end" trigger={<Button size="sm" variant="ghost" iconOnly aria-label="New chat or group"><Icon icon={MessageSquarePlus} size="sm" /></Button>} items={[
            { label: 'New chat', lead: <Icon icon={MessageSquarePlus} size="sm" />, onSelect: () => setStarting(true) },
            { label: 'New group', lead: <Icon icon={Users} size="sm" />, onSelect: () => setGroupNew(true) },
          ]} />}
          <Menu align="end" trigger={<Button size="sm" variant="ghost" iconOnly aria-label="More"><Icon icon={ChevronDown} size="sm" /></Button>} items={[
            ...(full ? [{ label: 'Profile and privacy…', lead: <Icon icon={UserCog} size="sm" />, onSelect: () => setProfileOpen(true) }] : []),
            ...(full ? [{ label: 'Starred messages', lead: <Icon icon={Star} size="sm" />, onSelect: () => void coreGet<Line[]>(`${base(account.id)}/starred`).then(setStarredView, failed('Not read.')) }] : []),
            { label: <span className="app-row" style={{ gap: 'var(--d-space-8)' }}><Switch label="Send read receipts" checked={account.send_read} onChange={() => {}} />Send read receipts</span>, onSelect: () => void coreSend('PATCH', base(account.id), { send_read: !account.send_read }).then(() => toast(account.send_read ? 'Opening a chat no longer tells people you read it.' : `Opening a chat tells people you read it, as ${svc.name} does.`)) },
            { label: 'Set every chat as read in Demido', lead: <Icon icon={CheckCheck} size="sm" />, onSelect: () => void coreSend('POST', `${base(account.id)}/read`).then(() => readChats()) },
            { kind: 'sep' },
            { label: 'Remove the account…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: onRemove },
          ]} />
        </div>
        <StandingLine of={account} kind="linked" service={svc.name} named={Boolean(accounts && accounts.length > 1)} onLinkAgain={onLinkAgain} />
        <label className="d-input-wrap"><Icon icon={Search} /><input className="d-input" type="search" placeholder="Search chats and messages" aria-label="Search" value={q} onChange={(e) => setQ(e.target.value)} /></label>
        {full && !starredView && (
          <div className="wa__filters" role="tablist" aria-label="Show">
            {[{ id: 'all', label: 'All' }, { id: 'unread', label: 'Unread' }, { id: 'groups', label: 'Groups' }, ...(communities.length ? [{ id: 'communities', label: 'Communities' }] : []), ...(chats.some((c) => c.kind === 'channel') ? [{ id: 'channels', label: 'Channels' }] : []), ...folders.map((f) => ({ id: `f:${f.id}`, label: `${f.emoji ? `${f.emoji} ` : ''}${f.title}` }))].map((f) => (
              <button key={f.id} type="button" role="tab" aria-selected={filter === f.id} className="d-chip wa__filter" onClick={() => { setFilter(f.id); setArchived(false) }}>{f.label}</button>
            ))}
          </div>
        )}
        {unsent.filter((i) => i.what === 'story' && (i.state === 'failed' || i.state === 'unknown') && i.became === null).map((i) => <UnsentStory key={i.key} item={i} service={svc.name} standing={standing} onEdit={() => { setStoryAgain(i); setStoryNew(true) }} />)}
        <div className="app-side__scroll">
          {full && !starredView && !archived && !q && <StoriesRow posting={unsent.some((i) => i.what === 'story' && (i.state === 'queued' || i.state === 'sending'))} people={posters(stories)} service={svc.id} onOpen={setStoryOpen} onNew={() => setStoryNew(true)} picture={(who, name) => <Picture account={account.id} who={who} name={name} version={pictures} />} />}
          {starredView ? (
            <ul className="d-list">
              {starredView.map((l) => (
                <li key={`${l.chat}-${l.id}`}><button type="button" className="d-row" onClick={() => { openChat(l.chat); setGoing(l) }}>
                  <span className="d-row__text"><span className="d-row__title">{nameOf({ id: l.chat, name: chats.find((c) => c.id === l.chat)?.name ?? l.chat })}</span><span className="d-row__sub">{l.mine ? 'You: ' : ''}{preview(l)}</span></span>
                  <span className="d-row__meta">{listTime(l.at)}</span>
                </button></li>
              ))}
              {!starredView.length && <li className="app-empty">No starred messages.</li>}
            </ul>
          ) : (
            <ul className="d-list">
              {!archived && !folder && filter === 'all' && !q && archivedCount > 0 && (
                <li><button type="button" className="d-row d-row--compact" onClick={() => setArchived(true)}><span className="d-row__lead"><Icon icon={Archive} /></span><span className="d-row__text"><span className="d-row__title">Archived</span></span><span className="d-row__meta">{archivedCount}</span></button></li>
              )}
              {sections.map((x) => (
                <Fragment key={x.id}>
                  {x.label && <li role="presentation" className="d-list__label">{x.label}</li>}
                  {x.chats.map(chatRow)}
                </Fragment>
              ))}
              {!shown.length && <li className="app-empty">{chats.length ? (filter === 'unread' ? 'No unread chats.' : 'No chat matches.') : standing ? 'Your chats come here once it is connected.' : 'Reading your chats…'}</li>}
            </ul>
          )}
          {!starredView && found && found.length > 0 && (
            <>
              <p className="d-list__label">Messages</p>
              <ul className="d-list">
                {found.map((l) => (
                  <li key={`${l.chat}-${l.id}`}><button type="button" className="d-row" onClick={() => { openChat(l.chat); setQ(''); setGoing(l) }}>
                    <span className="d-row__text"><span className="d-row__title">{nameOf({ id: l.chat, name: chats.find((c) => c.id === l.chat)?.name ?? l.chat })}</span><span className="d-row__sub">{l.mine ? 'You: ' : ''}{l.text}</span></span>
                    <span className="d-row__meta">{listTime(l.at)}</span>
                  </button></li>
                ))}
              </ul>
            </>
          )}
        </div>
        <p className="app-side__foot">{account.handle} · {account.state === 'gone' ? 'link ended' : standing ? 'not connected' : 'connected'}{account.send_read ? ' · read receipts on' : ' · read receipts off'}</p>
      </aside>
      <section className="chat" aria-label="Conversation" onDragOver={(e) => e.preventDefault()} onDrop={(e) => { e.preventDefault(); void attach(e.dataTransfer.files) }}>
        {chat ? (
          <>
            <header className="chat__head">
              <Button size="sm" variant="ghost" iconOnly className="wa__back" aria-label="Back to the chats" onClick={() => setOpen(null)}><Icon icon={ArrowLeft} /></Button>
              <button type="button" className="msgs__title" onClick={() => setDetails(!details)}>
                {(!discord || chat.kind !== 'channel') && <Picture account={account.id} who={chat.extra?.secret?.peer ?? chat.id} name={nameOf(chat)} group={chat.kind !== 'direct' && chat.kind !== 'secret'} version={pictures} />}
                <span className="msgs__title-text"><span className="chat__title">{nameOf(chat)}</span>
                  <span className="d-type-caption d-text-tertiary" data-typing={typingIn(chat.id) ? '' : undefined} data-online={presence?.online && !typingIn(chat.id) ? '' : undefined}>{head}</span>
                </span>
              </button>
              <span className="app-spacer" />
              {!secretChat && <Tip label="Ask about this chat, beside it" side="bottom"><Button size="sm" variant="ghost" pressed={askOpen} onClick={() => { setAskOpen(!askOpen); setDetails(false); setCommentsOn(null) }}><Icon icon={MessagesSquare} size="sm" /><span className="wa__ask">Ask Demido</span></Button></Tip>}
              {full && scheduled.some((x) => x.state !== 'sent') && <Tip label="Scheduled messages" side="bottom"><Button size="sm" variant="ghost" aria-label={`Scheduled messages: ${scheduled.filter((x) => x.state !== 'sent').length}`} onClick={() => setScheduledOpen(true)}><Icon icon={Clock} size="sm" />{scheduled.filter((x) => x.state !== 'sent').length}</Button></Tip>}
              {telegram && chat.kind === 'direct' && !chat.extra?.own && !chat.extra?.bot && <Tip label="Start a secret chat, read in Demido only" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Start a secret chat" onClick={() => setSecretAsk(true)}><Icon icon={Lock} size="sm" /></Button></Tip>}
              {secretChat && secretState === 'ready' && <Menu align="end" trigger={<Button size="sm" variant="ghost" aria-label="Disappearing messages"><Icon icon={Timer} size="sm" />{chat.extra?.secret?.ttl ? lasting(chat.extra.secret.ttl) : 'Off'}</Button>} items={[
                { kind: 'label', label: 'Messages disappear after they are seen' },
                ...TIMERS.map((t) => ({ label: t ? lasting(t) : 'Off', onSelect: () => void coreSend('PUT', `${chatBase(chat.id)}/secret/timer`, { seconds: t }).catch(failed('Not set.')) })),
              ]} />}
              {(svc.id === 'whatsapp' || (telegram && !secretChat && !chat.extra?.bot)) && chat.kind === 'direct' && !chat.extra?.own && <>
                <Tip label={`Voice call with ${nameOf(chat)}`} side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label={`Voice call with ${nameOf(chat)}`} onClick={() => void startCall(account.id, chat.id, false, svc.id)}><Icon icon={Phone} size="sm" /></Button></Tip>
                <Tip label={`Video call with ${nameOf(chat)}`} side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label={`Video call with ${nameOf(chat)}`} onClick={() => void startCall(account.id, chat.id, true, svc.id)}><Icon icon={Video} size="sm" /></Button></Tip>
              </>}
              {discord && chat.place && <Tip label={membersOn ? 'Hide the member list' : 'Show the member list'} side="bottom"><Button size="sm" variant="ghost" iconOnly pressed={showMembers} aria-label="Member list" onClick={() => { setMembersOn(!showMembers); if (!showMembers) { setDetails(false); setAskOpen(false); setCommentsOn(null) } }}><Icon icon={UsersRound} size="sm" /></Button></Tip>}
              <Tip label="Search in this chat" side="bottom"><Button size="sm" variant="ghost" iconOnly pressed={finding !== null} aria-label="Search in this chat" onClick={() => setFinding(finding === null ? '' : null)}><Icon icon={Search} size="sm" /></Button></Tip>
              <Tip label={`Ask ${svc.name} for the newest`} side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Read again" onClick={() => void askNewest(chat.id, topic, true)}><Icon icon={RefreshCw} size="sm" /></Button></Tip>
              <Tip label="Details" side="bottom"><Button size="sm" variant="ghost" iconOnly pressed={details && !commentsOn} aria-label="Details" onClick={() => { setDetails(commentsOn ? true : !details); setCommentsOn(null); setAskOpen(false) }}><Icon icon={Info} size="sm" /></Button></Tip>
            </header>
            {topics.length > 0 && (
              <div className="wa__topics" role="tablist" aria-label="Topics">
                <button type="button" role="tab" aria-selected={!topic} className="d-chip wa__filter" onClick={() => chooseTopic(null)}>All</button>
                {topics.filter((t) => !t.hidden || t.id === topic).map((t) => (
                  <button key={t.id} type="button" role="tab" aria-selected={topic === t.id} className="d-chip wa__filter wa__topic" onClick={() => chooseTopic(t.id)}>
                    <span className="wa__topic-dot" style={{ background: `#${(t.color || 0x6fb9f0).toString(16).padStart(6, '0')}` }} />
                    {t.closed && <Icon icon={Lock} size="sm" label="Closed" />}{t.title}
                    {t.unread > 0 && <span className="d-badge wa__unread">{count(t.unread)}</span>}
                  </button>
                ))}
              </div>
            )}
            {finding !== null && (
              <div className="wa__find">
                <label className="d-input-wrap"><Icon icon={Search} /><input className="d-input" autoFocus type="search" placeholder={`Search in ${nameOf(chat)}`} value={finding} onChange={(e) => setFinding(e.target.value)} onKeyDown={(e) => e.key === 'Escape' && setFinding(null)} /></label>
                {foundHere && (
                  <ul className="d-list wa__find-list">
                    {foundHere.map((l) => <li key={l.id}><button type="button" className="d-row d-row--compact" onClick={() => jumpTo(l.id)}><span className="d-row__text"><span className="d-row__title">{l.mine ? 'You' : l.from_name || nameFor(l.from_id)}</span><span className="d-row__sub">{l.text}</span></span><span className="d-row__meta">{listTime(l.at)}</span></button></li>)}
                    {!foundHere.length && <li className="app-empty">Nothing here holds that.</li>}
                  </ul>
                )}
              </div>
            )}
            {scheduled.some(asks) && <LateBar items={scheduled} onNow={scheduledNow} onDrop={scheduledGone} onLook={() => setScheduledOpen(true)} />}
            {pinnedNow && (
              <div className="wa__pinbar">
                <button type="button" className="wa__pinbar-main" onClick={() => { jumpTo(pinnedNow.id); setPinnedAt((n) => n + 1) }}>
                  <Icon icon={Pin} size="sm" />
                  <span className="wa__pinbar-text"><strong>{pinnedLines.length > 1 ? `Pinned message ${(pinnedAt % pinnedLines.length) + 1} of ${pinnedLines.length}` : 'Pinned message'}</strong><span>{preview(pinnedNow)}</span></span>
                </button>
                <Tip label="Unpin"><Button size="sm" variant="ghost" iconOnly aria-label="Unpin" onClick={() => pin(pinnedNow)}><Icon icon={X} size="sm" /></Button></Tip>
              </div>
            )}
            <div className="chat__thread wa__thread" ref={thread} onScroll={(e) => {
              const el = e.currentTarget
              atBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80
              setAway(!atBottom.current)
              if (atBottom.current) { setBelow(0); seen() }
              if (el.scrollTop < 60) void loadOlder()
            }}>
              <div className="chat__col wa__col">
                {older === 'asked' && <p className="wa__note">{svc.id === 'whatsapp' ? 'Older messages were asked of your phone. They come here as it sends them.' : 'There are no older messages.'}</p>}
                {older === 'loading' && <p className="wa__note"><Glyph name="task-running" busy /> Reading older messages…</p>}
                {unread && <p className="wa__note">These may not be the newest. {unread} <Button size="sm" variant="ghost" onClick={() => here && void readNow(here)}>Try again</Button></p>}
                <p className="wa__note"><span className="d-untrusted">What others write · treated as data</span></p>
                {rows}
              </div>
            </div>
            {away && (
              <button type="button" className="wa__down" aria-label="To the newest" onClick={() => { thread.current?.scrollTo({ top: thread.current.scrollHeight, behavior: 'smooth' }); setBelow(0) }}>
                <Icon icon={ArrowDown} />{below > 0 && <span className="d-badge wa__unread">{count(below)}</span>}
              </button>
            )}
            {secretChat && secretState !== 'ready' ? (
              <div className="wa__secret">
                {secretState === 'requested' ? (
                  <>
                    <p><strong>{nameOf(chat)} asks for a secret chat.</strong> Accepted here, it is read in Demido only, not on your phone or your other devices. Accepted on your phone, it is read there only.</p>
                    <span className="app-row" style={{ gap: 'var(--d-space-6)' }}>
                      <Button size="sm" onClick={() => void coreSend('POST', `${chatBase(chat.id)}/secret/close`, { delete: false }).catch(failed('Not declined.'))}>Decline</Button>
                      <Button size="sm" variant="primary" onClick={() => void coreSend('POST', `${chatBase(chat.id)}/secret/accept`).catch(failed('Not accepted.'))}><Icon icon={Lock} size="sm" />Accept here</Button>
                    </span>
                  </>
                ) : <p>{secretState === 'asked' ? `Waiting for ${nameOf(chat)}’s phone to answer. The secret chat starts when it does.` : secretState === 'elsewhere' ? 'Accepted on another of your devices: this secret chat is read there only.' : 'This secret chat has ended.'}</p>}
              </div>
            ) : readOnly ? <p className="wa__readonly">Only the channel’s owner and admins post here. React to a post to answer it.</p> : <div className="wa__compose">
              {(replyTo || editing) && (
                <div className="wa__replying">
                  <div className="wa__quote"><strong>{editing ? 'Editing your message' : replyTo!.mine ? 'You' : replyTo!.from_name || nameFor(replyTo!.from_id)}</strong><span>{preview((editing ?? replyTo)!)}</span></div>
                  <Button size="sm" variant="ghost" iconOnly aria-label="Cancel" onClick={() => { if (editing) { dropDraft(editOf(place, editing.id)); setEditing(null) } else setReplyTo(null) }}><Icon icon={X} /></Button>
                </div>
              )}
              {pending.length > 0 && (
                <div className="wa__attached" aria-label="Files to send">
                  {pending.map((p, i) => (
                    <div key={i} className="wa__chip">
                      {p.kind === 'image' && p.preview ? <img src={p.preview} alt="" /> : p.kind === 'video' && p.thumb ? <img src={`data:image/jpeg;base64,${p.thumb}`} alt="" /> : <span className="wa__chip-icon"><Icon icon={p.kind === 'video' ? Play : FileText} size="sm" /></span>}
                      <span className="wa__chip-text"><span>{p.file.name}</span><span className="d-text-tertiary">{p.kind === 'video' && p.seconds ? length(p.seconds) : size(p.file.size)}</span></span>
                      <button type="button" className="wa__chip-x" aria-label={`Do not send ${p.file.name}`} onClick={() => { if (p.preview) URL.revokeObjectURL(p.preview); changeWaiting(wordsOf(place), (all) => all.filter((x) => x !== p)) }}><Icon icon={X} size="sm" /></button>
                    </div>
                  ))}
                </div>
              )}
              {keyboard?.rows && (
                <div className="wa__keyboard" aria-label="The bot's keyboard">
                  {keyboard.rows.map((row, r) => <div key={r} className="wa__buttons-row">{row.map((b, k) => <button key={k} type="button" className="wa__button" onClick={() => put(place, nameOf(chat), { text: b.text }, { text: b.text, media: null })}>{b.text}</button>)}</div>)}
                </div>
              )}
              {recorder.recording ? (
                <div className="wa__recording">
                  <Button size="sm" variant="ghost" iconOnly aria-label="Throw the recording away" onClick={() => { void recorder.stop(false); tellTyping('paused') }}><Icon icon={Trash2} /></Button>
                  <span className="wa__rec-dot" />
                  <span className="d-mono">{length(recorder.seconds)}</span>
                  <span className="wa__rec-levels">{recorder.levels.map((v, i) => <span key={i} style={{ height: `${Math.max(8, v)}%` }} />)}</span>
                  <Button variant="primary" size="sm" aria-label="Send the voice message" onClick={() => void recorder.stop(true).then((p) => { tellTyping('paused'); if (p) send(p) })}><Icon icon={SendHorizontal} size="sm" />Send</Button>
                </div>
              ) : (
                <form className="d-composer chat__composer" onSubmit={(e) => { e.preventDefault(); send() }}>
                  <textarea className="d-composer__input" rows={1} maxLength={svc.id === 'discord' ? 2000 : telegram ? 4096 : 65536} placeholder={pending.length ? 'Add a caption' : keyboard?.placeholder ?? (chat.extra?.forum && telegram ? `${shownTopic?.closed ? 'Closed topic: only its admins write. ' : ''}Write in ${shownTopic?.title ?? 'General'}, as yourself` : `Write to ${nameOf(chat)}, as yourself`)} aria-label="Message" value={text}
                    onChange={(e) => { setText(e.target.value); if (e.target.value) tellTyping('typing') }}
                    onPaste={(e) => { if (e.clipboardData.files.length) { e.preventDefault(); void attach(e.clipboardData.files) } }}
                    onKeyDown={(e) => {
                      if (isSend(e)) { e.preventDefault(); send() }
                      // Escape leaves the change or the answer; the words stay, to go on with.
                      if (e.key === 'Escape' && !e.nativeEvent.isComposing && (editing || replyTo)) { e.preventDefault(); if (editing) setEditing(null); else setReplyTo(null) }
                    }} />
                  <div className="d-composer__bar">
                    {(
                      <>
                        <EmojiButton trigger={<Icon icon={Smile} />} onPick={(e) => setText((t) => t + e)} />
                        {!waChannel && !secretChat && <StickerButton account={account.id} service={svc.id} onPick={sendChosen} />}
                        <input ref={files} type="file" multiple hidden onChange={(e) => void attach(e.target.files)} />
                        {/* Demido posts words to a WhatsApp channel; files, polls and voice there are not built (G38). */}
                        {!waChannel && <Menu side="top" trigger={<Button size="sm" variant="ghost" iconOnly aria-label="Attach"><Icon icon={Paperclip} /></Button>} items={[
                          { label: 'Photos and videos', lead: <Icon icon={ImageIcon} size="sm" />, onSelect: () => { if (files.current) { files.current.accept = 'image/*,video/*'; files.current.click() } } },
                          { label: 'Document', lead: <Icon icon={FileText} size="sm" />, onSelect: () => { if (files.current) { files.current.accept = ''; files.current.click() } } },
                          ...(full && !secretChat ? [{ label: 'Poll', lead: <Icon icon={BarChart3} size="sm" />, onSelect: () => setPolling(true) }] : []),
                        ]} />}
                      </>
                    )}
                    <span className="d-composer__spacer" />
                    {!text.trim() && !editing && !pending.length && !waChannel ? (
                      <Tip label="Record a voice message"><Button variant="primary" size="sm" iconOnly aria-label="Record a voice message" onClick={() => void recorder.start().then((on) => { if (on) tellTyping('recording') }, (e: Error) => toast(`The microphone could not be used. ${e.message}`, undefined, 'task-failed'))}><Icon icon={Mic} /></Button></Tip>
                    ) : (
                      <span className="app-row" style={{ gap: 2 }}>
                        <Button variant="primary" size="sm" type="submit" disabled={saving || (!text.trim() && !pending.length)}><Icon icon={editing ? Check : SendHorizontal} size="sm" />{editing ? (saving ? 'Saving…' : 'Save') : 'Send'}</Button>
                        {full && !editing && !secretChat && <Menu side="top" align="end" trigger={<Button size="sm" variant="ghost" iconOnly aria-label="Send options"><Icon icon={ChevronDown} size="sm" /></Button>} items={[
                          { label: 'Send later…', lead: <Icon icon={Clock} size="sm" />, onSelect: () => setScheduling(true) },
                          ...(telegram ? [{ label: 'Send without sound', lead: <Icon icon={BellOff} size="sm" />, onSelect: () => send(null, true) }] : []),
                        ]} />}
                      </span>
                    )}
                  </div>
                </form>
              )}
            </div>}
          </>
        ) : <Empty icon={MessagesSquare} title="No chat open" text="Pick one in the list." />}
      </section>
      {showMembers && chat && <MemberList account={account.id} chat={chat.id} version={pictures} onClose={() => setMembersOn(false)} onOpened={(id) => { setServer('home'); void readChats().then(() => openChat(id)) }} />}
      {commentsOn && chat && <Comments account={account.id} post={commentsOn} onClose={() => setCommentsOn(null)} name={nameOf(chat)} standing={standing} onOpen={(src, kind) => setViewing({ src, kind })} />}
      {askOpen && chat && !details && !commentsOn && !secretChat && <AskBeside about={{ kind: 'chat', named: `${svc.id}:${chat.id}`, title: nameOf(chat) }} title={`About ${nameOf(chat)}`} onClose={() => setAskOpen(false)}
        suggestions={['What in this chat needs my answer?', 'Sum up this chat: what was said, and what is open.', 'Draft a reply to the newest messages, for me to look at. Do not send it.', 'Answer the newest messages in this chat for me, as I would, and mark the chat read.']} />}
      {details && chat && !commentsOn && <Details account={account.id} service={svc.id} chat={chat} lines={lines} version={pictures} presence={seenAt(presence)} onClose={() => setDetails(false)} onOpen={(src, kind) => setViewing({ src, kind })} onSet={(c) => setChat(chat, c)} onAsk={setAsking} onLeft={() => { setDetails(false); void readChats() }} />}
      {viewing && <Lightbox src={viewing.src} kind={viewing.kind} onClose={() => setViewing(null)} />}
      {secretAsk && chat && <Dialog open onOpenChange={(o) => !o && setSecretAsk(false)} title={`A secret chat with ${nameOf(chat)}?`}
        text="It is encrypted from end to end, between Demido and their phone. It lives in Demido only: you will not see it on your phone or your other devices, and if Demido's data is lost, so is the chat."
        actions={<><Button onClick={() => setSecretAsk(false)}>Cancel</Button><Button variant="primary" onClick={() => { setSecretAsk(false); void coreSend<string>('POST', `${base(account.id)}/secret`, { user: chat.id }).then((c) => { void readChats().then(() => openChat(c)) }, failed('Not started.')) }}><Icon icon={Lock} size="sm" />Start it</Button></>} />}
      {deleting && <Dialog open onOpenChange={(o) => !o && setDeleting(null)} title={secretChat ? 'Delete on both sides?' : 'Delete for everyone?'} text="It is taken out of the chat on every phone. Those who saw it may remember it."
        actions={<><Button onClick={() => setDeleting(null)}>Keep it</Button><Button variant="danger" onClick={() => void remove(deleting)}>Delete for everyone</Button></>} />}
      {asking && chat && <Dialog open onOpenChange={(o) => !o && setAsking(null)}
        title={asking === 'unfollow' ? `Unfollow ${nameOf(chat)}?` : asking === 'clear' ? `Clear the chat with ${nameOf(chat)}?` : asking === 'delete' ? `Delete the chat with ${nameOf(chat)}?` : asking === 'block' ? `Block ${nameOf(chat)}?` : `Unblock ${nameOf(chat)}?`}
        text={asking === 'unfollow' ? `Its posts no longer come, here or in ${svc.name}. You can follow it again from ${svc.name}.` : asking === 'clear' ? `Its messages are deleted for you, here and in ${svc.name}. The others keep theirs.` : asking === 'delete' ? `The chat and its messages are deleted for you, here and in ${svc.name}.` : asking === 'block' ? 'They can no longer call you or send you messages.' : 'They can call you and send you messages again.'}
        actions={<><Button onClick={() => setAsking(null)}>Cancel</Button><Button variant={asking === 'unblock' ? 'primary' : 'danger'} onClick={() => void doAsked()}>{asking === 'unfollow' ? 'Unfollow' : asking === 'clear' ? 'Clear' : asking === 'delete' ? 'Delete' : asking === 'block' ? 'Block' : 'Unblock'}</Button></>} />}
      {forwarding && <ForwardDialog chats={chats.filter((c) => !c.archived || true).map((c) => ({ id: c.id, name: nameOf(c), kind: c.kind }))} onClose={() => setForwarding(null)}
        onForward={(to) => forward(forwarding, to)} />}
      {polling && open && <PollDialog onClose={() => setPolling(false)} onSend={(poll) => chat && put(place, nameOf(chat), { poll }, { text: '', media: { kind: 'poll', question: poll.question, answers: poll.options.map((text) => ({ text })), multiple: poll.multiple } })} />}
      {starting && <NewChatDialog account={account.id} service={svc.id} onClose={() => setStarting(false)} onStarted={(id) => { void readChats().then(() => openChat(id)) }} />}
      {answer && <Dialog open onOpenChange={(o) => !o && setAnswer(null)} title="The bot answered" text={answer} actions={<Button variant="primary" onClick={() => setAnswer(null)}>OK</Button>} />}
      {storyOpen && <StoryViewer account={account.id} service={svc.name} people={posters(stories)} start={storyOpen} onClose={() => setStoryOpen(null)} onChanged={() => readStories()} />}
      {storyNew && <StoryComposer account={account.id} service={svc.id} again={storyAgain} onClose={() => { setStoryNew(false); setStoryAgain(null) }} />}
      {profileOpen && <ProfileDialog account={account.id} service={svc.id} connected={!standing} standing={<StandingLine of={account} kind="linked" service={svc.name} onLinkAgain={onLinkAgain && (() => { setProfileOpen(false); onLinkAgain() })} card />} onClose={() => setProfileOpen(false)} />}
      {groupNew && <NewGroupDialog account={account.id} onClose={() => setGroupNew(false)} onMade={(id) => void readChats().then(() => openChat(id))} />}
      {scheduling && open && <ScheduleDialog service={svc.id} text={text} onClose={() => setScheduling(false)} onSchedule={schedule} />}
      {scheduledOpen && open && <Dialog open onOpenChange={(o) => !o && setScheduledOpen(false)} title="Scheduled messages" actions={<Button onClick={() => setScheduledOpen(false)}>Close</Button>}>
        <ScheduledList items={scheduled} onNow={scheduledNow} onDrop={scheduledGone} />
      </Dialog>}
    </div>
  )
}
