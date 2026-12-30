/* What the Email screen shows and does, without how it looks: which mailbox and folder is open, its messages, the one being
   read, the ones chosen, the search; and what is changed on the server.

   What is open is in the window's address (`/email/<account>/<folder>?m=<message>`), so a window comes back where it was.
   `all` in the place of an account is every mailbox at once: a place is then a role (`inbox`), with a folder in each
   account. A place that begins with `~` is Demido's own: its drafts, what is put off, what is still to go, the people.
   Everything read is kept under a key that names its account and its folder (data/read.ts), so an answer that comes
   late is never shown in another's place. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { useLocation, useNavigate } from 'react-router'
import type { LucideIcon } from 'lucide-react'
import { AlarmClock, PenLine, SendHorizontal, Users } from 'lucide-react'
import { coreGet, coreSend, onCoreEvent } from '@/data/core'
import { change as changeKept, known, readNow, refresh, useRead } from '@/data/read'
import { setSetting, useSetting } from '@/data/settings'
import { dismissToast, toast } from '@/data/toasts'
import { open as openWindow } from '@/desktop/store'
import { moment, plural } from '@/ui/format'
import { useAsked, type Asked } from '@/ui/searched'
import type { Ask } from './asks'
import type { Account, KeptDraft } from './compose'
import { needsYou, OUTBOX, readOutbox, type OutMail } from './sent'
import { atOf, base, calledIn, iconOf, idOf, INBOX, inFolder, inRows, labelOf, messagePath, nameOf, ROLES, type At, type Folder, type Opened, type Row, type Summary } from './words'
import { ALL, draftsKey, keepTheRest } from './writing'

export { ALL }
/** Demido's own places, shown where a folder would be: its drafts, what is put off until later, what is still to go, the
    people. */
export const KEPT = '~drafts', SNOOZED = '~snoozed', OUT = '~outbox', PEOPLE = '~people'
const OWN: Record<string, { label: string; icon: LucideIcon }> = { [KEPT]: { label: 'Drafts', icon: PenLine }, [SNOOZED]: { label: 'Snoozed', icon: AlarmClock }, [OUT]: { label: 'Outbox', icon: SendHorizontal }, [PEOPLE]: { label: 'People', icon: Users } }

export interface Source { account: string; folder: string }
export interface Place {
  id: string; role: string | null; label: string; icon: LucideIcon; sources: Source[]
  /** How many are not read in it, as the servers count them. */
  unseen: number
  /** In how many of the folders above it that are listed too. */
  depth: number
  /** The one folder it is, of one account. */
  folder?: Folder
}
export type KeptHere = KeptDraft & { account: string }
export type Sort = 'newest' | 'oldest' | 'sender' | 'size'
export const SORTS: Record<Sort, string> = { newest: 'Newest first', oldest: 'Oldest first', sender: 'By sender', size: 'Largest first' }

/** How many of a folder's newest messages are read at a time, and how many each is shown by now: more, once older mail
    was asked for. Not in the list's key: it is the same list, further back. */
const PAGE = 50
const howFar = new Map<string, number>()
/** Whether the server has older messages than those listed, as it last said. */
const goesOn = new Map<string, boolean>()
/** The name a folder's newest messages are kept under. */
export const listKey = (s: Source) => `email/${s.account}/in/${s.folder}`
const keyOf = (sources: Source[]) => (sources.length === 0 ? null : sources.length === 1 ? listKey(sources[0]!) : `email/${ALL}/in/${JSON.stringify(sources.map((s) => [s.account, s.folder]))}`)
const many = (s: Source) => howFar.get(listKey(s)) ?? PAGE
/** Its folder's numbering is part of what it is: a number alone may be another message by now (DECISIONS Y27). */
export const openKey = (m: At) => `email/${m.account}/open/${m.folder}/${m.uid}${m.validity ? `/${m.validity}` : ''}`
/** The other messages of its conversation, in whatever folder they are. */
export const threadKey = (m: Summary) => `email/${m.account}/thread/${m.thread}`
export const sameMessage = (a: At, b: At) => idOf(a) === idOf(b) && (!a.validity || !b.validity || a.validity === b.validity)
/** When it stands in the list: one that was put off, from when it came back. */
const when = (m: Summary) => Math.max(m.date ?? 0, m.back_at ?? 0)
const newest = (a: Summary, b: Summary) => when(b) - when(a)
const readFolder = (s: Source, more = '') => coreGet<Summary[]>(`${base(s.account)}/messages${inFolder(s.folder)}${more}&many=${many(s)}`)
/** What is kept of these folders, as one list. One folder's own order is the core's. */
export const readList = async (sources: Source[]) => (sources.length === 1 ? readFolder(sources[0]!) : (await Promise.all(sources.map((s) => readFolder(s)))).flat().sort(newest))

