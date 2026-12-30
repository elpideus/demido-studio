/* The person's messages that are on their way, or did not go: shown in their chat from the moment they are sent, until
   the chat itself has them.

   Each has a key of its own, made once and given with every try: the core sends what has that key once, however often it
   is asked, and answers what became of it. So trying again is always safe, also when the first answer was lost. A
   message ends in one of three ways, and they are never mixed up: it went (and is a line of the chat from then on); it
   did not go (it stays here, with why); or it is not known (the connection broke while it went).

   They are kept in this browser, each under its own name, until they went or the person deletes them: leaving the chat
   or closing the window loses none. Several windows of one browser show the same ones, and one of them sends: the one it
   was written in, or, once that is closed, another. What one place is sent goes in the order it was written: after one
   that did not go, those behind it wait for it. */
import { create } from 'zustand'
import { announce } from '@/data/announce'
import { CoreProblem, coreSend, onCoreEvent, onMissed, problemOf } from '@/data/core'
import { back, draftNames, draftOf, dropDraft, setDraft } from '@/data/drafts'
import { freshId } from '@/data/ids'
import { change, known, readAll, refresh, shownKeys } from '@/data/read'
import { dismissToast, toast, useToasts } from '@/data/toasts'
import { changeWaiting, inChat, linesKey, listKey, picksOf, replyOf, storiesKey, wordsOf, type Place } from './box'
import { api, type Media } from './carried'
import type { Line } from './chat'
import type { Pending } from './files'
import { fileOf, forgetFile, forgetOthers, keepFile } from './kept-files'
import { NO_PICKS, type Pick } from './marks'
import type { Entity } from './words'

/** How a message is shown while it is not a line of the chat. */
export interface Look { text: string; media: Media | null; forwarded?: boolean; quote?: { who: string; text: string } | null
  /** Where what it carries can be seen: a message that has it already, or a sticker's or a GIF's own address. */
  of?: { chat: string; id: string }; src?: string
  /** The files after its first, where several go in one message. */
  more?: Media[]
  /** Its formatting and who it names, as the chat will show them; and as it was written, to go back in the box. */
  entities?: Entity[]; mentions?: string[]; said?: string; picks?: Pick[] }

/** What the core is told of a file, and its upload once it has it. */
type Given = Omit<Pending, 'file' | 'preview'> & { name: string; mime?: string; upload?: string }

export interface Unsent extends Place {
  key: string
  what: 'message' | 'comment' | 'story'
  /** Who it goes to, for a notice. */
  name: string
  /** What the core is asked, the same at every try. */
  path: string
  body: Record<string, unknown>
  file: Given | null
  /** Further files of the same message: an album in Telegram, up to ten files in Discord. */
  more?: Given[]
  look: Look
  /** What it answers, to have it back in the box. */
  reply: Line | null
  at: number
  /** When the person last asked for it to be sent. */
  asked: number
  /** `queued`: it goes after what goes now. `sending`: the core was asked. */
  state: 'queued' | 'sending' | 'failed' | 'unknown'
  why: string | null
  code: string | null
  /** Not tried itself: the one before it did not go. */
  behind: boolean
  /** A try of it may have arrived: whatever becomes of the next one, it is not certain that it did not. */
  maybe: boolean
  /** The window that sends it. */
  by: string
  /** When the core was first asked, and the newest line its chat had then. */
  began: number | null
  after: string | null
  /** The key the core's news names it by, where that is not its own. */
  told: string
  /** The line it became, while the chat is read again. */
  became: string | null
}

/** Until this long after it was sent, a message goes on by itself once what was in its way is gone: the connection is
    back, the page was read again. Later than that it may not be meant any more, and the person is asked. */
export const FRESH_MS = 10 * 60_000
const PLACE = 'demido.unsent.'
/** This window, among those of this browser. */
const ME = freshId()
const NOT_KNOWN = 'It is not known whether this arrived. Look in the chat before you send it again.'
const CLOSED = 'The window was closed before this was sent.'

