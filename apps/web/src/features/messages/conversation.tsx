/* A chat app's chats and conversations, for real (DECISIONS G21, G24, G30): what WhatsApp's, Telegram's and Discord's own
   apps show, kept by the core and fetched through it.

   The columns: at the left the chats (list.tsx) with their search, filters and the app's places, or first Telegram's folders
   and Discord's servers as places of their own and the chats of one beside them; then what is open (thread.tsx, its box in
   composer.tsx); then more about it (about-chat.tsx, members.tsx, comments.tsx, or the ask panel).

   This file holds what is read and what is done: opening and reading a chat, its older and missing messages, sending,
   answering, reacting, forwarding, pinning, deleting, scheduling. What others write is shown as data, and links in it open
   in the person's own browser. */
import { useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type MouseEvent, type ReactNode } from 'react'
import {
  Archive, AtSign, ArrowLeft, Ban, BellOff, Bot, CalendarDays, CheckCheck, ChevronsUpDown, CircleDashed, Clock, EllipsisVertical, Folder as FolderIcon, Heart, Info as InfoIcon, Link2, ListChecks, Lock, LogOut, Megaphone, MessageCircle, MessageSquareText,
  MessagesSquare, Phone, RefreshCw, Search, SquarePen, Star, Timer, Trash2, UserCog, UserMinus, UserRound, UsersRound, Video,
} from 'lucide-react'
import { coreGet, coreSend, CoreProblem, onCoreEvent } from '@/data/core'
import { draftOf, dropDraft, setDraft } from '@/data/drafts'
import { change, known, readNow, refresh, useRead } from '@/data/read'
import { useInFront } from '@/data/about'
import { AskBeside } from '@/features/sessions/ask-beside'
import { toast } from '@/data/toasts'
import { Button, cx, Dialog, Empty, Icon, Menu, Skeleton, Tip, useAttended, useOwnDocument, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { clock, moment, shortCount } from '@/ui/format'
import { Face, Find, Group, List, Place as PlaceRow, Some } from '@/ui/list'
import { type Beside, Main, Mid, Screen, Side, useScreen } from '@/ui/screen'
import { AboutChat, type Ask } from './about-chat'
import { ProfileDialog } from './account'
import { before, changeWaiting, editOf, facts, inChat as inChatOf, keyFor, keyUsed, linesKey as linesKeyOf, listKey as listKeyOf, NO_FILES, picksOf, replyOf, storiesKey as storiesKeyOf, takeOut, upload, useWaiting, wordsOf, written, type Place } from './box'
import { startCall } from './calls'
import { fileUrl, thumbCame } from './carried'
import { showSeen, type Seen } from '@/desktop/viewers'
import { OwnWindow } from '@/desktop/views'
import { HoldContext } from '@/data/holds'
import { base, brief, carries, filesOf, inFolder, isAfter, isFollowed, isOwn, lasting, memberName, nameOf, seenAt, TIMERS, type BotButton, type Chat, type ChatChange, type Folder, type Line, type Presence, type Topic } from './chat'
import { Comments } from './comments'
import { Composer } from './composer'
import { bundled, prepare, type Pending } from './files'
import { FindHere } from './find-here'
import { NewPostDialog, Posts } from './forum'
import { around, below as under, filled, type GapState } from './gaps'
import { JoinDialog, NewGroupDialog } from './groups'
import { moved, stand, type Stood } from './hold'
import { leadsTo } from './leads'
import { asks, LateBar, ScheduledList, useLate, type Scheduled } from './later'
import type { LinkedAccount } from './linked'
import { ChatRow, channelSign, LineRow } from './list'
import { NO_PICKS, wire } from './marks'
import { MemberList } from './members'
import { chatEntries, lineEntries, serverEntries, type LineDoes } from './menus'
import { mutedNow, muteEntry } from './mute'
import { changedHere, linesNow } from './older'
import { apart, lookedAt, sendOut, useUnsent, type Unsent } from './outbox'
import { emojiFor, OwnEmojiContext } from './own-emoji'
import { ChatFace, Picture } from './picture'
import { ContactDialog, DayDialog, ForwardDialog, NewChatDialog, PollDialog, ScheduleDialog } from './pickers'
import { ReadersDialog } from './readers'
import { useRecorder } from './recorder'
import { FriendList, useFriends } from './friends'
import { Channels, FRIENDS, HOME, serverOf, ServerPlaces, useServers, type Server } from './servers'
import type { Service } from './services'
import { StandingLine, StandingMark, standingOf } from './standing'
import { faveSticker, type Chosen as ChosenSticker } from './stickers'
import { posters, StoryComposer, StoryList, StoryViewer, type Story } from './stories'
import { Chosen, Pinned, Shut, Topics } from './strips'
import { Note, Thread, useKept, useSteady } from './thread'
import { UnsentStory } from './unsent'
import { findPath, type FoundPage } from './whole'
import { plainWords, WordsLeadContext, type WordsLead } from './words'
import './thread.css'

export type { Media } from './carried'
export type { Chat, Line } from './chat'

const NO_CHATS: Chat[] = []
/** What is asked before something is done to a whole chat, and what is said once it is. */
const ASKED: Record<Ask, { title: (name: string) => string; text: (service: string) => string; does: string; done: (name: string) => string }> = {
  clear: { title: (n) => `Clear the chat with ${n}?`, text: (s) => `Its messages are deleted for you, here and in ${s}. The others keep theirs.`, does: 'Clear', done: () => 'The chat is cleared.' },
  delete: { title: (n) => `Delete the chat with ${n}?`, text: (s) => `The chat and its messages are deleted for you, here and in ${s}.`, does: 'Delete', done: () => 'The chat is deleted.' },
  block: { title: (n) => `Block ${n}?`, text: () => 'They can no longer call you or send you messages.', does: 'Block', done: (n) => `${n} is blocked.` },
  unblock: { title: (n) => `Unblock ${n}?`, text: () => 'They can call you and send you messages again.', does: 'Unblock', done: (n) => `${n} is unblocked.` },
  unfollow: { title: (n) => `Unfollow ${n}?`, text: (s) => `Its posts no longer come, here or in ${s}. You can follow it again from ${s}.`, does: 'Unfollow', done: (n) => `You no longer follow ${n}.` },
  leave: { title: (n) => `Leave ${n}?`, text: () => 'You no longer get its messages; the others are told you left.', does: 'Leave', done: (n) => `You left ${n}.` },
}
/** How many messages the core gives at a time. */
const PAGE = 50
/** How long a jump to a message near by takes at most, as browsers glide. */
const GLIDE_MS = 800
const NO_LINES: Line[] = []
const NO_FOLDERS: Folder[] = []
const NO_TOPICS: Topic[] = []
const NO_STORIES: Story[] = []
const NO_SCHEDULED: Scheduled[] = []
const NO_UNSENT: Unsent[] = []

/** Older than this, a message can no longer be changed, as each service has it. */
const EDITABLE: Record<Service['id'], number> = { whatsapp: 15 * 60_000, telegram: 48 * 3600_000, discord: Infinity }
const secretChatOf = (c: Chat | null) => c?.kind === 'secret'
/** Opens the address of a bot's button. It is the bot's own choice, so only the web: another kind could start a program. */
const openWeb = (url: string) => {
  if (/^https?:\/\//i.test(url)) window.open(url, '_blank', 'noopener,noreferrer')
  else toast('This button does not lead to a web page, so Demido did not open it. Use it in the app itself.')
}

type View = 'chats' | 'archived' | 'starred' | 'stories'
type Panel = 'about' | 'members' | 'comments' | 'ask'
const PANELS: Record<Panel, string> = { about: 'Details', members: 'Members', comments: 'Comments', ask: 'Ask Demido' }

/** A page of the app beside its chats: its bots, or linking another account. */
export interface AppPage { name: 'bots' | 'link'; title: string; actions?: ReactNode; content: ReactNode }

/** What another part of Demido asked for: a chat, a message in it (and when it was said), or words to look for. */
export interface Told { account: string | null; chat: string | null; message: string | null; said?: number; q: string | null }

/** The chats and the open one, as the service lays them out. `accounts`: all those of the service, where there are
    several. `onLinkAgain`: for an account whose link the service ended. `onLinkMore`: to link another one beside it. */
export function Chats({ account, accounts, svc, told = null, onTold, page = null, onPage, bots, onRemove, onAccount, onLinkAgain, onLinkMore }: {
  account: LinkedAccount
  accounts?: LinkedAccount[]
  svc: Service
  told?: Told | null
  /** It was done, and is not to be done again. */
  onTold?: () => void
  page?: AppPage | null
  onPage?: (name: AppPage['name'] | null) => void
  /** How the service's bots stand, on their place. */
  bots?: ReactNode
  onRemove: () => void
  onAccount?: (id: string) => void
  onLinkAgain?: () => void
  onLinkMore?: () => void
}) {
  // WhatsApp and Telegram do everything here; Discord (G36) carries files and voice, replies, reactions, edits,
  // deletions, pins, typing, older messages, forwarding and polls too, but has no stories, stars, scheduling, chat folders or
  // profile settings here.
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
  const { data: readList, error: listProblem, again: readListAgain } = useRead<Chat[]>(listKey, () => coreGet<Chat[]>(`${base(account.id)}/chats`))
  const chats = useKept(readList ?? NO_CHATS, (c) => c.id)
  const chat = chats.find((c) => c.id === open) ?? null
  // A Discord forum has no messages of its own: its posts have (G64).
  const forum = chat?.kind === 'forum'
  const here = open && !forum ? linesKey(open, topic) : null
  const hereNow = useRef(here)
  hereNow.current = here
  const openNow = useRef(open)
  openNow.current = open
  // The older ones already shown stay above the newest 200, and are kept right too.
  const { data: read, error: unread } = useRead<Line[]>(here, () => linesNow(here!, (more) => coreGet<Line[]>(linesPath(open!, topic, more))))
  const lines = useKept(read ?? NO_LINES, (l) => l.id)
  const place: Place = { account: account.id, chat: open ?? '', topic }
  const [q, setQ] = useState('')
  const [found, setFound] = useState<Line[] | null>(null)
  /** The words a whole Discord server was searched for. */
  const [deep, setDeep] = useState<string | null>(null)
  const [view, setView] = useState<View>('chats')
  const [filter, setFilter] = useState('all')
  const [folderId, setFolder] = useState<number | null>(null)
  const folders = useRead<Folder[]>(telegram ? `${all}folders` : null, () => coreGet<Folder[]>(`${base(account.id)}/folders`)).data ?? NO_FOLDERS
  const [starred, setStarred] = useState<Line[] | null>(null)
  /** The starred ones of one chat alone. */
  const [starredIn, setStarredIn] = useState<string | null>(null)
  const servers = useServers(account.id, discord, chats)
  const [serverAt, setServer] = useState<string>(HOME)
  const inServer = servers.find((s) => s.id === serverAt)
  // One the person left is not there any more.
  const server = inServer || serverAt === FRIENDS ? serverAt : HOME
  const inFriends = discord && server === FRIENDS
  const { friends, why: friendsWhy } = useFriends(account.id, discord)
  const blockedPeople = useMemo(() => new Set((friends ?? []).filter((f) => f.state === 'blocked').map((f) => f.id)), [friends])
  // A message of the person's being changed: its words are apart from what is being written, which waits under them.
  const [edited, setEditing] = useState<Line | null>(null)
  const editing = edited && edited.chat === open ? edited : null
  // What is on its way or did not go, of this account; and of this chat, what is not one of its lines yet.
  const outbox = useUnsent()
  const unsent = useMemo(() => { const own = Object.values(outbox).filter((i) => i.account === account.id).sort((a, b) => a.at - b.at); return own.length ? own : NO_UNSENT }, [outbox, account.id])
  const unsentHere = useMemo(() => (open ? unsent.filter((i) => i.what === 'message' && i.chat === open && (!topic || i.topic === topic)) : NO_UNSENT), [unsent, open, topic])
  const onTheirWay = useMemo(() => apart(unsentHere, lines), [unsentHere, lines])
  const standing = standingOf(account)
  const [saving, setSaving] = useState(false)
  const inWindow = useContext(HoldContext)
  // What stands beside the chat: its details, a server's members, a post's comments (G39), or the ask panel (I26).
  const [asked, setPanel] = useState<Panel | null>(null)
  const beside = useRef<Beside>(null)
  const [commentsOn, setCommentsOn] = useState<Line | null>(null)
  const commentsNow = useRef<string | undefined>(undefined)
  commentsNow.current = commentsOn?.id
  const panel: Panel = commentsOn ? 'comments' : asked ?? (discord && chat?.place ? 'members' : 'about')
  // A Telegram forum's topics (G39).
  const topicsKey = open && telegram && chat?.extra?.forum ? `${inChat(open)}topics` : null
  const topics = useRead<Topic[]>(topicsKey, () => coreGet<Topic[]>(`${chatBase(open!)}/topics`)).data ?? NO_TOPICS
  const [secretAsk, setSecretAsk] = useState(false)
  const [typing, setTyping] = useState<Record<string, { state: string; who: string; until: number }>>({})
  const [pictures, setPictures] = useState(0)
  const [olderIn, setOlderIn] = useState<Record<string, 'loading' | 'asked'>>({})
  const older = (here && olderIn[here]) || 'idle'
  /** Where nothing older came, by the first message there and when: every small scroll at the top would ask once more. */
  const noOlder = useRef<Record<string, { first: string; at: number }>>({})
  /** How the asking for a gap's messages stands, by the place and the message before it. */
  const [gaps, setGaps] = useState<Record<string, GapState>>({})
  const [deleting, setDeleting] = useState<Line[] | null>(null)
  const [forwarding, setForwarding] = useState<Line[] | null>(null)
  /** Several messages are being chosen. */
  const [picked, setPicked] = useState<Map<string, Line> | null>(null)
  const lastPicked = useRef<string | null>(null)
  const [polling, setPolling] = useState(false)
  const [carding, setCarding] = useState(false)
  const [starting, setStarting] = useState(false)
  const [asking, setAsking] = useState<Ask | null>(null)
  const presence = useRead<Presence | null>(open && chat?.kind === 'direct' ? `${inChat(open)}presence` : null, () => coreGet<Presence | null>(`${base(account.id)}/presence/${encodeURIComponent(open!)}`)).data ?? null
  // Telegram is asked for its pinned messages. The others' come with the messages, and those older than what is shown
  // are asked for.
  const askedPinned = useRead<Line[]>(open ? `${inChat(open)}pinned` : null, () => coreGet<Line[]>(`${chatBase(open!)}/pinned`)).data ?? NO_LINES
  const pinnedLines = useMemo(() => (telegram || !lines.length ? askedPinned : [...lines.filter((l) => l.pinned && !l.deleted).sort((a, b) => b.at - a.at), ...askedPinned.filter((l) => l.at < lines[0]!.at)]), [telegram, lines, askedPinned])
  const [pinnedAt, setPinnedAt] = useState(0)
  const [marker, setMarker] = useState<{ in: string; id: string; n: number; more?: boolean } | null>(null)
  const unreadFrom = useMemo(() => (marker && marker.in === here ? marker : null), [marker, here])
  const [below, setBelow] = useState(0)
  const [away, setAway] = useState(false)
  const [finding, setFinding] = useState(false)
  /** The unread messages that name the person, by their ids, until they are seen. */
  const [named, setNamed] = useState<{ in: string; ids: string[] } | null>(null)
  const [readers, setReaders] = useState<Line | null>(null)
  const [dayAsked, setDayAsked] = useState(false)
  const [posting_, setPosting] = useState<{ thread: boolean; on?: Line } | null>(null)
  const [threadsOpen, setThreadsOpen] = useState(false)
  /** Joining a group by a link: one that is still to be written, or the one that was pressed. */
  const [joining, setJoining] = useState<{ link?: string } | null>(null)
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
  const lastTyping = useRef(0)
  const recorder = useRecorder()
  // A message to bring into view once its chat is read: a search's, or a starred one.
  const [going, setGoing] = useState<{ chat: string; id: string; asked?: boolean } | null>(null)
  /** How often a message's small picture came anew, by the message. */
  const [thumbs, setThumbs] = useState<Record<string, number>>({})
  const [dropping, setDropping] = useState(false)

  const readChats = () => readNow(listKey)
  // A mute that ends: what is said of the chat is drawn again then.
  const [, setEnded] = useState(0)
  const ends = chats.reduce((n, c) => (c.muted_until > Date.now() ? Math.min(n, c.muted_until) : n), Infinity)
  useEffect(() => {
    if (!Number.isFinite(ends)) return
    const t = window.setTimeout(() => setEnded((n) => n + 1), Math.min(ends - Date.now() + 500, 2 ** 31 - 1))
    return () => window.clearTimeout(t)
  }, [ends])
  /** Reads a chat's messages again; `of`: the ones something was done to, which may be older than the newest. */
  const readLines = (chat: string, of: Line[] = []) => {
    for (const l of of) changedHere(`${inChat(chat)}lines/`, { changed: l.id })
    refresh(`${inChat(chat)}lines/`)
  }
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
  /** The place that was opened, or that something came to, and that was not read yet. */
  const came = useRef<string | null>(null)
  const seen = () => {
    if (!open || !came.current || came.current !== hereNow.current || !attendedNow.current || !atBottom.current) return
    came.current = null
    markRead(open, topic)
  }

  // A chat, or a topic of one, is opened: at its newest, asked of the service itself, and marked read once it is seen.
  useEffect(() => {
    if (!open || !here) return
    const c = chats.find((x) => x.id === open)
    const waiting = topic ? 0 : c?.unread ?? 0, readTo = topic ? null : c?.read_to
    setBelow(0); setMarker(null); setNamed(null)
    back.current = []
    atBottom.current = true
    void askNewest(open, topic).then(() => {
      // The unread marker: before the first message of others after the one up to which it was read. Where the service
      // gives only how many are unread, before as many of the newest.
      if (!waiting) return
      const all = known<Line[]>(here) ?? [], theirs = all.filter((l) => !l.mine && !l.extra?.service)
      const fresh = readTo ? theirs.filter((l) => isAfter(l.id, readTo)) : theirs.slice(-waiting)
      // None loaded was read yet: there may be more new ones before them.
      const more = !!readTo && all.length >= PAGE && isAfter(all[0]!.id, readTo)
      if (fresh.length && hereNow.current === here) setMarker({ in: here, id: fresh[0]!.id, n: readTo ? fresh.length : waiting, more })
      const naming = fresh.filter((l) => steady.forMe(l)).map((l) => l.id)
      if (naming.length && hereNow.current === here) setNamed({ in: here, ids: naming })
    })
    came.current = here
    seen()
    return onCoreEvent('linked.message', (e) => {
      if (e.subject !== account.id || e.data.chat !== open) return
      changedHere(`${inChat(open)}lines/`, e.data)
      readLines(open)
      if (e.data.mine || e.data.changed || e.data.receipt) return
      if (!atBottom.current) setBelow((n) => n + 1)
      came.current = here
      seen()
    })
  }, [here])
  useEffect(seen, [attended])
  // So too the person's own mark that it is unread.
  const unmarked = useRef<string | null>(null)
  useEffect(() => {
    if (!open) { unmarked.current = null; return }
    if (!attended || unmarked.current === open) return
    unmarked.current = open
    if (chats.find((x) => x.id === open)?.marked) void coreSend('PATCH', chatBase(open), { marked: false }).catch(() => {})
  }, [open, attended])

  useEffect(() => {
    if (!open) return
    setEditing(null); setFinding(false); setPinnedAt(0); setCommentsOn(null); setPicked(null); setAway(false)
    const offs = [
      onCoreEvent('linked.presence', (e) => { if (e.subject === account.id && e.data.who === open) change<Presence>(`${inChat(open)}presence`, () => e.data as unknown as Presence) }),
      onCoreEvent('linked.scheduled', (e) => { if (e.subject === account.id && e.data.chat === open) readScheduled(open) }),
      onCoreEvent('linked.thumb', (e) => {
        if (e.subject !== account.id) return
        const id = String(e.data.id)
        thumbCame(account.id, String(e.data.chat), id)
        if (e.data.chat === open) setThumbs((t) => ({ ...t, [id]: (t[id] ?? 0) + 1 }))
      }),
    ]
    return () => offs.forEach((o) => o())
  }, [open])

  // What does not go is said beside it here, and in a notice when this chat is not before the person.
  useEffect(() => lookedAt({ account: account.id, at: (i) => attendedNow.current && i.chat === openNow.current && (i.what === 'message' || commentsNow.current === i.post), go: (id) => openChat(id) }), [account.id])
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

  /** Whether the person is on their way down, and where they were last: what is missing between two messages comes from the
      end they come from. */
  const down = useRef(false)
  const lastTop = useRef(0)
  /** The messages the person jumped away from: the way down leads back to them first. */
  const back = useRef<string[]>([])
  /** The heights last seen to: a view is pulled up by itself only where there is less to scroll than before. */
  const room = useRef<{ clientHeight: number; scrollHeight: number } | null>(null)
  const wentUp = (el: HTMLElement) => Boolean(room.current) && el.scrollTop < lastTop.current - 2 && el.scrollHeight - el.clientHeight >= room.current!.scrollHeight - room.current!.clientHeight
  /** Where the messages stood when they were last looked at; and where a jump is gliding to (`null`: the newest). */
  const stood = useRef<Stood>(new Map())
  const gliding = useRef<{ to: HTMLElement | null; until: number } | null>(null)
  /** The first message in view stays where it is, whatever comes in above it. At the newest, the newest is what stays;
      but the chat may change before the browser says that the person went up. */
  const hold = () => {
    const el = thread.current
    if (!el) return
    if (atBottom.current && wentUp(el)) { atBottom.current = false; down.current = false }
    const by = atBottom.current ? 0 : moved(el, stood.current)
    if (by) {
      // The browser glides to where the message was: straight to it then.
      const glide = gliding.current && performance.now() < gliding.current.until ? gliding.current : null
      if (!glide) el.scrollTop += by
      else if (glide.to) glide.to.scrollIntoView({ block: 'center' })
      else el.scrollTop = el.scrollHeight
    }
    stood.current = stand(el)
    lastTop.current = el.scrollTop
  }
  useLayoutEffect(hold, [lines, here])
  // So too when the room for it changes (a bar comes above it, the window is made smaller), or a picture comes in it.
  useEffect(() => {
    const el = thread.current, Watch = doc.defaultView?.ResizeObserver
    if (!el || !Watch) return
    const watch = new Watch(() => {
      hold()
      if (atBottom.current) { el.scrollTop = el.scrollHeight; lastTop.current = el.scrollTop }
      room.current = { clientHeight: el.clientHeight, scrollHeight: el.scrollHeight }
    })
    watch.observe(el)
    if (el.firstElementChild) watch.observe(el.firstElementChild)
    return () => { watch.disconnect(); room.current = null }
  }, [here, doc])
  // Kept at the newest, unless the person scrolled up to read. What is said under a message that did not go counts too.
  const tail = onTheirWay.map((i) => `${i.key}${i.state}`).join()
  useEffect(() => { if (atBottom.current) thread.current?.scrollTo({ top: thread.current.scrollHeight }) }, [lines.length, here, tail])

  // A chat with new messages opens at the first of them, as the services' apps do, when they do not all fit.
  useEffect(() => {
    const el = thread.current, line = marker && marker.in === here ? el?.querySelector('.wa__unread-sep') : null
    if (el && line && line.getBoundingClientRect().top < el.getBoundingClientRect().top) el.scrollTop += line.getBoundingClientRect().top - el.getBoundingClientRect().top - 24
  }, [marker])

  useEffect(() => {
    setDeep(null)
    if (!q.trim()) { setFound(null); return }
    let alive = true
    const t = window.setTimeout(() => void coreGet<Line[]>(`${base(account.id)}/search?q=${encodeURIComponent(q.trim())}`).then((l) => { if (alive) setFound(l) }, () => { if (alive) setFound([]) }), 300)
    return () => { alive = false; window.clearTimeout(t) }
  }, [q])
  useEffect(() => {
    if (!going || going.chat !== open || !read) return
    setGoing(null)
    void jumpTo(going.id, going.asked)
  }, [going, open, read])

  /** A message's row; for a photo of several sent together, theirs. */
  const rowOf = (id: string) => thread.current?.querySelector<HTMLElement>(`#${CSS.escape(`m-${id}`)}`) ?? thread.current?.querySelector<HTMLElement>(`[data-with~="${CSS.escape(id)}"]`)
  /** Brings a message into view, however old it is: one that is not shown is asked for with those around it (G67). */
  const jumpTo = async (id: string, asked = false) => {
    const el = rowOf(id)
    if (el) {
      const far = Math.abs(el.getBoundingClientRect().top - thread.current!.getBoundingClientRect().top) > 3 * thread.current!.clientHeight
      const glides = !far && !doc.defaultView?.matchMedia?.('(prefers-reduced-motion: reduce)').matches
      gliding.current = glides ? { to: el, until: performance.now() + GLIDE_MS } : null
      el.scrollIntoView({ block: 'center', behavior: glides ? 'smooth' : 'auto' })
      el.classList.add('wa__row--found')
      window.setTimeout(() => el.classList.remove('wa__row--found'), 1600)
      return
    }
    if (!open || !here) return
    if (asked) { toast('This message cannot be shown here.'); return }
    try {
      const got = await coreGet<Line[]>(linesPath(open, topic, { around: id }))
      if (hereNow.current === here) bring(got, id)
    } catch (e) { if (hereNow.current === here) toast((e as Error).message, undefined, 'task-failed') }
  }
  /** Puts a part of the chat among what is shown, and goes to one of its messages. */
  const bring = (got: Line[], id: string) => {
    if (!open || !here) return
    atBottom.current = false
    down.current = true
    change<Line[]>(here, (was) => was && around(was, got))
    setGoing({ chat: open, id, asked: true })
  }
  /** To the first message of a day, or the next one after it. */
  const toDay = async (at: number) => {
    if (!open || !here) return
    const got = await coreGet<Line[]>(linesPath(open, topic, { from: String(at) }))
    const first = got.find((l) => l.at >= at) ?? got.at(-1)
    if (first && hereNow.current === here) bring(got, first.id)
  }
  /** The messages that name the person and are in view are seen: the button that leads to them counts them no more. */
  const lookNamed = () => {
    if (!named || named.in !== here || !named.ids.length || !thread.current) return
    const { top, bottom } = thread.current.getBoundingClientRect()
    // A window that is put away shows nothing.
    if (bottom <= top) return
    const left = named.ids.filter((id) => { const at = rowOf(id)?.getBoundingClientRect(); return !at || at.bottom < top || at.top > bottom })
    if (left.length < named.ids.length) setNamed({ in: named.in, ids: left })
  }
  // What is in view from the beginning is seen without scrolling.
  useEffect(() => {
    if (!named?.ids.length) return
    const frame = requestAnimationFrame(lookNamed)
    return () => cancelAnimationFrame(frame)
  }, [named, lines])
  // One that comes while the person reads further up is counted too.
  const newestAt = useRef<{ in: string; at: number } | null>(null)
  useEffect(() => {
    if (!here || !lines.length) return
    const was = newestAt.current
    newestAt.current = { in: here, at: lines.at(-1)!.at }
    if (was?.in !== here || atBottom.current) return
    const more = lines.filter((l) => l.at > was.at && steady.forMe(l)).map((l) => l.id)
    if (more.length) setNamed((n) => ({ in: here, ids: [...(n?.in === here ? n.ids : []), ...more] }))
  }, [lines])
  /** From an answer to what it answers: the way back is kept. */
  const jumpFrom = (id: string, from?: string) => { if (from) back.current.push(from); void jumpTo(id) }

  /** A forum's topic shown alone, read as Telegram's apps read one; or all of them again (`null`). */
  const chooseTopic = (t: string | null) => {
    if (!open || t === topic) return
    setChosen({ chat: open, topic: t })
    if (t && topicsKey) change<Topic[]>(topicsKey, (all) => all?.map((x) => (x.id === t ? { ...x, unread: 0 } : x)))
  }
  const topicOf = (l: Line) => (telegram && chat?.extra?.forum && !topic ? topics.find((t) => t.id === (l.extra?.topic ?? '1'))?.title : undefined)
  const shownTopic = topics.find((t) => t.id === topic)

  const loadOlder = async () => {
    if (!open || !here || older === 'loading' || !lines.length) return
    const none = noOlder.current[here]
    if (none?.first === lines[0]!.id && Date.now() - none.at < 60_000) return
    const say = (state: 'loading' | 'asked' | null) => setOlderIn((all) => { const { [here]: _, ...rest } = all; return state ? { ...rest, [here]: state } : rest })
    say('loading')
    try {
      const got = await coreGet<Line[]>(linesPath(open, topic, { before: String(lines[0]!.at) }))
      if (!got.length) { noOlder.current[here] = { first: lines[0]!.id, at: Date.now() }; say('asked'); return }
      change<Line[]>(here, (was) => { const had = new Set(was?.map((x) => x.id)); return was && [...got.filter((g) => !had.has(g.id)), ...was] })
      say(null)
    } catch { say(null) }
  }

  /** Loads what is missing after a message, from the newer end of the gap: `before` is the time of the one after it. */
  const loadGap = async (l: Line, before: number) => {
    if (!open || !here) return
    const name = `${here}#${l.id}`
    const say = (state: GapState | null) => setGaps((all) => { const { [name]: _, ...rest } = all; return state ? { ...rest, [name]: state } : rest })
    say('loading')
    // Read from above, the next ones come first; from below, those before.
    if (down.current) {
      try {
        const got = await coreGet<Line[]>(linesPath(open, topic, { after: l.id }))
        change<Line[]>(here, (was) => was && under(was, l.id, got))
        say(null)
      } catch { say('failed') }
      return
    }
    try {
      const got = await coreGet<Line[]>(linesPath(open, topic, { before: String(before) }))
      const had = new Set((known<Line[]>(here) ?? []).map((x) => x.id))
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
    if (hereNow.current === key) { atBottom.current = true; setBelow(0); setAway(false) }
    void readNow(key)
    refresh(listKey)
  }

  /** Saves the message being changed. It stays open until the service took it. */
  const saveEdit = async (l: Line) => {
    const name = editOf(place, l.id), was = before(svc.id, l, nameFor)
    const said = draftOf(name, was.text)
    if (saving || !said.trim()) return
    setSaving(true)
    try {
      await coreSend('PATCH', msgBase(l), wire(svc.id, said, draftOf(picksOf(name), was.picks)))
      dropDraft(name)
      dropDraft(picksOf(name))
      setEditing((now) => (now?.id === l.id && now.chat === l.chat ? null : now))
      sent({ ...place, chat: l.chat })
    } catch (e) { toast(`Not changed. ${(e as Error).message}`, undefined, 'task-failed') }
    setSaving(false)
  }

  /** Sends one message to a place: it is in its chat from this moment (outbox.ts). */
  const put = (to: Place, name: string, body: Record<string, unknown>, look: Unsent['look'], more: { reply?: Line | null; file?: Pending; files?: Pending[]; path?: string; told?: (key: string) => string } = {}) => {
    sendOut({
      ...to, what: 'message', name, path: more.path ?? `${chatBase(to.chat)}/send`,
      body: { ...body, quote: more.reply?.id, topic: to.topic ?? undefined },
      look: { ...look, quote: more.reply ? { who: more.reply.mine ? 'You' : more.reply.from_name || nameFor(more.reply.from_id), text: preview(more.reply) } : null },
      reply: more.reply ?? null, file: more.file, more: more.files, told: more.told,
    })
    if (hereNow.current === linesKey(to.chat, to.topic)) { atBottom.current = true; setBelow(0); setAway(false) }
  }

  /** What is in the box, as the service takes it. A secret chat takes words alone. */
  const inBox = () => (secretChat ? { text: draftOf(wordsOf(place), ''), said: draftOf(wordsOf(place), ''), picks: NO_PICKS } : written(svc.id, place))
  /** Sends what is written: words, or the files waiting (the words with the first that can carry them), or a voice message.
      Files that the service shows together go in one message. */
  const send = (voice?: Pending | null, silent = false) => {
    if (!open || !chat) return
    // What was recorded goes as it is, also while a message is being changed: that one waits.
    if (editing && !voice) return void saveEdit(editing)
    // As it is this moment, not as it was last drawn: a second press finds an empty box.
    const { said, picks, ...wired } = inBox()
    let words = voice || !wired.text.trim() ? null : wired
    const files = voice ? [voice] : useWaiting.getState()[wordsOf(place)] ?? NO_FILES
    if (!files.length && !words) return
    let reply = draftOf<Line | null>(replyOf(place), null)
    if (voice) dropDraft(replyOf(place))
    else takeOut(place)
    const how = { silent: silent || undefined }, drawn = { said, picks, entities: wired.entities, mentions: wired.mentions }
    for (const [file, ...others] of bundled(secretChat ? '' : svc.id, files) as [Pending, ...Pending[]][]) {
      const caption = file.kind === 'voice' ? null : words
      if (caption) words = null
      put(place, nameOf(chat), { ...how, text: '', ...caption }, { ...(caption ? drawn : {}), text: caption?.text ?? '', media: { ...facts(file), size: file.file.size }, ...(others.length ? { more: others.map((f) => ({ ...facts(f), size: f.file.size })) } : {}) }, { reply, file, files: others })
      for (const f of [file, ...others]) if (f.preview) URL.revokeObjectURL(f.preview)
      reply = null
    }
    if (words) put(place, nameOf(chat), { ...how, ...words }, { ...drawn, text: words.text, media: null }, { reply })
    tellTyping('paused')
  }

  /** A sticker or a GIF from the panel: of the person's sets, seen in a chat, or made from a picture. */
  const sendChosen = (c: ChosenSticker) => {
    if (!open || !chat) return
    const reply = draftOf<Line | null>(replyOf(place), null)
    dropDraft(replyOf(place))
    if (c.file) put(place, nameOf(chat), {}, { text: '', media: { kind: 'sticker', width: 512, height: 512 } }, { reply, file: { file: c.file, kind: 'sticker', width: 512, height: 512 } })
    else put(place, nameOf(chat), { sticker: c.sticker, emoji: c.emoji, again: c.again, gif: c.gif }, { text: '', media: { kind: c.look?.gif ? 'gif' : 'sticker', format: c.look?.format, emoji: c.look?.emoji }, src: c.look?.src }, { reply })
  }

  /** The messages go on to other chats: one message of its own for each, in each. */
  const forward = (of: Line[], to: string[]) => {
    for (const id of to) {
      const c = chats.find((x) => x.id === id)
      for (const l of of) put({ account: account.id, chat: id, topic: null }, c ? nameOf(c) : id, { to: [id] }, { text: l.text, entities: l.extra?.entities, mentions: l.extra?.mentions, media: l.media, forwarded: true, of: { chat: l.chat, id: l.id } }, { path: `${msgBase(l)}/forward`, told: (key) => `${key}:${l.id}:${id}` })
    }
    setPicked(null)
    // Its own chat shows it; for others, the person is told where it goes.
    if (to.length > 1 || to[0] !== open) toast(to.length > 1 ? `Forwarding to ${to.length} chats.` : `Forwarding to ${nameOf(chats.find((c) => c.id === to[0]) ?? { id: to[0]!, name: to[0]! })}.`, to.length === 1 ? { label: 'Open', run: () => openChat(to[0]!) } : undefined)
  }

  /** What is written (and the one file waiting, if any) sent later, at its time. The words stay in the box until it is
      scheduled; asked for twice (the answer did not come), its key has the core schedule it once. */
  const laterFiles = useRef(new Map<string, Promise<string>>())
  const schedule = async (at: number) => {
    if (!open) return
    const { said: _said, picks: _picks, ...wired } = inBox(), replyTo = draftOf<Line | null>(replyOf(place), null), pending = useWaiting.getState()[wordsOf(place)] ?? NO_FILES
    if (pending.length > 1) throw new Error('Schedule one file at a time.')
    const [file] = pending
    const name = `later/${account.id}/${open}/${topic ?? ''}`
    const key = keyFor(name, { at, ...wired, quote: replyTo?.id, file: file && [file.file.name, file.file.size, file.file.lastModified] })
    // Given once, also when it is asked for again: another file is another message.
    if (file && !laterFiles.current.has(key)) laterFiles.current.set(key, upload(account.id, file.file).catch((e) => { laterFiles.current.delete(key); throw e }))
    await coreSend('POST', `${chatBase(open)}/schedule`, { at, ...wired, quote: replyTo?.id, topic: topic ?? undefined, file: file ? { ...facts(file), upload: await laterFiles.current.get(key) } : undefined, key })
    keyUsed(name)
    laterFiles.current.delete(key)
    takeOut(place)
    toast(`It goes ${moment(at, true)}.`)
    readScheduled(open)
  }
  const scheduledNow = (x: Scheduled) => {
    void coreSend('POST', `${chatBase(x.chat)}/scheduled/${encodeURIComponent(x.id)}/send`).then(() => sent({ ...place, chat: x.chat, topic: null }), (e: Error) => toast(e instanceof CoreProblem && e.code === 'not_known' ? 'It is not known whether this arrived. Look in the chat before you send it again.' : `Not sent. ${e.message}`, undefined, 'task-failed')).then(() => readScheduled(x.chat))
  }
  const scheduledGone = (x: Scheduled) => void coreSend('DELETE', `${chatBase(x.chat)}/scheduled/${encodeURIComponent(x.id)}`).then(() => readScheduled(x.chat), failed('Not deleted.'))

  /** Files to send, waiting small above the message box until Send: several at once, up to 30. */
  const attach = async (list: FileList | File[] | null) => {
    if (!list?.length) return
    if (followed) { toast('Demido posts words to a WhatsApp channel; files there are not built yet.'); return }
    const all = Array.from(list)
    const big = all.filter((f) => f.size > 100 * 1024 * 1024)
    if (big.length) toast(`${big.map((f) => f.name).join(', ')}: a file sent from Demido is 100 MB at most.`, undefined, 'task-failed')
    const name = wordsOf(place)
    const ready = await Promise.all(all.filter((f) => f.size <= 100 * 1024 * 1024).map(prepare))
    changeWaiting(name, (p) => [...p, ...ready].slice(0, 30))
  }

  const failed = (what: string) => (e: Error) => toast(`${what} ${e.message}`, undefined, 'task-failed')
  const react = (l: Line, emoji: string) => {
    const mine = l.reactions.find((r) => r.mine)
    void coreSend('POST', `${msgBase(l)}/react`, { emoji: mine?.emoji === emoji ? '' : emoji }).then(() => readLines(l.chat, [l]), failed('Not sent.'))
  }
  const vote = async (l: Line, options: string[]) => { await coreSend('POST', `${msgBase(l)}/vote`, { options }); readLines(l.chat, [l]) }
  const pin = (l: Line, lasts?: number) => void coreSend('POST', `${msgBase(l)}/pin`, { on: !l.pinned, lasts }).then(() => { readLines(l.chat, [l]); readPinned(l.chat) }, failed(l.pinned ? 'Not unpinned.' : 'Not pinned.'))
  const stay = (l: Line, on: boolean) => void coreSend('PUT', `${msgBase(l)}/stays`, { on }).then(() => { readLines(l.chat, [l]); toast(on ? 'It is kept for everyone in this chat.' : 'It disappears with the others again.') }, failed('Not done.'))
  const star = (l: Line) => void coreSend('POST', `${msgBase(l)}/star`, { on: !l.starred }).then(() => { readLines(l.chat, [l]); if (telegram && !l.starred) toast('Saved to your Saved Messages.') }, failed('Not done.'))
  const forget = (l: Line) => coreSend('DELETE', `${msgBase(l)}?for_me=true`).then(() => {
    if (here) change<Line[]>(here, (all) => all?.filter((x) => x.id !== l.id || x.chat !== l.chat))
    readLines(l.chat, [l])
  })
  const press = async (l: Line, b: BotButton) => {
    if (b.kind === 'url' && b.url) { openWeb(b.url); return }
    if (b.kind === 'copy' && b.copy) { void copyText(b.copy); return }
    if (b.kind !== 'callback' || !b.data) { toast('This button opens something of Telegram’s own: use it in Telegram.'); return }
    try {
      const a = await coreSend<{ message?: string | null; alert?: boolean; url?: string | null }>('POST', `${msgBase(l)}/press`, { data: b.data })
      if (a.url) openWeb(a.url)
      if (a.message) { if (a.alert) setAnswer(a.message); else toast(a.message) }
      readLines(l.chat, [l])
    } catch (e) { toast(`The bot did not answer. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const setChat = (chat: Chat, change: ChatChange) => void coreSend('PATCH', chatBase(chat.id), change).then(() => readChats(), failed('Not changed.'))
  /** One after the other, and said once what did not go. */
  const eachOf = async (of: Line[], how: (l: Line) => Promise<unknown>) => {
    let why = '', left = 0
    for (const l of of) await how(l).catch((e: Error) => { why = e.message; left++ })
    if (left) toast(of.length > 1 ? `${left} of ${of.length} were not deleted. ${why}` : `Not deleted. ${why}`, undefined, 'task-failed')
    setPicked(null)
  }
  const remove = async (of: Line[]) => {
    setDeleting(null)
    await eachOf(of, (l) => coreSend('DELETE', msgBase(l)))
    if (of[0]) readLines(of[0].chat, of)
  }
  const doAsked = async () => {
    if (!chat || !asking) return
    const what = asking
    setAsking(null)
    try {
      if (what === 'block' || what === 'unblock') { await coreSend('POST', `${base(account.id)}/people/${encodeURIComponent(chat.extra?.with ?? chat.id)}/block`, { on: what === 'block' }); refresh(`linked/${account.id}/people/${chat.id}`) }
      else if (what === 'unfollow' || what === 'leave') await coreSend('PATCH', `${base(account.id)}/groups/${encodeURIComponent(chat.id)}`, { leave: true })
      else await coreSend('POST', `${chatBase(chat.id)}/clear`, { delete: what === 'delete' })
      if (what === 'delete' || what === 'unfollow' || what === 'leave') setOpen((now) => (now === chat.id ? null : now))
      else if (what === 'clear') { change<Line[]>(linesKey(chat.id, topic), () => []); readLines(chat.id) }
      toast(ASKED[what].done(nameOf(chat)))
      void readChats()
    } catch (e) { toast(`Not done. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const openChat = (id: string) => {
    onPage?.(null)
    // The list at the left shows it too.
    const c = discord && known<Chat[]>(listKey)?.find((x) => x.id === id)
    if (c) setServer(serverOf(c, servers) ?? HOME)
    setOpen(id)
    setPanel((p) => (p === 'ask' ? p : null))
  }
  /** To a message that was found: in all of its chat, which may be a forum shown one topic at a time. */
  const goTo = (l: { chat: string; id: string }) => { openChat(l.chat); setChosen(null); setGoing({ chat: l.chat, id: l.id }) }
  // From the search across all of Demido, a link or a notice. The list shows the chat too, so nothing may hide it there.
  useEffect(() => {
    if (!told || (told.account && told.account !== account.id) || (told.chat && !readList)) return
    onTold?.()
    setView('chats'); setFilter('all'); setFolder(null)
    setQ(told.q ?? '')
    if (!told.chat) return
    const bring = (c: Chat) => {
      if (c.archived) setView('archived')
      if (told.message) goTo({ chat: c.id, id: told.message })
      else openChat(c.id)
    }
    const there = () => known<Chat[]>(listKey)?.find((x) => x.id === told.chat)
    const c = there()
    if (c) bring(c)
    else void readChats().then(() => { const now = there(); if (now) bring(now); else toast('That chat is no longer here.') })
  }, [told, account.id, Boolean(readList)])
  // A page of the app in the chat's place: the chat is left, as when its window is closed.
  useEffect(() => { if (page) setOpen(null) }, [page?.name])
  /** What stands beside the chat, or that it goes, when it was there already. */
  const showPanel = (p: Panel) => {
    if (beside.current?.open && panel === p) { beside.current.show(false); return }
    setCommentsOn(null)
    setPanel(p)
    beside.current?.show(true)
  }
  const showComments = (l: Line) => {
    setCommentsOn(l)
    beside.current?.show(true)
  }
  // Over the page, it is about the chat it was opened for.
  useEffect(() => { if (beside.current?.over) beside.current.show(false) }, [open])

  /* ───────── names ───────── */
  const me = account.me || lines.find((l) => l.mine)?.from_id
  const isMe = (id?: string | null) => Boolean(id) && (id === me || (!!account.handle && id!.split('@')[0] === account.handle.replace(/\D/g, '')))
  const namesNow = chats.map((c) => `${c.id}=${c.name}`).join('\n')
  const names = useMemo(() => new Map(chats.map((c) => [c.id, c.name])), [namesNow])
  const saidNow = useMemo(() => { const by = new Map<string, string>(); for (const l of lines) { if (l.from_name && !by.has(l.from_id)) by.set(l.from_id, l.from_name); for (const [id, name] of Object.entries(l.extra?.names ?? {})) if (!by.has(id)) by.set(id, name) } return by }, [lines])
  // The same as long as it says the same, in whatever order they spoke: another one draws every message anew.
  const roles = useMemo(() => new Map<string, string>(servers.flatMap((s) => Object.entries(s.said.roles ?? {}).map(([id, x]) => [`&${id}`, x.name] as const))), [servers])
  const sayers = useMemo(() => saidNow, [[...saidNow].map(String).sort().join('\n')])
  const nameFor = useCallback((id?: string | null) => (!id ? '' : isMe(id) ? account.name : names.get(id) ?? roles.get(id) ?? sayers.get(id) ?? chat?.members?.find((m) => m.id === id)?.name ?? id.split('@')[0]!), [me, account.name, account.handle, names, roles, sayers, chat?.members])
  const preview = (l: Line) => plainWords(l.text, svc.id, nameFor) || (l.media ? carries(l.media) : '')
  const forMe = (l: Line) => !l.mine && Boolean(l.extra?.for_me || l.extra?.mentions?.some(isMe) || l.extra?.entities?.some((e) => e.kind === 'mention' && (isMe(e.id) || (account.handle.startsWith('@') && l.text.slice(e.offset, e.offset + e.length).toLowerCase() === account.handle.toLowerCase()))))
  /** The chat with somebody, begun where there is none. */
  const toPerson = (id: string) => {
    if (isMe(id)) return
    const there = chats.find((c) => c.id === id || (discord && c.kind === 'direct' && c.extra?.with === id))
    if (there) { openChat(there.id); return }
    const made = discord ? coreSend<{ id: string }>('POST', `${base(account.id)}/people/${encodeURIComponent(id)}/direct`) : coreSend<{ id: string }>('POST', `${base(account.id)}/chats`, { q: id.endsWith('@s.whatsapp.net') ? `+${id.split('@')[0]}` : id })
    void made.then((c) => readChats().then(() => openChat(c.id)), failed('Not opened.'))
  }
  /** A link of the service itself is gone to here; every other one opens as links do. */
  const pressLink = (e: MouseEvent) => {
    const href = (e.target as Element).closest?.('a[href]')?.getAttribute('href')
    const to = href && !e.ctrlKey && !e.metaKey && !e.shiftKey ? leadsTo(svc.id, href) : null
    if (!to || !('chat' in to ? chats.some((c) => c.id === to.chat) : full)) return
    e.preventDefault()
    if ('invite' in to) setJoining({ link: to.invite })
    else if ('person' in to) void coreSend<{ id: string }>('POST', `${base(account.id)}/chats`, { q: to.person }).then((c) => readChats().then(() => openChat(c.id)), failed('Not opened.'))
    else if (to.msg) goTo({ chat: to.chat, id: to.msg })
    else openChat(to.chat)
  }
  const [entering, setEntering] = useState(false)
  /** Into an open Telegram group or channel that was only looked at. */
  const enter = async (c: Chat) => {
    setEntering(true)
    try { await coreSend('PUT', `${chatBase(c.id)}/joined`, { on: true }); await readChats() } catch (e) { failed('Not joined.')(e as Error) }
    setEntering(false)
  }
  const leads = useSteady({ person: toPerson, chat: (id: string) => { if (chats.some((c) => c.id === id)) openChat(id); else toast('You do not have this channel.') } })
  const lead: WordsLead | null = secretChatOf(chat) ? null : leads
  const ownEmoji = useMemo(() => emojiFor(servers, chat && serverOf(chat, servers)), [servers, chat])
  // Those of the open chat's server, to be named with "#".
  const itsServer = chat?.extra?.server
  const siblings = useMemo(() => (itsServer ? chats.filter((c) => c.extra?.server === itsServer && !c.extra?.hidden) : undefined), [chats, itsServer])
  const typingIn = (c: Chat) => {
    const t = typing[c.id]
    if (!t || t.until <= Date.now()) return null
    const what = t.state === 'recording' ? 'recording audio…' : 'typing…'
    if (c.kind === 'direct' || c.kind === 'secret' || !t.who) return what
    const who = names.get(t.who) ?? sayers.get(t.who) ?? c.members?.find((m) => m.id === t.who)?.name
    return who ? `${who} is ${what}` : what
  }

  /* ───────── the lists ───────── */
  const folder = folders.find((f) => f.id === folderId)
  const rail = discord || folders.length > 0
  // A WhatsApp community is not a conversation: its groups are, named with it (G38).
  const communities = chats.filter((c) => c.kind === 'community')
  const inPlace = chats.filter((c) => c.kind !== 'community' && (!discord || (serverOf(c, servers) ?? HOME) === server))
  const kinds: { id: string; label: string; icon: typeof Archive; of: (c: Chat) => boolean; none: string }[] = discord ? [] : [
    { id: 'unread', label: 'Unread', icon: MessageCircle, of: (c) => c.unread > 0 || c.marked, none: 'No unread chats.' },
    { id: 'groups', label: 'Groups', icon: UsersRound, of: (c) => c.kind === 'group', none: 'No groups here.' },
    { id: 'people', label: 'People', icon: UserRound, of: (c) => (c.kind === 'direct' || c.kind === 'secret') && !c.extra?.bot, none: 'No chats with one person here.' },
    ...(communities.length ? [{ id: 'communities', label: 'Communities', icon: UsersRound, of: (c: Chat) => Boolean(c.extra?.community), none: 'No community groups here.' }] : []),
    ...(chats.some((c) => c.kind === 'channel') ? [{ id: 'channels', label: 'Channels', icon: Megaphone, of: (c: Chat) => c.kind === 'channel', none: 'No channels here.' }] : []),
    ...(chats.some((c) => c.extra?.bot) ? [{ id: 'bots', label: 'Bots', icon: Bot, of: (c: Chat) => Boolean(c.extra?.bot), none: 'No bots here.' }] : []),
    ...(svc.id === 'whatsapp' ? [{ id: 'favourites', label: 'Favourites', icon: Heart, of: (c: Chat) => c.favourite != null, none: 'No favourites yet. Add one from the menu of a chat.' }] : []),
    { id: 'muted', label: 'Muted', icon: BellOff, of: (c) => mutedNow(c.muted_until), none: 'No muted chats.' },
  ]
  const kind = kinds.find((k) => k.id === filter)
  const words = q.trim().toLocaleLowerCase()
  const holds = (c: Chat) => !words || nameOf(c).toLocaleLowerCase().includes(words) || c.last_text.toLocaleLowerCase().includes(words)
  const wanted = inPlace.filter((c) => (!kind || kind.of(c)) && holds(c))
  // A folder shows what is in it, archived or not, by its own rules.
  const sifted = wanted.filter((c) => (folder ? inFolder(folder, c) : view === 'archived' ? c.archived : !c.archived))
  // Favourites stand as the person ordered them.
  const shown = kind?.id === 'favourites' ? sifted.sort((a, b) => (a.favourite ?? 0) - (b.favourite ?? 0)) : sifted
  const putAway = words && view === 'chats' && !folder ? wanted.filter((c) => c.archived) : NO_CHATS
  const archivedCount = inPlace.filter((c) => c.archived).length
  const unreadCount = inPlace.filter((c) => (c.unread > 0 || c.marked) && (folder ? inFolder(folder, c) : c.archived === (view === 'archived'))).length
  // Everything open to choose from in one community, its announcements first.
  const sections = filter === 'communities' ? communities.map((m) => ({ id: m.id, label: nameOf(m), chats: shown.filter((c) => c.extra?.community === m.id).sort((a, b) => Number(!!b.extra?.announcements) - Number(!!a.extra?.announcements)) })).filter((x) => x.chats.length) : null

  // A WhatsApp channel shows its posts' reactions as counts, and only its owner and admins post there (G38).
  const followed = isFollowed(svc.id, chat)
  const readOnly = followed && !['owner', 'admin'].includes(chat?.extra?.role ?? '')
  // Where the person may not write, and why.
  const admin = chat?.members?.find((m) => isMe(m.id))?.admin
  const shut = readOnly ? 'Only the channel’s owner and admins post here. React to a post to answer it.'
    : chat?.extra?.only_admins_write && admin === false ? 'Only this group’s admins write in it.'
    : discord && chat?.extra?.closed ? (chat.extra.parent ? 'This thread is closed: only those who look after the server write in it.' : 'You may not write in this channel.') : null
  // A Telegram secret chat (G45): read here only; written in only once it is going.
  const secretChat = secretChatOf(chat)
  const secretState = chat?.extra?.secret?.state
  const keyboard = useMemo(() => {
    const k = [...lines].reverse().find((l) => !l.mine && l.extra?.keyboard)
    return k?.extra?.keyboard && !k.extra.keyboard.hide ? k.extra.keyboard : null
  }, [lines])

  const linkTo = (c: { id: string; extra?: Chat['extra'] }, msg?: string) => `https://discord.com/channels/${c.extra?.server ?? '@me'}/${c.id}${msg ? `/${msg}` : ''}`
  const menuFor = (c: Chat): MenuEntry[] => chatEntries(c, svc.id, isMe, {
    set: setChat, read: (x) => markRead(x.id, null), link: (x) => void copyText(linkTo(x)),
    follow: (x, on) => void coreSend('PUT', `${chatBase(x.id)}/joined`, { on }).then(() => { void readChats(); toast(on ? `You follow ${nameOf(x)}.` : `You left ${nameOf(x)}.`) }, failed('Not done.')),
  })
  const muteServer = (s: Server, muted_until: number, group?: string) => void coreSend('PATCH', `${base(account.id)}/servers/${encodeURIComponent(s.id)}`, { muted_until, group }).catch(failed('Not changed.'))
  const serverMenu = (s: Server): MenuEntry[] => serverEntries(s, chats.some((c) => c.unread > 0 && serverOf(c, servers) === s.id), {
    read: () => void coreSend('POST', `${base(account.id)}/servers/${encodeURIComponent(s.id)}/read`).then(() => readChats(), failed('Not done.')), mute: muteServer,
  })
  const canEdit = (l: Line) => l.mine && !l.deleted && (!l.media || (svc.id !== 'whatsapp' && Boolean(l.text) && l.media.kind !== 'poll')) && !l.extra?.service && !secretChat && !l.forwarded && Date.now() - l.at < EDITABLE[svc.id]
  const canForget = (l: Line) => full && !followed && !(telegram && l.chat.startsWith('-100'))
  // Its admins delete what others wrote in a group, and a server's owner in the server.
  const looksAfter = Boolean(chat && (chat.kind === 'group' ? chat.members?.find((m) => isMe(m.id))?.admin : discord && servers.find((s) => s.id === serverOf(chat, servers))?.said.owner))
  const canDelete = (l: Line) => (l.mine || secretChat || looksAfter) && !l.deleted
  const answerTo = (l: Line) => { setDraft<Line | null>(replyOf(place), null, l); setEditing(null) }
  const lineDoes: LineDoes = {
    answer: answerTo, forward: (l) => setForwarding([l]), copy: (words) => void copyText(words), pin, star, stay,
    fave: (l) => void faveSticker(account.id, { chat: l.chat, msg: l.id }, true).catch(failed('Not added.')), save: (l) => void window.open(fileUrl(account.id, l.chat, l.id, true), '_blank', 'noopener'),
    edit: setEditing, several: (l) => { setEditing(null); lastPicked.current = l.id; setPicked(new Map([[l.id, l]])) }, readers: setReaders, person: (l) => toPerson(l.from_id),
    unread: (l) => void coreSend('POST', `${msgBase(l)}/unread`).then(() => readChats(), failed('Not marked.')), thread: (on) => setPosting({ thread: true, on }),
    link: (l) => void copyText(discord ? linkTo(chat!, l.id) : `https://t.me/c/${l.chat.slice(4)}/${l.id}`), forget: (l) => void eachOf([l], forget), remove: (l) => setDeleting([l]),
  }
  const lineMenu = (l: Line, selected: string): MenuEntry[] => {
    const open_ = !l.deleted && !secretChat, inGroup = chat?.kind === 'group' || Boolean(chat?.extra?.server)
    const by = !l.mine && inGroup ? (l.from_name || nameFor(l.from_id)).trim().split(/\s+/)[0] : ''
    return lineEntries(l, svc.id, selected, secretChat, {
      // What stands for a name in the words is not copied: the name is.
      words: telegram ? l.text : before(svc.id, l, nameFor).text,
      answer: !l.deleted && !followed, forward: open_, pin: open_ && !followed, star: full && open_ && !followed, edit: canEdit(l), forget: canForget(l), remove: canDelete(l),
      readers: l.mine && open_ && !followed && !chat?.extra?.own && !chat?.extra?.bot && (svc.id === 'whatsapp' || (telegram && chat?.kind !== 'channel')), person: by || null, unread: discord && open_ && !l.mine,
      thread: discord && open_ && Boolean(chat?.extra?.server) && chat?.kind === 'channel' && !chat.extra?.parent && !l.extra?.thread, link: open_ && (discord || (telegram && l.chat.startsWith('-100'))),
    }, lineDoes)
  }
  const choose = (l: Line, through: boolean) => {
    const from = through ? lines.findIndex((x) => x.id === lastPicked.current) : -1
    const to = lines.findIndex((x) => x.id === l.id)
    lastPicked.current = l.id
    setPicked((was) => {
      const now = new Map(was)
      if (from >= 0 && to >= 0) { for (const x of lines.slice(Math.min(from, to), Math.max(from, to) + 1)) if (!x.extra?.service) now.set(x.id, x) } else if (now.has(l.id)) now.delete(l.id)
      else now.set(l.id, l)
      return now
    })
  }
  const chosenLines = picked ? lines.filter((l) => picked.has(l.id)) : NO_LINES
  const does = useSteady({ react, reply: answerTo, jump: jumpFrom, open: openChat, write: writeTo, press: (l: Line, b: BotButton) => void press(l, b), comments: showComments, vote, show: (src: string, kind: 'image' | 'video') => { const all = allToSee(); showSeen(all.find((s) => s.src === src) ?? { src, kind }, all, inWindow) }, pick: choose })
  /** Opens a chat with a number: the service is asked whether somebody has it. */
  function writeTo(number: string) {
    void coreSend<{ id: string }>('POST', `${base(account.id)}/chats`, { q: number }).then(({ id }) => readChats().then(() => openChat(id))).catch((e: Error) => toast(e.message, undefined, 'task-failed'))
  }
  /** The photos and videos of the chat that is open, for the one that is looked at. */
  const allToSee = (): Seen[] => lines.flatMap(filesOf).filter((l) => l.media && !l.deleted && !l.media.round && ['image', 'video', 'gif'].includes(l.media.kind))
    .map((l) => ({ src: fileUrl(account.id, l.chat, l.id), kind: l.media!.kind === 'image' ? 'image' as const : 'video' as const, who: l.mine ? 'You' : l.from_name || nameFor(l.from_id), when: moment(l.at), words: l.text ? plainWords(l.text, svc.id, nameFor) : undefined }))
  const steady = useSteady({ openChat: (id: string) => openChat(id), menuFor, lineMenu, topicOf, forMe, loadGap: (l: Line, before: number) => void loadGap(l, before) })
  const boxDoes = useSteady({
    send, sendChosen, attach: (f: FileList | File[] | null) => void attach(f), tellTyping, edit: setEditing, poll: () => setPolling(true), contact: () => setCarding(true), later: () => setScheduling(true),
    sendWords: (words: string) => { if (chat) put(place, nameOf(chat), { text: words }, { text: words, media: null }) },
    editNewest: () => { const l = lines.findLast((x) => x.mine && !x.deleted && !x.extra?.service); if (!l || !canEdit(l)) return false; setEditing(l); return true },
  })

  /* ───────── the columns at the left ───────── */
  const seenPosters = useMemo(() => posters(stories), [stories])
  const posting = unsent.some((i) => i.what === 'story' && (i.state === 'queued' || i.state === 'sending'))
  const storyWord = telegram ? 'Stories' : 'Status'
  const show = (v: View) => { setView((was) => (was === v ? 'chats' : v)); setFolder(null) }
  const showStarred = (of: string | null = null) => { onPage?.(null); setFolder(null); setView('starred'); setStarredIn(of); setStarred(null); void coreGet<Line[]>(`${base(account.id)}/starred${of ? `?chat=${encodeURIComponent(of)}` : ''}`).then(setStarred, (e: Error) => { setView('chats'); failed('Not read.')(e) }) }
  const others = accounts?.filter((a) => a.id !== account.id) ?? []
  const row = (c: Chat, channel = false) => {
    const its = wordsOf({ account: account.id, chat: c.id, topic: null })
    const waiting = c.id !== open ? useWaiting.getState()[its]?.length ?? 0 : 0
    const draft = c.id !== open ? draftOf(its, '').trim() || (waiting ? (waiting === 1 ? '1 file to send' : `${waiting} files to send`) : '') : ''
    // What did not go says so before anything else; what is on its way is what was said last.
    const of = unsent.filter((i) => i.what !== 'story' && i.chat === c.id && i.became === null)
    return (
      <ChatRow key={c.id} chat={c} channel={channel} current={c.id === open && !page} account={account.id} service={svc.id} typing={typingIn(c)} stuck={of.find((i) => i.state === 'failed' || i.state === 'unknown')} going={of.at(-1)} draft={draft} late={late.has(c.id)} muted={mutedNow(c.muted_until)}
        // A community's group says its community, but where the list is laid out by community already.
        place={!discord && c.place && filter !== 'communities' ? c.place : ''} pictures={pictures} nameFor={nameFor} onOpen={steady.openChat} menuOf={c.kind !== 'secret' ? steady.menuFor : undefined} />
    )
  }
  const goBack = () => { setView('chats'); setStarred(null); setStarredIn(null) }
  /** What was said in a server is asked of Discord, which has it all, when the person says so. */
  const findInServer = async () => {
    const any = chats.find((c) => serverOf(c, servers) === server && c.kind !== 'voice')
    if (!any) return
    const what = q
    try {
      const page = await coreGet<FoundPage>(findPath(account.id, any.id, { q: what.trim(), everywhere: true }))
      setDeep(what)
      setFound((was) => [...page.lines, ...(was ?? []).filter((l) => !page.lines.some((x) => x.id === l.id))].sort((a, b) => b.at - a.at))
      if (page.more) toast(`These are the newest of ${page.total ?? 'many'}. More words find fewer.`)
    } catch (e) { failed('Not searched.')(e as Error) }
  }
  const none = (words_: string) => <p className="app-empty">{words_}</p>
  const newMenu = full && (
    <Menu align="end" trigger={<Button size="sm" variant="ghost" iconOnly aria-label="New chat or group"><Icon icon={SquarePen} /></Button>} items={[
      { label: 'New chat', lead: <Icon icon={UserRound} size="sm" />, onSelect: () => setStarting(true) },
      { label: 'New group', lead: <Icon icon={UsersRound} size="sm" />, onSelect: () => setGroupNew(true) },
      { label: telegram ? 'Join a group or channel…' : 'Join a group by its link…', lead: <Icon icon={Link2} size="sm" />, onSelect: () => setJoining({}) },
    ]} />
  )
  const find = (
    <Find value={q} onChange={setQ} label={view === 'starred' ? 'Search starred messages' : view === 'stories' ? `Search ${telegram ? 'stories' : 'status updates'}` : discord ? (inFriends ? 'Search your friends' : inServer ? `Search ${inServer.name}` : 'Search messages') : 'Search chats and messages'} busy={Boolean(q.trim()) && found === null}
      filters={kinds.length && view !== 'starred' && view !== 'stories' ? [{ heading: 'Show only' }, ...kinds.map((k) => ({ id: k.id, label: k.label, icon: k.icon, on: filter === k.id, toggle: () => setFilter(filter === k.id ? 'all' : k.id) }))] : undefined} onClear={() => setFilter('all')} />
  )
  // The few filters everyone uses, and the one that is on where it is another.
  const strip = kinds.length > 0 && (view === 'chats' || view === 'archived') && (
    <div className="chats__strip" role="group" aria-label="Show">
      {[{ id: 'all', label: 'All' }, ...kinds.filter((k) => k.id === 'unread' || k.id === 'groups' || k.id === filter)].sort((a, b) => Number(b.id === filter && !['all', 'unread', 'groups'].includes(b.id)) - Number(a.id === filter && !['all', 'unread', 'groups'].includes(a.id))).map((k) => (
        <button key={k.id} type="button" className="chats__chip" aria-pressed={filter === k.id} onClick={() => setFilter(k.id)}>{k.label}{k.id === 'unread' && unreadCount > 0 && <span className="chats__chip-n">{shortCount(unreadCount)}</span>}</button>
      ))}
    </div>
  )
  const title = view === 'archived' ? 'Archived' : view === 'starred' ? (starredIn ? `Starred in ${nameOf(chats.find((c) => c.id === starredIn) ?? { id: starredIn, name: 'this chat' })}` : 'Starred messages') : view === 'stories' ? storyWord : null
  const list = (
    <div className="chats" onKeyDown={(e) => { if (e.key === 'Escape' && view !== 'chats' && !e.defaultPrevented) { e.preventDefault(); goBack() } }}>
      <StandingLine of={account} kind="linked" service={svc.name} named={others.length > 0} onLinkAgain={onLinkAgain} />
      {unsent.filter((i) => i.what === 'story' && (i.state === 'failed' || i.state === 'unknown') && i.became === null).map((i) => <UnsentStory key={i.key} item={i} service={svc.name} standing={standing} onEdit={() => { setStoryAgain(i); setStoryNew(true) }} />)}
      {title && <div className="chats__back"><Button size="sm" variant="ghost" iconOnly aria-label="Back to all chats" onClick={goBack}><Icon icon={ArrowLeft} size="sm" /></Button><h3>{title}</h3></div>}
      {!title && (discord || folder) && <div className="chats__back"><h3 className="chats__where" dir="auto">{discord ? inFriends ? 'Friends' : inServer?.name ?? 'Direct messages' : folder!.title}</h3>{inServer && serverMenu(inServer).length > 0 && <Menu align="end" items={serverMenu(inServer)} trigger={<Button size="sm" variant="ghost" iconOnly aria-label={`What to do with ${inServer.name}`}><Icon icon={EllipsisVertical} size="sm" /></Button>} />}</div>}
      {strip}
      {view === 'stories' ? (
        <List label={storyWord}><StoryList posting={posting} people={seenPosters} find={words} service={svc.id} onOpen={setStoryOpen} onNew={() => setStoryNew(true)} picture={(who, name) => <Picture account={account.id} who={who} name={name} version={pictures} />} /></List>
      ) : view === 'starred' ? (
        <List label="Starred messages">
          {starred ? <Some of={starred.filter((l) => !words || l.text.toLocaleLowerCase().includes(words))} first={60}>{(l) => <LineRow key={`${l.chat}-${l.id}`} line={l} account={account.id} chat={chats.find((c) => c.id === l.chat)} service={svc.id} find={q} nameFor={nameFor} onOpen={goTo} />}</Some> : <Skeleton rows={5} lead />}
          {starred?.length === 0 && none(starredIn ? 'Nothing is starred in this chat.' : 'No starred messages.')}
        </List>
      ) : inFriends ? (
        <FriendList account={account.id} friends={friends} why={standing ? 'They come once it is connected.' : friendsWhy} find={words} version={pictures} onWrite={toPerson} />
      ) : (
        <List label={`${svc.name} chats`}>
          {inServer ? <Channels account={account.id} server={inServer} chats={shown} open={open} finding={Boolean(words)} row={(c) => row(c, true)} menuOf={(g) => [muteEntry('discord', g.muted_until ?? 0, (until) => muteServer(inServer, until, g.id), 'Mute the group')]} />
            : sections ? sections.map((x) => <Group key={x.id} label={x.label} fold={`chats.${account.id}.${x.id}`}>{x.chats.map((c) => row(c))}</Group>)
            : <Some of={shown}>{(c) => row(c)}</Some>}
          {putAway.length > 0 && <Group label="Archived"><Some of={putAway}>{(c) => row(c)}</Some></Group>}
          {!shown.length && !putAway.length && !(words && found?.length) && (
            !readList && listProblem && !standing ? <div className="chats__problem"><p>Your chats were not read. {listProblem}</p><Button size="sm" onClick={() => void readListAgain()}>Try again</Button></div>
            : chats.length ? none(words ? 'No chat or message holds that.' : kind ? kind.none : view === 'archived' ? 'No archived chats.' : folder ? 'No chats in this folder.' : discord ? (inServer ? 'You see no channel here.' : 'No direct messages yet.') : 'No chats yet. Start one with the pen above.')
            : standing ? none('Your chats come here once it is connected.') : readList ? none('No chats yet.') : <Skeleton rows={8} lead />
          )}
          {words && inServer && !inServer.id.startsWith('~') && <Button size="sm" variant="ghost" className="chats__deep" disabled={deep === q} onClick={() => void findInServer()}><Icon icon={Search} size="sm" />{deep === q ? `Looked in all of ${inServer.name}` : `Look in all of ${inServer.name}`}</Button>}
          {words && found && found.length > 0 && <Group label="Messages" end={found.length}><Some of={found} first={40}>{(l) => <LineRow key={`${l.chat}-${l.id}`} line={l} account={account.id} chat={chats.find((c) => c.id === l.chat)} service={svc.id} find={q} nameFor={nameFor} onOpen={goTo} />}</Some></Group>}
        </List>
      )}
    </div>
  )
  // The bots are a place of their own; from them, another place leads back to the chats.
  const onBots = page?.name === 'bots'
  const from = (go: () => void) => () => { if (onBots) onPage?.(null); go() }
  const unseen = seenPosters.filter((p) => p.unseen).length
  const viewPlaces = full && (
    <>
      <PlaceRow icon={CircleDashed} name={storyWord} count={unseen} current={view === 'stories' && !onBots} opens={false} onSelect={from(() => show('stories'))} end={posting && <Icon icon={Clock} size="sm" label="Being posted" />} />
      {(archivedCount > 0 || view === 'archived') && <PlaceRow icon={Archive} name="Archived" count={archivedCount} current={view === 'archived' && !onBots} opens={false} onSelect={from(() => show('archived'))} />}
    </>
  )
  const foot = (
    <>
      {!rail && viewPlaces}
      {svc.bot && onPage && <PlaceRow icon={Bot} name="Bots" current={page?.name === 'bots'} onSelect={() => onPage('bots')} end={bots} />}
      <Menu side="top" trigger={(
        <button type="button" className="d-place chats__me" aria-label={`Account: ${account.name}`} title={`${account.name}${account.handle ? ` · ${account.handle}` : ''}`}>
          <span className="d-place__icon"><Face name={account.name} seed={account.id} size="sm" /></span>
          <span className="d-place__name" dir="auto">{account.name}</span>
          {others.map((a) => <StandingMark key={a.id} of={a} />)}
          <Icon icon={ChevronsUpDown} size="sm" />
        </button>
      )} items={[
        { kind: 'label', label: [account.handle, account.state === 'gone' ? 'the link has ended' : standing ? 'not connected' : 'connected'].filter(Boolean).join(' · ') },
        ...(others.length ? accounts!.map((a): MenuEntry => ({ label: <span className="chats__one"><span dir="auto">{a.name}</span><StandingMark of={a} /></span>, hint: a.handle, checked: a.id === account.id, onSelect: () => { onPage?.(null); onAccount?.(a.id) } })) : []),
        ...(onLinkMore ? [{ label: 'Link another account…', lead: <Icon icon={Link2} size="sm" />, onSelect: onLinkMore }] : []),
        ...(others.length || onLinkMore ? [{ kind: 'sep' } as MenuEntry] : []),
        ...(full ? [{ label: 'Profile and privacy…', lead: <Icon icon={UserCog} size="sm" />, onSelect: () => setProfileOpen(true) }, { label: 'Starred messages', lead: <Icon icon={Star} size="sm" />, onSelect: () => showStarred() }] : []),
        { label: 'Send read receipts', lead: <Icon icon={CheckCheck} size="sm" />, checked: account.send_read, onSelect: () => void coreSend('PATCH', base(account.id), { send_read: !account.send_read }).then(() => toast(account.send_read ? 'Opening a chat no longer tells people you read it.' : `Opening a chat tells people you read it, as ${svc.name} does.`), failed('Not changed.')) },
        { label: 'Set every chat as read in Demido', lead: <Icon icon={ListChecks} size="sm" />, onSelect: () => void coreSend('POST', `${base(account.id)}/read`).then(() => readChats(), failed('Not done.')) },
        { kind: 'sep' },
        { label: full ? 'Sign out and remove…' : 'Remove the account…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: onRemove },
      ]} />
    </>
  )
  const unreadIn = (of: Chat[]) => of.filter((c) => c.unread > 0 || c.marked).length
  const railPlaces = discord ? (
    <ServerPlaces account={account.id} servers={servers} chats={chats} friends={(friends ?? []).filter((f) => f.state === 'asks').length} current={onBots ? null : server} onPick={(id) => from(() => setServer(id))()} menuOf={serverMenu} />
  ) : (
    <List label="Folders">
      <PlaceRow icon={MessagesSquare} name="All chats" count={unreadIn(chats.filter((c) => !c.archived))} current={view === 'chats' && !folder && !onBots} opens={false} onSelect={from(() => { goBack(); setFolder(null) })} />
      {folders.map((f) => <PlaceRow key={f.id} icon={f.emoji ? <span className="chats__folder" aria-hidden="true">{f.emoji}</span> : FolderIcon} name={f.title} count={unreadIn(chats.filter((c) => inFolder(f, c)))} current={view === 'chats' && folder?.id === f.id && !onBots} opens={false} onSelect={from(() => { goBack(); setFolder(f.id) })} />)}
      <Group label="More">{viewPlaces}</Group>
    </List>
  )

  /* ───────── the head of the chat ───────── */
  const inWords = (text: string) => plainWords(text, svc.id, nameFor)
  const waits = scheduled.filter((x) => x.state !== 'sent').length
  const canCall = (svc.id === 'whatsapp' || (telegram && !secretChat && !chat?.extra?.bot)) && chat?.kind === 'direct' && !chat.extra?.own
  const blockedThere = discord && friends?.some((f) => f.id === chat?.extra?.with && f.state === 'blocked')
  const leavable = full && !discord && chat?.kind === 'group' && !followed && !chat.extra?.left
  const chatMenu: MenuEntry[] = !chat ? [] : [
    ...(!secretChat ? [{ label: 'Ask Demido about it', lead: <Icon icon={MessagesSquare} size="sm" />, onSelect: () => showPanel('ask') }] : []),
    { label: discord && chat.place ? 'About this channel' : 'Details', lead: <Icon icon={InfoIcon} size="sm" />, onSelect: () => showPanel('about') },
    ...(waits ? [{ label: 'Scheduled messages', hint: waits, lead: <Icon icon={Clock} size="sm" />, onSelect: () => setScheduledOpen(true) }] : []),
    ...(!forum ? [{ label: 'Go to a day…', lead: <Icon icon={CalendarDays} size="sm" />, onSelect: () => setDayAsked(true) }] : []),
    ...(full && !secretChat && !followed && !telegram ? [{ label: 'Starred messages', lead: <Icon icon={Star} size="sm" />, onSelect: () => showStarred(chat.id) }] : []),
    ...(!forum ? [{ label: 'Choose several messages', lead: <Icon icon={ListChecks} size="sm" />, onSelect: () => { setEditing(null); lastPicked.current = null; setPicked(new Map()) } },
    { label: `Ask ${svc.name} for the newest`, lead: <Icon icon={RefreshCw} size="sm" />, onSelect: () => void askNewest(chat.id, topic, true) }] : []),
    ...(!secretChat ? [{ kind: 'sep' } as MenuEntry, ...menuFor(chat)] : []),
    ...(telegram && chat.kind === 'direct' && !chat.extra?.own && !chat.extra?.bot ? [{ kind: 'sep' } as MenuEntry, { label: 'Start a secret chat…', lead: <Icon icon={Lock} size="sm" />, onSelect: () => setSecretAsk(true) }] : []),
    ...(secretChat && secretState === 'ready' ? [{ kind: 'sep' } as MenuEntry, { kind: 'more', label: 'Messages disappear', hint: chat.extra?.secret?.ttl ? lasting(chat.extra.secret.ttl) : 'Off', lead: <Icon icon={Timer} size="sm" />, items: TIMERS.map((t) => ({ label: t ? `${lasting(t)} after they are seen` : 'Off', checked: (chat.extra?.secret?.ttl ?? 0) === t, onSelect: () => void coreSend('PUT', `${chatBase(chat.id)}/secret/timer`, { seconds: t }).catch(failed('Not set.')) })) } as MenuEntry] : []),
    ...(full && (followed || leavable || isOwn(svc.id, chat)) ? [{ kind: 'sep' } as MenuEntry] : []),
    ...(followed ? [{ label: 'Unfollow…', lead: <Icon icon={UserMinus} size="sm" />, danger: true, onSelect: () => setAsking('unfollow') }] : []),
    ...(full && isOwn(svc.id, chat) ? [{ label: 'Clear chat…', lead: <Icon icon={Trash2} size="sm" />, onSelect: () => setAsking('clear') }] : []),
    ...(full && chat.kind === 'direct' && !chat.extra?.own ? [{ label: chat.extra?.blocked ? 'Unblock…' : 'Block…', lead: <Icon icon={Ban} size="sm" />, danger: !chat.extra?.blocked, onSelect: () => setAsking(chat.extra?.blocked ? 'unblock' : 'block') }] : []),
    ...(discord && chat.kind === 'direct' && chat.extra?.with ? [{ kind: 'sep' } as MenuEntry, { label: blockedThere ? 'Unblock…' : 'Block…', lead: <Icon icon={Ban} size="sm" />, danger: !blockedThere, onSelect: () => setAsking(blockedThere ? 'unblock' : 'block') }] : []),
    ...(leavable ? [{ label: 'Leave the group…', lead: <Icon icon={LogOut} size="sm" />, danger: true, onSelect: () => setAsking('leave') }] : []),
    ...(full && isOwn(svc.id, chat) ? [{ label: secretChat ? 'End and delete…' : 'Delete chat…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setAsking('delete') }] : []),
  ]
  const nowTyping = chat && typingIn(chat)
  // Not a secret chat: its words stay in Demido.
  useInFront(chat && !secretChat && { about: { kind: 'chat', named: `${svc.id}:${chat.id}`, title: nameOf(chat) }, title: nameOf(chat) })
  const online = presence?.online && !nowTyping
  const sub = chat && (nowTyping ?? (secretChat ? `Secret chat · read in Demido only${chat.extra?.secret?.ttl ? ` · disappears ${lasting(chat.extra.secret.ttl)} after seen` : ''}`
    : chat.kind === 'group' && chat.members?.length ? [chat.place && !discord ? chat.place : '', [...chat.members.filter((m) => !isMe(m.id)).slice(0, 12).map(memberName), ...(chat.members.some((m) => isMe(m.id)) ? ['you'] : [])].join(', ')].filter(Boolean).join(' · ')
    : chat.place ? (discord ? chat.place : `${chat.place} community`)
    : chat.kind === 'group' ? 'Group' : chat.kind === 'channel' ? (chat.extra?.followers != null ? `${shortCount(chat.extra.followers)} followers` : 'Channel') : chat.extra?.bot ? 'Bot' : seenAt(presence) ?? undefined))
  const inChannel = discord && Boolean(chat?.place || chat?.extra?.server)
  const hasThreads = discord && chat?.kind === 'channel' && Boolean(chat.extra?.server) && !chat.extra?.parent && chat.name.startsWith('#')
  const pinnedNow = pinnedLines[pinnedAt % Math.max(1, pinnedLines.length)]

  /* ───────── beside the chat ───────── */
  const details = chat && !page ? (
    panel === 'comments' && commentsOn ? <Comments key={commentsOn.id} account={account.id} post={commentsOn} name={nameOf(chat)} standing={standing} onClose={() => beside.current?.show(false)} onOpen={does.show} />
    : panel === 'ask' && !secretChat ? (
      <AskBeside about={{ kind: 'chat', named: `${svc.id}/${account.id}:${chat.id}`, title: nameOf(chat) }} title={`About ${nameOf(chat)}`}
        suggestions={['What in this chat needs my answer?', 'Sum up this chat: what was said, and what is open.', 'Draft a reply to the newest messages, for me to look at. Do not send it.', 'Answer the newest messages in this chat for me, as I would, and mark the chat read.']} />
    ) : panel === 'members' && discord ? <MemberList account={account.id} chat={chat.id} version={pictures} onOpened={(id) => { setServer(HOME); void readChats().then(() => openChat(id)) }} />
    : <AboutChat key={chat.id} account={account.id} service={svc.id} serviceName={svc.name} chat={chat} lines={lines} version={pictures} presence={seenAt(presence)} onShow={does.show} isMe={isMe} onJump={(l) => { beside.current?.over && beside.current.show(false); void jumpTo(l.id) }} onSet={(c) => setChat(chat, c)} onAsk={setAsking}
        onPerson={toPerson} onStarred={svc.id === 'whatsapp' && !followed ? () => showStarred(chat.id) : undefined} onThreads={hasThreads ? () => setThreadsOpen(true) : undefined} />
  ) : undefined

  return (
    <WordsLeadContext value={lead}><OwnEmojiContext value={ownEmoji}>
    <Screen name={svc.id} place={page ? page.name : open ?? ''} start="list" className={cx('msg', `msg--${svc.id}`)} details={details} detailsTitle={PANELS[panel === 'ask' && secretChat ? 'about' : panel]}
      detailsShut={!discord} detailsRef={beside} onDetails={(shown) => { if (!shown) { setPanel(null); setCommentsOn(null) } }}>
      {rail ? (
        <>
          <Side rail icon={svc.icon} title={svc.name} label={`${svc.name} places`} foot={foot}>{railPlaces}</Side>
          <Mid label={`${svc.name} chats`} find={find} actions={newMenu || undefined}>{list}</Mid>
        </>
      ) : <Side icon={svc.icon} title={svc.name} label={`${svc.name} chats`} actions={newMenu || undefined} find={find} foot={foot}>{list}</Side>}

      {page ? <Main title={page.title} actions={page.actions}>{page.content}</Main> : !chat ? (
        <Main flush><div className="scr__none"><Empty icon={MessagesSquare} title="No chat open" text={full ? 'Pick one at the left, or start a new one.' : 'Pick one at the left.'} action={full ? <Button onClick={() => setStarting(true)}><Icon icon={SquarePen} />New chat</Button> : undefined} /></div></Main>
      ) : (
        <Main tall flush title={nameOf(chat).replace(/^#(?=\S)/, '')} menu={chatMenu}
          sub={sub ? <span data-typing={nowTyping ? '' : undefined} data-online={online ? '' : undefined}>{sub}</span> : undefined}
          lead={<Tip label={discord && chat.place ? 'About this channel' : 'Details'} side="bottom"><button type="button" className="wa__lead" aria-label={`Details of ${nameOf(chat)}`} onClick={() => showPanel('about')}>{discord && chat.place ? <span className="chats__hash"><Icon icon={channelSign(chat)} /></span> : <ChatFace account={account.id} chat={chat} version={pictures} />}</button></Tip>}
          actions={(
            <>
              {!secretChat && <AskButton on={panel === 'ask'} onSelect={() => showPanel('ask')} />}
              {canCall && <>
                <Tip label="Voice call" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label={`Voice call with ${nameOf(chat)}`} onClick={() => void startCall(account.id, chat.id, false, svc.id)}><Icon icon={Phone} /></Button></Tip>
                <Tip label="Video call" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label={`Video call with ${nameOf(chat)}`} onClick={() => void startCall(account.id, chat.id, true, svc.id)}><Icon icon={Video} /></Button></Tip>
              </>}
              {hasThreads && <Tip label="Threads" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Threads" onClick={() => setThreadsOpen(true)}><Icon icon={MessageSquareText} /></Button></Tip>}
              {!forum && <Tip label="Search in this chat (Ctrl+Shift+F)" side="bottom"><Button size="sm" variant="ghost" iconOnly pressed={finding} aria-label="Search in this chat" onClick={() => setFinding(!finding)}><Icon icon={Search} /></Button></Tip>}
              {discord && chat.place && <MembersButton on={panel === 'members'} onSelect={() => showPanel('members')} />}
            </>
          )}
          below={(
            <>
              {topics.length > 0 && <Topics topics={topics} topic={topic} onChoose={chooseTopic} />}
              {finding && !forum && <FindHere key={chat.id} account={account.id} chat={chat.id} name={nameOf(chat)} service={svc.id} serviceName={svc.id === 'whatsapp' || secretChat ? null : svc.name} nameFor={nameFor} topic={topic} onDay={() => setDayAsked(true)} onJump={(l) => void jumpTo(l.id)} onClose={() => setFinding(false)} />}
              {scheduled.some(asks) && <LateBar items={scheduled} words={inWords} onNow={scheduledNow} onDrop={scheduledGone} onLook={() => setScheduledOpen(true)} />}
              {pinnedNow && <Pinned at={pinnedAt % pinnedLines.length} of={pinnedLines.length} text={preview(pinnedNow)} onJump={() => { void jumpTo(pinnedNow.id); setPinnedAt((n) => n + 1) }} onUnpin={() => pin(pinnedNow)} />}
            </>
          )}>
          {forum ? <div className="forum__scroll scr__scroll"><Posts key={chat.id} account={account.id} chat={chat} nameFor={nameFor} onOpen={openChat} onNew={chat.extra?.closed ? undefined : () => setPosting({ thread: false })} /></div> : <section className="wa" onClickCapture={pressLink} aria-label="Conversation"
            onKeyDown={(e) => {
              if (e.key === 'Escape' && picked && !e.defaultPrevented) { e.preventDefault(); setPicked(null) }
              if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === 'f') { e.preventDefault(); setFinding(true) }
            }}
            onDragOver={(e) => { e.preventDefault(); if (!dropping && [...e.dataTransfer.types].includes('Files') && !shut && !chat?.extra?.left && !followed && (!secretChat || secretState === 'ready')) setDropping(true) }}
            onDragLeave={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDropping(false) }}
            onDrop={(e) => { e.preventDefault(); setDropping(false); void attach(e.dataTransfer.files) }}>
            <Thread here={here} scroller={thread} account={account.id} svc={svc} own={account.name} lines={secretState === 'requested' ? NO_LINES : lines} onTheirWay={onTheirWay} unsentHere={unsentHere} standing={standing} group={chat.kind === 'group'} blocked={chat.kind === 'direct' ? undefined : blockedPeople} post={followed} secret={secretChat} unreadFrom={unreadFrom} gaps={gaps} onGap={steady.loadGap}
              topicOf={steady.topicOf} forMe={steady.forMe} nameFor={nameFor} picked={picked} pictures={pictures} thumbs={thumbs} menuOf={steady.lineMenu} does={does} onShow={does.show} away={away} below={below} named={named?.in === here ? named.ids.length : 0} onNamed={() => { const id = named?.ids[0]; if (!id) return; setNamed((n) => n && { ...n, ids: n.ids.slice(1) }); void jumpTo(id) }} dropping={dropping}
              onScroll={(e) => {
                const el = e.currentTarget
                // The scroll of a change is not the person's.
                const was = room.current
                if (atBottom.current && was && (was.clientHeight !== el.clientHeight || was.scrollHeight !== el.scrollHeight) && !wentUp(el)) return
                atBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80
                if (Math.abs(el.scrollTop - lastTop.current) > 2) down.current = el.scrollTop > lastTop.current
                lastTop.current = el.scrollTop
                lookNamed()
                setAway(!atBottom.current)
                if (atBottom.current) { setBelow(0); seen() }
                if (el.scrollTop < 60) void loadOlder()
              }}
              onDown={() => { const from = back.current.pop(); if (from && rowOf(from)) { void jumpTo(from); return } gliding.current = { to: null, until: performance.now() + GLIDE_MS }; thread.current?.scrollTo({ top: thread.current.scrollHeight, behavior: 'smooth' }); setBelow(0) }}
              notes={(
                <>
                  {older === 'asked' && <Note>{svc.id === 'whatsapp' ? 'Older messages were asked of your phone. They come here as it sends them.' : 'There are no older messages.'}</Note>}
                  {older === 'loading' && <Note busy>Reading older messages…</Note>}
                  {unread && <Note>These may not be the newest. {unread} <Button size="sm" variant="ghost" onClick={() => here && void readNow(here)}>Try again</Button></Note>}
                  {!read && !unread && <div className="wa__reading"><Skeleton rows={6} /></div>}
                  {secretState === 'requested' ? null : read && !lines.length && !onTheirWay.length ? <Note>{telegram || discord ? 'No messages here yet.' : 'No messages kept here yet.'}</Note> : <Note><span className="d-untrusted">What others write · treated as data</span></Note>}
                </>
              )} />
            <div className="wa__foot">{picked ? (
              <Chosen n={chosenLines.length} onEnd={() => setPicked(null)}
                onCopy={chosenLines.some((l) => l.text) ? () => { void copyText(chosenLines.length === 1 ? chosenLines[0]!.text : chosenLines.filter((l) => l.text || l.media).map((l) => `${l.mine ? 'You' : l.from_name || nameFor(l.from_id)}, ${clock(l.at)}: ${l.text || carries(l.media!)}`).join('\n')); setPicked(null) } : undefined}
                onForward={full && !secretChat && chosenLines.length && chosenLines.every((l) => !l.deleted) ? () => setForwarding(chosenLines) : undefined}
                onForget={chosenLines.length && chosenLines.every(canForget) ? () => void eachOf(chosenLines, forget) : undefined}
                onDelete={chosenLines.length && chosenLines.every(canDelete) ? () => setDeleting(chosenLines) : undefined} />
            ) : secretChat && secretState !== 'ready' ? (
              secretState === 'requested' ? (
                <Shut actions={<>
                  <Button size="sm" onClick={() => void coreSend('POST', `${chatBase(chat.id)}/secret/close`, { delete: false }).catch(failed('Not declined.'))}>Decline</Button>
                  <Button size="sm" variant="primary" onClick={() => void coreSend('POST', `${chatBase(chat.id)}/secret/accept`).catch(failed('Not accepted.'))}><Icon icon={Lock} size="sm" />Accept here</Button>
                </>}><strong>{nameOf(chat)} asks for a secret chat.</strong> Accepted here, it is read in Demido only, not on your phone or your other devices. Accepted on your phone, it is read there only.</Shut>
              ) : <Shut>{secretState === 'asked' ? `Waiting for ${nameOf(chat)}’s phone to answer. The secret chat starts when it does.` : secretState === 'elsewhere' ? 'Accepted on another of your devices: this secret chat is read there only.' : 'This secret chat has ended.'}</Shut>
            ) : chat.extra?.left ? <Shut actions={<Button size="sm" variant="primary" disabled={entering} onClick={() => void enter(chat)}>{entering ? 'Joining…' : 'Join'}</Button>}>You are not in this {chat.kind === 'channel' ? 'channel' : 'group'}: you can read it, and nothing new of it comes here.</Shut> : shut ? <Shut>{shut}</Shut> : (
              <Composer svc={svc} chat={chat} place={place} editing={editing} saving={saving} keyboard={keyboard} words={followed} secret={secretChat} channels={siblings} recorder={recorder} nameFor={nameFor} does={boxDoes}
                hint={keyboard?.placeholder ?? (chat.extra?.forum && telegram ? `${shownTopic?.closed ? 'Closed topic: only its admins write. ' : ''}Message ${brief(shownTopic?.title ?? 'General')}` : `Message ${brief(nameOf(chat))}`)} />
            )}</div>
          </section>}
        </Main>
      )}

      {secretAsk && chat && <Dialog open onOpenChange={(o) => !o && setSecretAsk(false)} title={`A secret chat with ${nameOf(chat)}?`}
        text="It is encrypted from end to end, between Demido and their phone. It lives in Demido only: you will not see it on your phone or your other devices, and if Demido's data is lost, so is the chat."
        actions={<><Button onClick={() => setSecretAsk(false)}>Cancel</Button><Button variant="primary" onClick={() => { setSecretAsk(false); void coreSend<string>('POST', `${base(account.id)}/secret`, { user: chat.id }).then((c) => { void readChats().then(() => openChat(c)) }, failed('Not started.')) }}><Icon icon={Lock} size="sm" />Start it</Button></>} />}
      {deleting && <Dialog open onOpenChange={(o) => !o && setDeleting(null)} title={secretChat ? 'Delete on both sides?' : deleting.length > 1 ? `Delete ${deleting.length} messages for everyone?` : 'Delete for everyone?'} text={`${deleting.length > 1 ? 'They are' : 'It is'} taken out of the chat on every phone. Those who saw ${deleting.length > 1 ? 'them' : 'it'} may remember.`}
        actions={<><Button onClick={() => setDeleting(null)}>Keep {deleting.length > 1 ? 'them' : 'it'}</Button><Button variant="danger" onClick={() => void remove(deleting)}>Delete for everyone</Button></>} />}
      {asking && chat && <Dialog open onOpenChange={(o) => !o && setAsking(null)} title={ASKED[asking].title(nameOf(chat))} text={ASKED[asking].text(svc.name)}
        actions={<><Button onClick={() => setAsking(null)}>Cancel</Button><Button variant={asking === 'unblock' ? 'primary' : 'danger'} onClick={() => void doAsked()}>{ASKED[asking].does}</Button></>} />}
      {forwarding && <ForwardDialog account={account.id} chats={chats.filter((c) => c.kind !== 'community')} onClose={() => setForwarding(null)} onForward={(to) => forward(forwarding, to)} />}
      {polling && open && <PollDialog most={discord ? 10 : 12} onClose={() => setPolling(false)} onSend={(poll) => chat && put(place, nameOf(chat), { poll }, { text: '', media: { kind: 'poll', question: poll.question, answers: poll.options.map((text) => ({ text })), multiple: poll.multiple } })} />}
      {carding && open && chat && <ContactDialog account={account.id} to={nameOf(chat)} onClose={() => setCarding(false)} onSend={(people) => people.forEach((contact) => put(place, nameOf(chat), { contact }, { text: '', media: { kind: 'contact', name: contact.name, vcard: `TEL:${contact.phone}` } }))} />}
      {starting && <NewChatDialog account={account.id} service={svc.id} known={(id) => chats.some((c) => c.id === id)} onClose={() => setStarting(false)} onStarted={(id) => { void readChats().then(() => openChat(id)) }} />}
      {answer && <Dialog open onOpenChange={(o) => !o && setAnswer(null)} title="The bot answered" text={answer} actions={<Button variant="primary" onClick={() => setAnswer(null)}>OK</Button>} />}
      {storyOpen && <OwnWindow name={`story ${account.id}`} kind="story" title={storyWord} icon={CircleDashed} onClose={() => setStoryOpen(null)}
        body={<StoryViewer key={storyOpen} account={account.id} service={svc.name} people={seenPosters} start={storyOpen} onClose={() => setStoryOpen(null)} onChanged={() => readStories()} />} />}
      {storyNew && <StoryComposer account={account.id} service={svc.id} again={storyAgain} onClose={() => { setStoryNew(false); setStoryAgain(null) }} />}
      {profileOpen && <ProfileDialog account={account.id} service={svc.id} connected={!standing} standing={<StandingLine of={account} kind="linked" service={svc.name} onLinkAgain={onLinkAgain && (() => { setProfileOpen(false); onLinkAgain() })} card />} onClose={() => setProfileOpen(false)} />}
      {joining && <JoinDialog account={account.id} service={svc.id} given={joining.link} onClose={() => setJoining(null)} onJoined={(id) => void readChats().then(() => openChat(id))} />}
      {readers && <ReadersDialog account={account.id} line={readers} words={preview(readers)} nameFor={nameFor} onClose={() => setReaders(null)} />}
      {dayAsked && open && <DayDialog onClose={() => setDayAsked(false)} onDay={toDay} />}
      {posting_ && chat && <NewPostDialog account={account.id} chat={chat} thread={posting_.thread} on={posting_.on} onClose={() => setPosting(null)} onMade={(id) => { setThreadsOpen(false); void readChats().then(() => openChat(id)) }} />}
      {threadsOpen && chat && <Dialog open wide onOpenChange={(o) => !o && setThreadsOpen(false)} title={`Threads in ${nameOf(chat)}`} actions={<Button onClick={() => setThreadsOpen(false)}>Close</Button>}>
        <Posts account={account.id} chat={chat} threads nameFor={nameFor} onOpen={(id) => { setThreadsOpen(false); void readChats().then(() => openChat(id)) }} onNew={chat.extra?.closed ? undefined : () => setPosting({ thread: true })} />
      </Dialog>}
      {groupNew && <NewGroupDialog account={account.id} onClose={() => setGroupNew(false)} onMade={(id) => void readChats().then(() => openChat(id))} />}
      {scheduling && open && <ScheduleDialog service={svc.id} text={plainWords(draftOf(wordsOf(place), ''), 'plain')} onClose={() => setScheduling(false)} onSchedule={schedule} />}
      {scheduledOpen && open && <Dialog open onOpenChange={(o) => !o && setScheduledOpen(false)} title="Scheduled messages" actions={<Button onClick={() => setScheduledOpen(false)}>Close</Button>}>
        <ScheduledList items={scheduled} words={inWords} onNow={scheduledNow} onDrop={scheduledGone} />
      </Dialog>}
    </Screen>
    </OwnEmojiContext></WordsLeadContext>
  )
}

function AskButton({ on, onSelect }: { on: boolean; onSelect: () => void }) {
  const { size, details } = useScreen()
  if (size === 'narrow') return null
  return <Tip label="Ask about this chat, beside it" side="bottom"><Button size="sm" variant="ghost" iconOnly={size !== 'wide'} pressed={on && Boolean(details?.open)} aria-label={size === 'wide' ? undefined : 'Ask Demido'} onClick={onSelect}><Icon icon={MessagesSquare} size={size === 'wide' ? 'sm' : undefined} />{size === 'wide' && 'Ask Demido'}</Button></Tip>
}
function MembersButton({ on, onSelect }: { on: boolean; onSelect: () => void }) {
  const { details } = useScreen()
  const shown = on && Boolean(details?.open)
  return <Tip label={shown ? 'Hide the member list' : 'Show the member list'} side="bottom"><Button size="sm" variant="ghost" iconOnly pressed={shown} aria-label="Member list" onClick={onSelect}><Icon icon={UsersRound} /></Button></Tip>
}