/** The folders of every account, and why those of one could not be read. */
interface Boxes { of: Record<string, Folder[]>; wrong: Record<string, string> }
const INBOX_ONLY = [INBOX]
const NO_BOXES: Boxes = { of: {}, wrong: {} }
const NO_MAIL: Summary[] = []
const NO_KEPT: KeptHere[] = []
const NO_OUT: OutMail[] = []
const NOT_ONE: string[] = []
/** Each folder is counted by its server when an account is opened, and not again within this time unless it is asked for:
    the core follows what comes and what is done here by itself. */
const COUNTED_FOR = 5 * 60_000
const countedAt = new Map<string, number>()
const NONE: ReadonlySet<string> = new Set()

const unwrap = (s: string) => { try { return decodeURIComponent(s) } catch { return s } }
/** `/email/outbox` and `/email/people` are of no account: notices and other screens lead there. */
const placeIn = (path: string) => { const [, who, place] = /^\/email\/([^/]+)(?:\/([^/]+))?/.exec(path) ?? []; return who === 'outbox' || who === 'people' ? { who: null, place: `~${who}` } : who ? { who: unwrap(who), place: place ? unwrap(place).replace(/^inbox$/i, (s) => (who === ALL ? 'inbox' : s.toUpperCase())) : null } : null }
const pathOf = (who: string, place: string, m?: At) => `/email/${encodeURIComponent(who)}/${encodeURIComponent(place)}${m ? `?m=${encodeURIComponent(idOf(m))}${m.validity ? `&v=${m.validity}` : ''}` : ''}`

/** What a search gives, and how far it looked. */
interface Searched { mail: Summary[]; back_to: number | null; whole: boolean }

/** The same thing asked of each folder these messages are in: the server is asked once for each. */
const byFolder = (ms: Summary[]) => [...ms.reduce((all, m) => all.set(listKey(m), [...(all.get(listKey(m)) ?? []), m]), new Map<string, Summary[]>()).values()]
/** Some messages of one folder, as the core is told which. */
const these = (ms: Summary[]) => ({ folder: ms[0]!.folder, validity: ms[0]!.validity ?? null, uids: ms.map((m) => m.uid) })
/** What the core gives back of a move: enough to put them back. */
interface Moved { from: string; to: string; uids: number[]; validity: number | null; ids: string[]; count: number }
/** Where messages go: a folder of their account, or what one is for (`role:archive`), which the core finds or makes. */
export type To = Pick<Folder, 'name' | 'role'>
export const roleOf = (role: string): To => ({ name: `role:${role}`, role })