export const useUnsent = create<Record<string, Unsent>>(() => ({}))
const all = () => Object.values(useUnsent.getState())
const active = (i: Unsent) => i.state === 'queued' || i.state === 'sending'
export const fresh = (i: Unsent) => Date.now() - i.asked < FRESH_MS
/** What is sent one after another: a chat, a topic of one, the comments of a post. */
const spotOf = (p: Place) => `${p.account}/${p.chat}/${p.topic ?? ''}/${p.post ?? ''}`
const inSpot = (spot: string) => all().filter((i) => spotOf(i) === spot).sort((a, b) => a.at - b.at)

/* ───────── kept ───────── */

function write(key: string, item: Unsent | null) {
  try {
    if (item) localStorage.setItem(PLACE + key, JSON.stringify(item))
    else localStorage.removeItem(PLACE + key)
  } catch {
    toast('This browser has no room to keep a message that is on its way. Keep this page open until it is sent.', undefined, 'task-failed')
  }
}
const hold = (key: string, item: Unsent | null) => useUnsent.setState((s) => { const { [key]: _, ...rest } = s; return item ? { ...rest, [key]: item } : rest }, true)
function set(key: string, now: Partial<Unsent>) {
  const was = useUnsent.getState()[key]
  if (!was) return
  const item = { ...was, ...now }
  hold(key, item)
  write(key, item)
}
/** The name one of its files is kept under in this browser: the first has the message's own. */
export const nth = (key: string, n: number) => (n ? `${key}#${n}` : key)
/** Lets go of it: it went, or the person deleted it. */
export function letGo(key: string) {
  unsay(key)
  const { more } = useUnsent.getState()[key] ?? {}
  hold(key, null)
  write(key, null)
  forgetFile(key)
  more?.forEach((_, n) => forgetFile(nth(key, n + 1)))
}

/* ───────── shown ───────── */

/** The chats being looked at, by account: whether one is, and how to go to another. */
const looking = new Set<{ account: string; at: (i: Unsent) => boolean; go: (chat: string) => void }>()
export function lookedAt(who: { account: string; at: (i: Unsent) => boolean; go: (chat: string) => void }) {
  looking.add(who)
  return () => { looking.delete(who) }
}
const noticed = new Map<string, string>()
/** Says that a message did not go: beside it where the person is looking at it, and otherwise in a notice. */
function say(item: Unsent) {
  const words = item.state === 'unknown'
    ? `It is not known whether ${item.what === 'story' ? 'what you posted' : `your message to ${item.name}`} arrived. Look before you send it again.`
    : `${item.what === 'story' ? 'Not posted.' : `Not sent to ${item.name}.`} ${item.why ?? ''}`.trim()
  const here = [...looking].filter((l) => l.account === item.account)
  if (here.some((l) => l.at(item))) { announce(words); return }
  // The core is only away for a moment, which the window says itself; it is asked as soon as it is back.
  if (item.code === 'no_answer') return
  noticed.set(item.key, words)
  toast(words, here.length && item.what !== 'story' ? { label: 'Look', run: () => here[0].go(item.chat) } : undefined, 'task-failed')
}

/** It went after all, or is gone: what was said of it is no longer so. */
function unsay(key: string) {
  const words = noticed.get(key)
  if (!noticed.delete(key) || [...noticed.values()].includes(words!)) return
  for (const t of useToasts.getState().toasts) if (t.text === words) dismissToast(t.id)
}

/** The addresses of the files that went from here, so that what the person sent is not fetched back to be shown. */
const own = new Map<string, string>()
const OWN_MOST = 40
export const ownFile = (account: string, chat: string, id: string) => own.get(`${account}/${chat}/${id}`)
function keepShown(item: Unsent, id: string) {
  void fileOf(item.key).then((file) => {
    if (!file || item.what !== 'message') return
    own.set(`${item.account}/${item.chat}/${id}`, URL.createObjectURL(file))
    for (const [old, url] of own) { if (own.size <= OWN_MOST) break; own.delete(old); URL.revokeObjectURL(url) }
  })
}