export function useMailbox(accounts: Account[]) {
  const navigate = useNavigate()
  const { pathname, search: query } = useLocation()
  const asked = placeIn(pathname)
  // `/email?q=<words>`, from the search across all of Demido: looked for in all the mail there is; `/email/<account>?q=`,
  // in all of that account's.
  const wanted = useAsked(['q'], asked ? undefined : `/email/${encodeURIComponent(accounts.length > 1 ? ALL : accounts[0]!.id)}`)
  const sought = wanted?.get('q')?.trim() || null
  const last = useSetting<string>('ui.email.who', ALL)
  const one = accounts.find((a) => a.id === (asked?.who ?? (sought || asked ? ALL : last))) ?? (accounts.length > 1 ? null : accounts[0]!)
  const who = one?.id ?? ALL
  const ids = (one ? [one] : accounts).map((a) => a.id).join()

  /* ───────── folders ───────── */
  const boxesKey = `email/${ALL}/folders/${accounts.map((a) => a.id).join()}`
  const { data: boxes = NO_BOXES, error: boxesError, again: readFolders } = useRead<Boxes>(boxesKey, async () => {
    const wrong: Record<string, string> = {}
    const all = await Promise.all(accounts.map(async (a) => {
      try {
        const got = await coreGet<Folder[]>(`${base(a.id)}/folders`)
        return [a.id, got.length ? got : INBOX_ONLY] as const
      } catch (e) {
        wrong[a.id] = (e as Error).message
        return [a.id, known<Boxes>(boxesKey)?.of[a.id] ?? INBOX_ONLY] as const
      }
    }))
    return { of: Object.fromEntries(all), wrong }
  })
  /** Has the servers say which folders there are now, and how many in each are not read. */
  const countAgain = async (now = false) => {
    await Promise.all((one ? [one] : accounts).map(async (a) => {
      if (!now && Date.now() - (countedAt.get(a.id) ?? 0) < COUNTED_FOR) return
      countedAt.set(a.id, Date.now())
      // What cannot be counted keeps the count it had: the list says why its server is not reached.
      await coreGet(`${base(a.id)}/folders?fresh=true`).catch(() => countedAt.delete(a.id))
    }))
    await readNow(boxesKey)
  }
  const foldersOf = (account: string) => boxes.of[account] ?? INBOX_ONLY
  const folderFor = (account: string, role: string) => foldersOf(account).find((f) => f.role === role) ?? null
  const trashOf = (account: string) => folderFor(account, 'trash')
  const accountOf = (id: string) => accounts.find((a) => a.id === id)
  const isPop = (id: string) => accountOf(id)?.incoming === 'pop3'
  /** Where an account's mail is put away. One that has no folder for it gets one, once it is used. */
  const archiveOf = (account: string): To | null => (isPop(account) ? null : folderFor(account, 'archive') ?? folderFor(account, 'all') ?? roleOf('archive'))
  const inboxOf = (account: string): Source => ({ account, folder: folderFor(account, 'inbox')?.name ?? INBOX.name })
  const unseenIn = (sources: Source[]) => sources.reduce((n, s) => n + (foldersOf(s.account).find((f) => f.name === s.folder)?.unseen ?? 0), 0)

  const order = Object.keys(ROLES)
  const placeFor = (role: string, sources: Source[]): Place => ({ id: role, role, label: role === 'inbox' ? 'All inboxes' : ROLES[role]!.label, icon: ROLES[role]!.icon, sources, unseen: unseenIn(sources), depth: 0 })
  const folderPlaces = (a: Account): Place[] => {
    const all = foldersOf(a.id), parts = (f: Folder) => (f.delim ? f.name.split(f.delim) : [f.name]), names = new Set(all.filter((f) => !f.role).map((f) => f.name))
    const above = (f: Folder) => { const p = parts(f); return p.slice(0, -1).map((_, i) => p.slice(0, i + 1).join(f.delim!)).filter((n) => names.has(n)) }
    const inOrder = (x: Folder, y: Folder) => { const a = parts(x), b = parts(y), i = a.findIndex((part, i) => part !== b[i]); return i < 0 ? a.length - b.length : i >= b.length ? 1 : a[i]!.localeCompare(b[i]!, undefined, { numeric: true, sensitivity: 'base' }) || a[i]!.localeCompare(b[i]!) }
    return [...all].sort((x, y) => (x.role && ROLES[x.role] ? order.indexOf(x.role) : 99) - (y.role && ROLES[y.role] ? order.indexOf(y.role) : 99) || inOrder(x, y)).map((f) => {
      const role = f.role && ROLES[f.role] ? f.role : null, up = role ? [] : above(f), last = up.at(-1)
      return { id: f.name, role, label: last ? f.name.slice(last.length + f.delim!.length).split(f.delim!).join('/') : labelOf(f), icon: iconOf(f, a.has_labels || a.preset === 'gmail'), sources: [{ account: a.id, folder: f.name }], unseen: f.unseen ?? 0, depth: up.length, folder: f }
    })
  }
  const places: Place[] = one ? folderPlaces(one) : order.flatMap((role) => {
    const sources = role === 'inbox' ? accounts.map((a) => inboxOf(a.id)) : accounts.flatMap((a) => { const f = folderFor(a.id, role); return f ? [{ account: a.id, folder: f.name }] : [] })
    return sources.length ? [placeFor(role, sources)] : []
  })
  const first = one ? inboxOf(one.id).folder : 'inbox'
  const placeId = (asked && (asked.who === who || asked.who === null) ? asked.place : null) ?? first
  const own = OWN[placeId]
  // One the folders do not name (they are not read yet, or it is gone) is still asked for by its name.
  const place: Place = places.find((p) => p.id === placeId)
    ?? (own ? { id: placeId, role: null, ...own, sources: [], unseen: 0, depth: 0 } : { id: placeId, role: null, label: labelOf({ name: placeId, role: null }), icon: iconOf({ name: placeId, role: null }), sources: one ? [{ account: one.id, folder: placeId }] : [], unseen: 0, depth: 0 })

  /* ───────── what is in them ───────── */
  const snoozedKey = `email/${ALL}/snoozed/${ids}`
  const { data: snoozed = NO_MAIL, error: snoozedError } = useRead<Summary[]>(snoozedKey, async () => (await Promise.all((one ? [one] : accounts).map((a) => coreGet<Summary[]>(`${base(a.id)}/snoozed`)))).flat().sort((a, b) => (a.snoozed_until ?? 0) - (b.snoozed_until ?? 0)))
  const { data: allOut = NO_OUT, error: outError } = useRead<OutMail[]>(OUTBOX, readOutbox)
  const outbox = one ? allOut.filter((m) => m.account === one.id) : allOut
  const folderKey = placeId === SNOOZED ? null : keyOf(place.sources)
  const listRead = useRead<Summary[]>(folderKey, () => readList(place.sources))
  const here = placeId === SNOOZED ? snoozedKey : folderKey
  const list = placeId === SNOOZED ? snoozed : listRead.data ?? NO_MAIL
  const loaded = placeId === SNOOZED ? snoozed !== NO_MAIL : listRead.data !== undefined
  const listError = placeId === SNOOZED ? snoozedError : listRead.error
  /** How many are not read in an account's inbox, or in all of them: the number the dock and the home screen say. */
  const unreadOf = (account: string | null) => unseenIn(account ? [inboxOf(account)] : accounts.map((a) => inboxOf(a.id)))
  const { data: kept = NO_KEPT } = useRead<KeptHere[]>(one ? draftsKey(one.id) : `${draftsKey(ALL)}/${ids}`, async () => {
    const all = await Promise.all((one ? [one] : accounts).map((a) => coreGet<KeptDraft[]>(`${base(a.id)}/drafts`).then((ds) => ds.map((d) => ({ ...d, account: a.id })))))
    return all.flat().sort((a, b) => b.updated_at - a.updated_at)
  })

  /** What went wrong with an account, for a sentence that is about several: it is named once. */
  const saidOf = (account: string, why: string) => { const a = accountOf(account); return !a || why.includes(a.address) ? why : `${calledIn(a.label)}: ${why}` }
  /** Which places are being asked of the server, and what went wrong with it. */
  const [asking, setAsking] = useState<Record<string, boolean>>({})
  const [askError, setAskError] = useState<{ in: string; text: string; /** The accounts it went wrong with. */ of: string[] } | null>(null)
  const reading = Boolean(here && asking[here])
  /** Has the core ask the server for what is new, and then reads what it kept of it. `more`: older messages too. */
  const askServer = async (more = false) => {
    if (!here) return
    setAsking((a) => ({ ...a, [here]: true }))
    const wrong: string[] = [], of: string[] = []
    await Promise.all(place.sources.map(async (s) => {
      const key = listKey(s)
      if (more && goesOn.get(key) === false) return
      const n = many(s) + (more ? PAGE : 0)
      try {
        const got = await coreGet<Summary[]>(`${base(s.account)}/messages${inFolder(s.folder)}&fresh=true&many=${n}`)
        howFar.set(key, n)
        goesOn.set(key, got.length >= n)
      } catch (e) {
        of.push(s.account)
        wrong.push(place.sources.length > 1 ? saidOf(s.account, (e as Error).message) : (e as Error).message)
      }
    }))
    await readNow(here)
    setAskError((e) => (wrong.length ? { in: here, text: wrong.join(' '), of } : e?.in === here ? null : e))
    setAsking((a) => ({ ...a, [here]: false }))
  }
  /** Looks for new mail because the person wants it: in this place, and the counts of all. */
  const lookAgain = () => { void askServer(); void countAgain(true) }

  /* ───────── the search and the filters ───────── */
  const [q, say] = useState('')
  const [unread, setUnread] = useState(false)
  const [starred, setStarred] = useState(false)
  const [withFiles, setWithFiles] = useState(false)
  const [everywhere, setEverywhere] = useState(false)
  const sort = useSetting<Sort>('ui.email.sort', 'newest')
  /** `back`: how far back it looked, where that is not to the first mail. `whole`: these are all there are. */
  const [search, setSearch] = useState<{ in: string; words: string; everywhere: boolean; found: Summary[]; back: number | null; whole: boolean } | null>(null)
  const [searching, setSearching] = useState(false)
  const found = search && search.in === here ? search : null
  /** Counts the searches: only the one asked for last is shown. */
  const looking = useRef(0)
  const stopSearch = () => { looking.current++; setSearch(null); setSearching(false) }
  /** What is typed is looked for at once in what is listed; Enter has the server look through all of it. */
  const setQ = (text: string) => { say(text); if (!text.trim() || (search && text.trim() !== search.words)) stopSearch() }
  const lookFor = async (said = q, wide = everywhere) => {
    if (!here || (placeId === SNOOZED && !wide)) return
    const words = said.trim()
    if (!words) { stopSearch(); return }
    const turn = ++looking.current
    setSearching(true)
    // Everywhere: every folder but the trash and the spam, which the core goes through in one sign-in for each account.
    const where: Source[] = wide ? (one ? [one] : accounts).map((a) => inboxOf(a.id)) : place.sources
    const got: Searched[] = [], wrong: string[] = []
    // Each is a sign-in of its own at the server: three at a time.
    for (let i = 0; i < where.length && looking.current === turn; i += 3) await Promise.all(where.slice(i, i + 3).map(async (s) => {
      try { got.push(await coreGet<Searched>(`${base(s.account)}/search${inFolder(s.folder)}&q=${encodeURIComponent(words)}${wide ? '&everywhere=true' : ''}`)) } catch (e) { wrong.push((e as Error).message) }
    }))
    if (looking.current !== turn) return
    if (wrong.length) toast(wrong.length === where.length ? `Not searched. ${wrong[0]}` : `Some accounts were not searched. ${wrong[0]}`, undefined, 'task-failed')
    if (wrong.length < where.length) {
      const back = got.flatMap((g) => (g.back_to === null ? [] : [g.back_to]))
      setSearch({ in: here, words, everywhere: wide, found: got.length > 1 ? got.flatMap((g) => g.mail).sort(newest) : got[0]!.mail, back: back.length ? Math.max(...back) : null, whole: got.every((g) => g.whole) })
    }
    setSearching(false)
  }

  /* ───────── the message being read ───────── */
  const at = useMemo((): At | null => {
    const in_ = new URLSearchParams(query), to = atOf(in_.get('m')), v = Number(in_.get('v'))
    return to && (v ? { ...to, validity: v } : to)
  }, [query])
  const openAt = at && accountOf(at.account) ? at : null
  const openId = openAt && idOf(openAt)
  const isOpen = (m: At) => Boolean(openAt && sameMessage(m, openAt))
  const { data: opened, error: openError, again: openAgain } = useRead<Opened>(openAt && openKey(openAt), () => coreGet<Opened>(messagePath(openAt!)))
  const pool = found?.found ?? list
  const listed = openAt ? [...pool, ...list].find(isOpen) : undefined
  const open = (m: At) => navigate(pathOf(who, placeId, m))
  /** The message in a window of its own, beside this one: to read while another is written, or on another screen. */
  const openApart = (m: At) => openWindow(pathOf(who, placeId, m), { fresh: true })
  const close = () => navigate(pathOf(who, placeId), { replace: true })
  const goTo = (id: string) => { navigate(pathOf(who, id)); if (id === KEPT) refresh(draftsKey(one?.id ?? ALL)); if (id === OUT) refresh(OUTBOX) }
  /** Looks through all the mail there is, as the search over all of Demido does. */
  const searchFor = (words: string) => navigate(`/email/${encodeURIComponent(who)}?q=${encodeURIComponent(words)}`)
  const goWho = (id: string) => { setSetting('ui.email.who', id); navigate(pathOf(id, id === ALL ? 'inbox' : inboxOf(id).folder)) }

  const together = useSetting('email.conversations', true) && placeId !== SNOOZED && (sort === 'newest' || sort === 'oldest')
  const words = found ? '' : q.trim().toLocaleLowerCase()
  const rows = useMemo((): Row[] => {
    const has = (m: Summary) => `${m.from} ${m.to} ${m.subject} ${m.preview ?? ''}`.toLocaleLowerCase().includes(words)
    // The one being read stays, though it is read by now.
    const some = inRows(pool, together).filter(({ all }) => (!words && all.some(isOpen)) || ((!unread || all.some((m) => !m.seen)) && (!starred || all.some((m) => m.flagged)) && (!withFiles || all.some((m) => m.has_files)) && (!words || all.some(has))))
    if (sort === 'newest') return some
    return [...some].sort(sort === 'oldest' ? (a, b) => when(a.m) - when(b.m) : sort === 'size' ? (a, b) => b.m.size - a.m.size : (a, b) => nameOf(a.m.from).localeCompare(nameOf(b.m.from)) || newest(a.m, b.m))
  }, [pool, together, unread, starred, withFiles, words, sort, openId])
  const visible = useMemo(() => rows.map((r) => r.m), [rows])
  /** All that a row stands for: what is done to it is done to its whole conversation, as far as that is in this list. */
  const rowOf = (m: At) => rows.find((r) => r.all.some((x) => sameMessage(x, m)))
  const whole = (ms: Summary[]) => [...new Map(ms.flatMap((m) => rowOf(m)?.all ?? [m]).map((m) => [idOf(m), m])).values()]

  /* ───────── several chosen at once (DECISIONS Y16) ───────── */
  const [picks, setPicks] = useState<{ in: string; ids: ReadonlySet<string> } | null>(null)
  const chosen = picks && picks.in === here ? picks.ids : NONE
  const setChosen = (next: Iterable<string>) => here && setPicks({ in: here, ids: new Set(next) })
  const picked = visible.filter((m) => chosen.has(idOf(m)))
  const pivot = useRef<string | null>(null)
  const choose = (m: Summary, on = !chosen.has(idOf(m))) => { const next = new Set(chosen); if (on) next.add(idOf(m)); else next.delete(idOf(m)); pivot.current = idOf(m); setChosen(next) }
  /** From the one chosen last to this one, as with Shift in every list. */
  const chooseTo = (m: Summary) => {
    const from = visible.findIndex((x) => idOf(x) === pivot.current || (!pivot.current && isOpen(x))), to = visible.indexOf(m)
    if (from < 0) { choose(m, true); return }
    setChosen([...chosen, ...visible.slice(Math.min(from, to), Math.max(from, to) + 1).map(idOf)])
  }
  const unchoose = (ms: Summary[]) => setPicks((p) => (p ? { ...p, ids: new Set([...p.ids].filter((id) => !ms.some((m) => idOf(m) === id))) } : p))

  useEffect(() => {
    say(''); stopSearch(); setPicks(null); pivot.current = null
    // What was kept first, at once; then what is new on the server.
    void askServer()
  }, [here])
  useEffect(() => { void countAgain() }, [ids])
  // Once each time it is asked for, and once the folders are known: they say where all of the mail is. After the
  // above, which empties the search of another place.
  const sent = useRef<Asked | null>(null)
  useEffect(() => {
    if (!sought || !here || boxes === NO_BOXES || sent.current === wanted) return
    sent.current = wanted
    say(sought)
    setEverywhere(true)
    void lookFor(sought, true)
  }, [wanted, here, boxes])
  useEffect(keepTheRest, [])
  useEffect(() => {
    // Changed by a model, a schedule, another window, or by the mail that came: this one shows it too.
    const lists = (account: string | null) => { for (const of of [account, ALL]) for (const what of ['in/', 'folders', 'snoozed', 'thread/']) refresh(`email/${of}/${what}`) }
    const offs = ['email.moved', 'email.deleted', 'email.came', 'email.counted', 'email.snoozed', 'email.back', 'email.ruled', 'email.folders'].map((k) => onCoreEvent(k, (e) => lists(e.subject)))
    offs.push(...['email.marked', 'email.labelled'].map((k) => onCoreEvent(k, (e) => { lists(e.subject); refresh(`email/${e.subject}/open/`) })))
    offs.push(onCoreEvent('email.sent', (e) => { refresh(`email/${e.subject}/`); refresh(`email/${ALL}/`); refresh(OUTBOX) }), onCoreEvent('email.out', () => refresh(OUTBOX)))
    return () => offs.forEach((off) => off())
  }, [])

  /* ───────── changes on the server ───────── */
  /** One message as it is now, wherever it is shown. `null`: it is not there any more. */
  const change = (m: Summary, patch: Partial<Summary> | null) => {
    const apply = (all: Summary[]) => (patch ? all.map((x) => (sameMessage(x, m) ? { ...x, ...patch } : x)) : all.filter((x) => !sameMessage(x, m)))
    for (const key of new Set([listKey(m), here, snoozedKey, m.thread && threadKey(m)])) if (key) changeKept<Summary[]>(key, (all) => all && apply(all))
    setSearch((f) => (f ? { ...f, found: apply(f.found) } : f))
    // The count follows at once, and is the core's again a moment later.
    const less = (patch === null || patch.seen === true) && !m.seen ? -1 : patch?.seen === false && m.seen ? 1 : 0
    if (less) changeKept<Boxes>(boxesKey, (b) => b && { ...b, of: { ...b.of, [m.account]: (b.of[m.account] ?? []).map((f) => (f.name === m.folder && typeof f.unseen === 'number' ? { ...f, unseen: Math.max(0, f.unseen + less) } : f)) } })
    if (patch) for (const key of new Set([openKey(m), openKey({ ...m, validity: undefined })])) changeKept<Opened>(key, (o) => o && { ...o, ...patch })
    else if (isOpen(m)) close()
  }
  /** What the core has of these now, once it was asked to change them. */
  const settle = (ms: Summary[]) => { for (const key of new Set(ms.map(listKey))) refresh(key); for (const what of ['in/', 'folders', 'snoozed']) refresh(`email/${ALL}/${what}`) }
  const mark = async (ms: Summary[], flags: { seen?: boolean; flagged?: boolean }) => {
    ms.forEach((m) => change(m, flags))
    await Promise.all(byFolder(ms).map(async (some) => {
      try {
        await coreSend('POST', `${base(some[0]!.account)}/chosen/flags`, { ...these(some), ...flags })
      } catch (e) {
        some.forEach((m) => change({ ...m, ...flags }, { seen: m.seen, flagged: m.flagged }))
        toast(`Not changed on the server. ${(e as Error).message}`, undefined, 'task-failed')
      }
    }))
    settle(ms)
  }
  /** Puts back what was moved or thrown away just now. */
  const putBack = async (gone: { account: string; moved: Moved }[]) => {
    const wrong = (await Promise.all(gone.map(({ account, moved }) => coreSend('POST', `${base(account)}/moved/back`, moved).then(() => null, (e: Error) => e.message)))).filter((e) => e !== null)
    if (wrong.length) toast(`Not put back. ${wrong[0]}`, undefined, 'task-failed')
    for (const { account } of gone) refresh(`email/${account}/`)
    refresh(`email/${ALL}/`)
  }
  /** What takes back the last thing that moved mail away, once. */
  const lastUndo = useRef<(() => void) | null>(null)
  const undoLast = () => { const run = lastUndo.current; lastUndo.current = null; if (run) run(); else toast('Nothing to undo.') }
  /** Takes these out of the lists at once, asks the servers for it, and says it with the way back. What did not work is there
      again, with the reason. */
  const take = async (ms: Summary[], ask: (some: Summary[]) => Promise<{ moved: Moved | null; to: string } | null>, failed: string) => {
    ms.forEach((m) => change(m, null))
    unchoose(ms)
    const gone: { account: string; moved: Moved }[] = []
    let n = 0, to = ''
    await Promise.all(byFolder(ms).map(async (some) => {
      try {
        const did = await ask(some)
        if (!did) return
        if (did.moved) gone.push({ account: some[0]!.account, moved: did.moved })
        n += some.length
        to = did.to
      } catch (e) {
        toast(`${failed} ${(e as Error).message}`, undefined, 'task-failed')
      }
    }))
    settle(ms)
    if (!n) return
    // Undone by its key, the notice that offers it goes: a second time it could only fail.
    let said = ''
    const undo = gone.length ? { label: 'Undo', run: () => { lastUndo.current = null; dismissToast(said); void putBack(gone) } } : undefined
    lastUndo.current = undo?.run ?? null
    said = toast(to ? (n === 1 ? `Moved to ${to}.` : `${plural(n, 'message')} moved to ${to}.`) : n === 1 ? 'Deleted for good.' : `${plural(n, 'message')} deleted for good.`, undo, 'task-done')
  }
  const called = (account: string, name: string, role: string | null) => labelOf(foldersOf(account).find((f) => f.name === name) ?? { name, role })
  /** `to` says where in each account they go. */
  const move = async (ms: Summary[], to: (account: string) => To | null) => {
    const some = ms.filter((m) => { const t = to(m.account); return t && t.name !== m.folder })
    if (some.length) await take(some, async (some) => {
      const { account } = some[0]!, target = to(account)!
      const moved = await coreSend<Moved>('POST', `${base(account)}/chosen/move`, { ...these(some), to: target.name })
      return { moved, to: called(account, moved.to, target.role) }
    }, 'Not moved.')
  }
  const finalFor = (m: At) => { const trash = trashOf(m.account); return isPop(m.account) || trash?.name === m.folder }
  /** What is to be deleted for good, once the person says so. */
  const [forGood, setForGood] = useState<Summary[] | null>(null)
  /** Into the trash; from the trash (or where there is none, as on POP3), for good. */
  const remove = async (ms: Summary[], sure = false) => {
    if (!ms.length) return
    if (!sure && ms.some(finalFor)) { setForGood(ms); return }
    await take(ms, async (some) => {
      const { account } = some[0]!
      const { moved_to, moved } = await coreSend<{ moved_to: string | null; moved: Moved | null }>('POST', `${base(account)}/chosen/delete`, these(some))
      return { moved: moved ?? null, to: moved_to ? called(account, moved_to, 'trash') : '' }
    }, 'Not deleted.')
  }
  /** Puts messages off until a time, or (`null`) has them back now. Demido's own doing: their server knows nothing of it. */
  const snooze = async (ms: Summary[], until: number | null, quietly = false) => {
    ms.forEach((m) => change(m, null))
    unchoose(ms)
    const wrong = (await Promise.all(byFolder(ms).map((some) => coreSend('POST', `${base(some[0]!.account)}/chosen/snooze`, { ...these(some), until }).then(() => null, (e: Error) => e.message)))).filter((e) => e !== null)
    settle(ms)
    if (wrong.length) toast(`Not put off. ${wrong[0]}`, undefined, 'task-failed')
    if (wrong.length || quietly) return
    let said = ''
    const undo = until ? { label: 'Undo', run: () => { lastUndo.current = null; dismissToast(said); void snooze(ms, null, true) } } : undefined
    lastUndo.current = undo?.run ?? null
    said = toast(until ? `${ms.length === 1 ? 'Back' : `${plural(ms.length, 'message')} back`} ${moment(until, true)}.` : ms.length === 1 ? 'Back in its folder.' : `${plural(ms.length, 'message')} back in their folders.`, undo, 'task-done')
  }
  /** Marks everything in a place as read, also what is further back than the list. */
  const readAll = async (p: Place) => {
    p.sources.forEach((s) => changeKept<Summary[]>(listKey(s), (all) => all?.map((m) => ({ ...m, seen: true }))))
    const wrong = (await Promise.all(p.sources.map((s) => coreSend('POST', `${base(s.account)}/folders/read`, { name: s.folder }).then(() => null, (e: Error) => e.message)))).filter((e) => e !== null)
    if (wrong.length) toast(`Not marked. ${wrong[0]}`, undefined, 'task-failed')
    p.sources.forEach((s) => refresh(listKey(s)))
    for (const what of ['in/', 'folders']) refresh(`email/${ALL}/${what}`)
  }
  /** Gmail's labels (Y16): added to messages of one folder, or taken off them. */
  const relabel = async (ms: Summary[], add: string[], remove: string[]) => {
    await Promise.all(byFolder(ms).map(async (some) => {
      try {
        const labels = await coreSend<string[]>('POST', `${base(some[0]!.account)}/chosen/labels`, { ...these(some), add, remove })
        if (some.length === 1) for (const key of [openKey(some[0]!), openKey({ ...some[0]!, validity: undefined })]) changeKept<Opened>(key, (o) => o && { ...o, labels })
      } catch (e) {
        toast(`Labels not changed. ${(e as Error).message}`, undefined, 'task-failed')
      }
    }))
  }
  const forgetKept = (d: KeptHere) => coreSend('DELETE', `${base(d.account)}/drafts/${encodeURIComponent(d.id)}`)
    .then(() => { refresh(draftsKey(d.account)); refresh(draftsKey(ALL)) }, (e: Error) => toast(`Not deleted. ${e.message}`, undefined, 'task-failed'))

  /** What a dialog asks the person now (asks.tsx): one at a time, of this window. */
  const [question, ask] = useState<Ask | null>(null)

  // An account that cannot be reached has a sign at its name already.
  const wrongFolders = Object.entries(boxes.wrong).filter(([id]) => (!one || one.id === id) && !accountOf(id)?.problem)
  const foldersProblem = wrongFolders.map(([id, why]) => (one ? why : saidOf(id, why))).join(' ') || boxesError
  return {
    accounts, one, who, accountOf, isPop, goWho,
    places, place, goTo, foldersOf, folderFor, trashOf, archiveOf, inboxOf, foldersProblem, readFolders, countAgain, unreadOf, called,
    kept, forgetKept, snoozed, outbox, outError, waiting: outbox.filter(needsYou).length,
    list, rows, visible, loaded, reading, askServer, lookAgain, error: (askError && askError.in === here ? askError.text : null) ?? listError, failed: askError && askError.in === here ? askError.of : NOT_ONE,
    more: !found && place.sources.some((s) => goesOn.get(listKey(s))),
    q, setQ, lookFor, searchFor, found, searching, stopSearch: () => { say(''); setEverywhere(false); stopSearch() },
    unread, setUnread, starred, setStarred, withFiles, setWithFiles, everywhere, setEverywhere, sort, setSort: (s: Sort) => setSetting('ui.email.sort', s === 'newest' ? undefined : s),
    openId, opened, openError, openAgain, listed, isOpen, open, openApart, close, rowOf, whole, together,
    chosen, picked, choose, chooseTo, setChosen,
    mark, move, remove, snooze, undoLast, readAll, finalFor, forGood, setForGood, relabel, asked: question, ask,
  }
}
export type Mailbox = ReturnType<typeof useMailbox>