/** A text as far as a service's formatting leaves it the same: `*so*` is written, and "so" comes back in bold. */
const bare = (text: string) => text.replace(/[*_~`|\s]|\]\([^)]*\)|\[/g, '')
/** What of these is not a line of the chat yet. A message's own echo may be in the chat before the core has answered:
    then the line is shown, and not the message on its way beside it. Each line stands for one message. */
export function apart(items: Unsent[], lines: Line[]): Unsent[] {
  if (!items.length) return items
  const at = new Map(lines.map((l, i) => [l.id, i]))
  const taken = new Set<string>()
  return items.filter((i) => {
    if (i.became) return !at.has(i.became)
    if ((i.state !== 'sending' && i.became === null) || i.began === null) return true
    const newest = i.after === null ? undefined : at.get(i.after)
    // A sticker or a GIF chosen here may come as another kind of thing (Discord's GIFs are links).
    const alike = (l: Line) => Boolean(i.look.src) || ((l.media?.kind ?? null) === (i.look.media?.kind ?? null) && bare(l.text) === bare(i.look.text))
    const line = lines.find((l, n) => l.mine && !l.deleted && !taken.has(l.id) && (newest === undefined ? l.at >= i.began! - 5000 : n > newest) && alike(l))
    if (line) taken.add(line.id)
    return !line
  })
}

/* ───────── sent ───────── */

/** It went, and is a line of its chat: there it is, and here no more. `line`: as the core answered it. */
async function landed(key: string, id: string | null, line: Line | null) {
  const item = useUnsent.getState()[key]
  if (!item || item.became !== null) return
  if (id) keepShown(item, id)
  if (line) {
    // At once, so that there is no moment without it.
    const add = (was: Line[] | undefined) => (was?.some((l) => l.id === line.id) ? was : was && [...was, line])
    for (const shown of item.post ? [linesKey(item)] : shownKeys(`${inChat(item.account, item.chat)}lines/`)) {
      if (item.post || shown === linesKey(item) || shown === linesKey({ ...item, topic: null })) change<Line[]>(shown, add)
    }
  }
  set(key, { became: id ?? '' })
  refresh(listKey(item.account))
  if (item.what === 'story') await readAll(storiesKey(item.account))
  else {
    // The comments are asked of Telegram each time: not for one that is there already.
    if (item.post && !line) await readAll(linesKey(item))
    // The post says how many comments it has.
    if (item.post) refresh(`${inChat(item.account, item.chat)}lines/`)
    else await readAll(`${inChat(item.account, item.chat)}lines/`)
  }
  letGo(key)
}

/** Whether the core may have done what it was asked: it says so itself, there was no answer at all, or the answer was not
    the core's own (of something between here and it). */
export const lost = (e: unknown) => e instanceof CoreProblem && (e.code === 'not_known' || e.status === 0 || (!e.code && e.status >= 500))

function notGone(key: string, e: CoreProblem | Error) {
  const code = e instanceof CoreProblem ? e.code : null
  const { maybe } = useUnsent.getState()[key]
  if (code === 'not_known') set(key, { state: 'unknown', code, why: NOT_KNOWN, maybe: true })
  else if (lost(e)) set(key, { state: 'unknown', code: 'no_answer', why: NOT_KNOWN, maybe: true })
  // What came of this try is certain, and the one before it is still not: the core may refuse one before it looks
  // whether it went already.
  else if (maybe) set(key, { state: 'unknown', code, why: `${e.message} It is still not known whether the first try arrived. Look in the chat.` })
  else set(key, { state: 'failed', code, why: e.message })
}

const pause = (ms: number) => new Promise((r) => setTimeout(r, ms))

/** Gives the core a message's files, those it does not have. `false`: one could not be given, so the message did not go, for
    certain. */
async function give(key: string, again = false): Promise<boolean> {
  const item = () => useUnsent.getState()[key]
  for (let n = 0; n <= (item()?.more?.length ?? 0); n++) {
    const { account, file, more } = item()
    if (!again && (n ? more![n - 1]! : file!).upload) continue
    const kept = await fileOf(nth(key, n))
    if (!kept) { notGone(key, new Error('This browser no longer has its file. Add it again.')); return false }
    try {
      const res = await fetch(api(`/linked/${encodeURIComponent(account)}/uploads`), { method: 'POST', body: kept, headers: { 'content-type': 'application/octet-stream' } }).catch(() => { throw new Error('Demido is not answering.') })
      if (!res.ok) throw await problemOf(res)
      const { upload } = (await res.json()) as { upload: string }
      // Deleted while its file was on the way.
      const now = item()
      if (!now) return false
      set(key, n ? { more: now.more!.map((f, i) => (i === n - 1 ? { ...f, upload } : f)) } : { file: { ...now.file!, upload } })
    } catch (e) {
      const [code, why] = [e instanceof CoreProblem ? e.code : 'unreachable', (e as Error).message]
      // The message itself was not asked for: this is never "not known", unless an earlier try was.
      if (item()?.maybe) notGone(key, new CoreProblem(why, code, 400))
      else set(key, { state: 'failed', code, why })
      return false
    }
  }
  return true
}

/** One message, given to the core. `true`: it went. */
async function deliver(key: string): Promise<boolean> {
  const item = () => useUnsent.getState()[key]
  // The core keeps a file it was given for some days only: given again once, when a later try finds it gone.
  const { file, more = [] } = item()
  let given = !file || [file, ...more].some((f) => !f.upload)
  if (file && given && !(await give(key))) return false
  for (;;) {
    const now = item()
    if (!now) return true
    if (now.became !== null) return true
    if (now.began === null) set(key, { began: Date.now(), after: known<Line[]>(linesKey(now))?.at(-1)?.id ?? null })
    try {
      const answer = await coreSend<unknown>('POST', now.path, { ...now.body, file: now.file ? item()?.file ?? now.file : undefined, more: now.more?.length ? item()?.more ?? now.more : undefined, key })
      const line = answer && typeof answer === 'object' && 'chat' in answer && 'id' in answer && now.what !== 'story' ? (answer as Line) : null
      await landed(key, line?.id ?? null, line)
      return true
    } catch (e) {
      // The news may have said that it went before the answer did not come.
      if (!item() || item().became !== null) return true
      const code = e instanceof CoreProblem ? e.code : null
      if (code === 'invalid' && !given) {
        given = true
        if (!(await give(key, true))) return false
        continue
      }
      if (code !== 'busy') { notGone(key, e as Error); return false }
      // The core is at it already (another window asked, or this one before it was read again): it is asked what became
      // of it, until it knows.
      if (Date.now() - (item().began ?? 0) > FRESH_MS) { set(key, { state: 'unknown', code: 'not_known', why: NOT_KNOWN, maybe: true }); return false }
      await pause(3000)
    }
  }
}

const running = new Set<string>()
/** Sends what waits in one place, one after another. */
async function run(spot: string) {
  if (running.has(spot)) return
  running.add(spot)
  for (;;) {
    const next = inSpot(spot).find((i) => i.state === 'queued' && i.by === ME)
    if (!next) break
    set(next.key, { state: 'sending', behind: false, why: null, code: null })
    if (await deliver(next.key)) continue
    // Sent now, those written after it would come before what they follow.
    for (const i of inSpot(spot)) if (i.state === 'queued' && i.by === ME && i.at > next.at) set(i.key, { state: 'failed', behind: true, code: null, why: null })
    const item = useUnsent.getState()[next.key]
    if (item) say(item)
  }
  running.delete(spot)
}

let last = 0
/** What to send: everything of a message but what is only known once it goes. */
export type Outgoing = Omit<Unsent, 'key' | 'at' | 'asked' | 'state' | 'why' | 'code' | 'behind' | 'maybe' | 'by' | 'began' | 'after' | 'told' | 'became' | 'file' | 'more'> & { told?: (key: string) => string; file?: Pending | null; more?: Pending[] }

const given = (f: Pending): Given => ({ kind: f.kind, name: f.file.name, mime: f.file.type || undefined, seconds: f.seconds, width: f.width, height: f.height, thumb: f.thumb, waveform: f.waveform })

/** Sends a message: it is in its chat from this moment. */
export function sendOut(out: Outgoing) {
  listen()
  const { told, file, more = [], ...rest } = out
  const key = freshId()
  // Written one after another within a millisecond, they still have an order.
  last = Math.max(Date.now(), last + 1)
  const item: Unsent = {
    ...rest, key, at: last, asked: Date.now(), state: 'queued', why: null, code: null, behind: false, maybe: false, by: ME, began: null, after: null, became: null, told: told?.(key) ?? key,
    file: file ? given(file) : null, ...(more.length ? { more: more.map(given) } : {}),
  }
  hold(key, item)
  write(key, item)
  if (file) keepFile(key, file.file)
  more.forEach((f, n) => keepFile(nth(key, n + 1), f.file))
  void run(spotOf(item))
}

/** Tries one again, with the key it had, and after it those that only waited for it. `asked`: by the person, now. */
export function tryAgain(key: string, asked = true) {
  const item = useUnsent.getState()[key]
  if (!item || active(item)) return
  listen()
  unsay(key)
  const again: Partial<Unsent> = { state: 'queued', by: ME, behind: false, why: null, code: null, ...(asked ? { asked: Date.now() } : {}) }
  const spot = inSpot(spotOf(item))
  // One that did not go starts anew; one that may have arrived is still looked for from its first try on.
  set(key, item.state === 'failed' ? { ...again, began: null, after: null } : again)
  for (const next of spot.slice(spot.findIndex((i) => i.key === key) + 1)) {
    if (!next.behind) break
    set(next.key, again)
  }
  void run(spotOf(item))
}

/** The one that this waits for, if that is still there. */
export const waitsFor = (item: Unsent, others: Unsent[]) => (item.behind ? others.find((i) => i.key !== item.key && i.at < item.at && spotOf(i) === spotOf(item)) : undefined)

/** Puts what did not go back in the box it was written in: its words, its file, and what it answers. */
export async function putBack(key: string) {
  const item = useUnsent.getState()[key]
  if (!item || item.state !== 'failed') return
  const files = item.file ? await Promise.all([item.file, ...(item.more ?? [])].map(async (f, n) => ({ said: f, file: await fileOf(nth(key, n)) }))) : []
  const said = item.look.said ?? item.look.text
  if (said.trim()) setDraft(wordsOf(item), '', (since) => back(said, since))
  if (item.look.picks?.length) setDraft(picksOf(wordsOf(item)), NO_PICKS, (now) => [...now, ...item.look.picks!.filter((p) => !now.some((n) => n.at === p.at))])
  if (item.reply) setDraft<Line | null>(replyOf(item), null, (now) => now ?? item.reply)
  const waiting = files.flatMap(({ said: { upload: _, name: _name, mime: _mime, ...known }, file }): Pending[] => (file ? [{ ...known, file, preview: file.type.startsWith('image/') || file.type.startsWith('video/') ? URL.createObjectURL(file) : undefined }] : []))
  if (waiting.length) changeWaiting(wordsOf(item), (was) => [...waiting, ...was])
  letGo(key)
}

/* ───────── settled by news, and gone on with ───────── */

/** Something that was in the way is gone: what did not go for that reason is tried again, if it was just written. */
function goOn(which: (i: Unsent) => boolean) {
  // Each in its turn: those of one place go one after another, however many are asked for.
  for (const i of all().sort((a, b) => a.at - b.at)) if (!active(i) && !i.behind && fresh(i) && which(i)) tryAgain(i.key, false)
}

let listening = false
function listen() {
  if (listening) return
  listening = true
  const named = (account: string | null, key: unknown) => all().find((i) => i.account === account && i.told === key)
  onCoreEvent('linked.message', (e) => {
    const item = e.data.key ? named(e.subject, e.data.key) : undefined
    if (!item) return
    // A comment is read from Telegram, which may not list it yet: its answer, on its way here, has the comment itself.
    if (item.post && item.state === 'sending' && item.by === ME) return
    const next = inSpot(spotOf(item)).find((i) => i.behind && i.at > item.at)
    void landed(item.key, String(e.data.id), null).then(() => { if (next && item.state !== 'sending' && fresh(next)) tryAgain(next.key, false) })
  })
  onCoreEvent('linked.not_known', (e) => {
    const item = named(e.subject, e.data.key)
    if (item?.state === 'sending') set(item.key, { state: 'unknown', code: 'not_known', why: NOT_KNOWN, maybe: true })
  })
  onCoreEvent('linked.not_sent', (e) => {
    const item = named(e.subject, e.data.key)
    if (!item || item.state === 'queued') return
    set(item.key, { state: 'failed', code: null, why: 'It did not arrive after all.', maybe: false })
    say(useUnsent.getState()[item.key])
  })
  onCoreEvent('linked.connection', (e) => { if (e.data.state === 'connected') goOn((i) => i.account === e.subject && i.code === 'unreachable') })
  // The core is back: it knows what became of what it was asked.
  onMissed(() => goOn((i) => i.code === 'no_answer' || i.code === 'unreachable'))
}

/** Messages a window had on their way, when it is there no more: they go on here, or the person is asked. */
function takeOver(from: string) {
  for (const i of all()) {
    if (i.by !== from || !active(i)) continue
    set(i.key, { by: ME, ...(fresh(i) ? { state: 'queued', maybe: i.maybe || (i.state === 'sending' && i.began !== null) } : i.began === null ? { state: 'failed', why: CLOSED } : { state: 'unknown', code: 'no_answer', why: NOT_KNOWN, maybe: true }) })
    void run(spotOf(i))
  }
}
const watched = new Set<string>([ME])
/** Waits for another window to close: each holds a lock for as long as it is open. Where the browser has no locks (a
    page over plain http), a window that opens goes on with what it finds: asked twice, the core still sends once. */
function watch(window: string, found: boolean) {
  if (watched.has(window)) return
  if (navigator.locks) {
    watched.add(window)
    void navigator.locks.request(`demido-window-${window}`, () => takeOver(window))
  } else if (found) takeOver(window)
}

const parsed = (text: string | null): Unsent | null => { try { return text ? (JSON.parse(text) as Unsent) : null } catch { return null } }
/** What this browser kept of messages that did not go, from before this page was opened. */
export function begin() {
  const kept: Record<string, Unsent> = {}
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const name = localStorage.key(i)
      const item = name?.startsWith(PLACE) ? parsed(localStorage.getItem(name)) : null
      if (item) kept[item.key] = item
    }
  } catch { return }
  useUnsent.setState(kept, true)
  void forgetOthers((key) => { try { return localStorage.getItem(PLACE + key.split('#')[0]) !== null } catch { return true } })
  if (!all().length) return
  listen()
  for (const i of all()) {
    // It went, and the page closed before the chat was read again.
    if (i.became !== null) letGo(i.key)
    else if (active(i)) watch(i.by, true)
  }
}

if (typeof window !== 'undefined') {
  if (navigator.locks) void navigator.locks.request(`demido-window-${ME}`, () => new Promise(() => {}))
  begin()
  // Sent, tried again or deleted in another window of this browser.
  window.addEventListener('storage', (e) => {
    if (!e.key?.startsWith(PLACE)) return
    const key = e.key.slice(PLACE.length)
    const item = parsed(e.newValue)
    if (item) {
      listen()
      hold(key, item)
      if (active(item)) watch(item.by, false)
      return
    }
    const was = useUnsent.getState()[key]
    if (!was) return
    // It went, or was deleted. If it went, the chat is read first, so that it is not away for a moment.
    void readAll(was.what === 'story' ? storiesKey(was.account) : was.post ? linesKey(was) : `${inChat(was.account, was.chat)}lines/`).then(() => { hold(key, null); unsay(key) })
  })
}

/* ───────── an account linked again ───────── */

const NAMES = ['chat', 'named/chat', 'reply', 'comment', 'named/comment', 'comment-reply', 'story', 'key/later', 'key/story-key']
/** The account was linked anew and has another id: what was typed to its chats, and what did not go, is its own still. */
export function moveTo(from: string, to: string) {
  for (const kind of NAMES) {
    for (const name of draftNames(`${kind}/${from}/`)) {
      setDraft<unknown>(`${kind}/${to}/${name.slice(kind.length + from.length + 2)}`, null, (was: unknown) => was ?? draftOf<unknown>(name, null))
      dropDraft(name)
    }
  }
  for (const i of all()) {
    if (i.account !== from) continue
    // The core forgot what it was given for the old one: the file is given again.
    set(i.key, { account: to, path: i.path.replace(`/linked/${encodeURIComponent(from)}/`, `/linked/${encodeURIComponent(to)}/`), file: i.file && { ...i.file, upload: undefined }, ...(i.more ? { more: i.more.map((f) => ({ ...f, upload: undefined })) } : {}) })
  }
}
/** The person took the account out of Demido: what was typed there goes with it. */
export function forgetAccount(account: string) {
  for (const kind of NAMES) for (const name of draftNames(`${kind}/${account}/`)) dropDraft(name)
  for (const i of all()) if (i.account === account) letGo(i.key)
}
