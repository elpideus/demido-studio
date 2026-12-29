/* What the Email screen shows and does, without how it looks: which mailbox and folder is open, its messages, the one being
   read, the ones chosen, the search; and what is changed on the server.

   What is open is in the window's address (`/email/<account>/<folder>?m=<message>`), so a window comes back where it was.
   `all` in the place of an account is every mailbox at once: a place is then a role (`inbox`), with a folder in each
   account. Everything read is kept under a key that names its account and its folder (data/read.ts), so an answer that comes
   late is never shown in another's place. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { useLocation, useNavigate } from 'react-router'
import type { LucideIcon } from 'lucide-react'
import { PenLine } from 'lucide-react'
import { coreGet, coreSend, onCoreEvent } from '@/data/core'
import { change as changeKept, known, readNow, refresh, useRead } from '@/data/read'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { plural } from '@/ui/format'
import { useAsked, type Asked } from '@/ui/searched'
import type { Account, KeptDraft } from './compose'
import { atOf, base, calledIn, iconOf, idOf, INBOX, inFolder, labelOf, nameOf, ROLES, type At, type Folder, type Opened, type Summary } from './words'
import { ALL, draftsKey, keepTheRest } from './writing'

export { ALL }
/** Demido's own drafts, shown where a folder would be. */
export const KEPT = '~drafts'

export interface Source { account: string; folder: string }
export interface Place { id: string; role: string | null; label: string; icon: LucideIcon; sources: Source[] }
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
export const openKey = (m: At) => `email/${m.account}/open/${m.folder}/${m.uid}`
const newest = (a: Summary, b: Summary) => (b.date ?? 0) - (a.date ?? 0)
const readFolder = (s: Source, more = '') => coreGet<Summary[]>(`${base(s.account)}/messages${inFolder(s.folder)}${more}&many=${many(s)}`)
/** What is kept of these folders, as one list. One folder's own order is the core's. */
export const readList = async (sources: Source[]) => (sources.length === 1 ? readFolder(sources[0]!) : (await Promise.all(sources.map((s) => readFolder(s)))).flat().sort(newest))

interface Boxes { of: Record<string, Folder[]>; problem: string | null }
const INBOX_ONLY = [INBOX]
const NO_BOXES: Boxes = { of: {}, problem: null }
const NO_MAIL: Summary[] = []
const NO_KEPT: KeptHere[] = []
const NONE: ReadonlySet<string> = new Set()

const unwrap = (s: string) => { try { return decodeURIComponent(s) } catch { return s } }
const placeIn = (path: string) => { const [, who, place] = /^\/email\/([^/]+)(?:\/([^/]+))?/.exec(path) ?? []; return who ? { who: unwrap(who), place: place ? unwrap(place).replace(/^inbox$/i, (s) => (who === ALL ? 'inbox' : s.toUpperCase())) : null } : null }
const pathOf = (who: string, place: string, m?: At) => `/email/${encodeURIComponent(who)}/${encodeURIComponent(place)}${m ? `?m=${encodeURIComponent(idOf(m))}` : ''}`

/** The same thing asked of each folder these messages are in: the server is asked once for each. */
const byFolder = (ms: Summary[]) => [...ms.reduce((all, m) => all.set(listKey(m), [...(all.get(listKey(m)) ?? []), m]), new Map<string, Summary[]>()).values()]

export function useMailbox(accounts: Account[]) {
  const navigate = useNavigate()
  const { pathname, search: query } = useLocation()
  const asked = placeIn(pathname)
  // `/email?q=<words>`, from the search across all of Demido: looked for in all the mail there is; `/email/<account>?q=`,
  // in all of that account's.
  const wanted = useAsked(['q'], asked ? undefined : `/email/${encodeURIComponent(accounts.length > 1 ? ALL : accounts[0]!.id)}`)
  const sought = wanted?.get('q')?.trim() || null
  const last = useSetting<string>('ui.email.who', ALL)
  const one = accounts.find((a) => a.id === (asked?.who ?? (sought ? ALL : last))) ?? (accounts.length > 1 ? null : accounts[0]!)
  const who = one?.id ?? ALL
  const ids = (one ? [one] : accounts).map((a) => a.id).join()

  /* ───────── folders ───────── */
  const { data: boxes = NO_BOXES, error: boxesError, again: readFolders } = useRead<Boxes>(one ? `email/${one.id}/folders` : `email/${ALL}/folders/${ids}`, async () => {
    const problems: string[] = []
    const all = await Promise.all((one ? [one] : accounts).map(async (a) => {
      try {
        const got = await coreGet<Folder[]>(`${base(a.id)}/folders`)
        return [a.id, got.length ? got : INBOX_ONLY] as const
      } catch (e) {
        if (one) throw e
        problems.push(`${calledIn(a.label)}: ${(e as Error).message}`)
        return [a.id, known<Boxes>(`email/${ALL}/folders/${ids}`)?.of[a.id] ?? INBOX_ONLY] as const
      }
    }))
    return { of: Object.fromEntries(all), problem: problems.join(' ') || null }
  })
  const foldersOf = (account: string) => boxes.of[account] ?? INBOX_ONLY
  const folderFor = (account: string, role: string) => foldersOf(account).find((f) => f.role === role) ?? null
  const trashOf = (account: string) => folderFor(account, 'trash')
  const archiveOf = (account: string) => folderFor(account, 'archive') ?? folderFor(account, 'all')
  const accountOf = (id: string) => accounts.find((a) => a.id === id)
  const inboxOf = (account: string): Source => ({ account, folder: folderFor(account, 'inbox')?.name ?? INBOX.name })

  const order = Object.keys(ROLES)
  const places: Place[] = one
    ? foldersOf(one.id).map((f) => ({ id: f.name, role: f.role && ROLES[f.role] ? f.role : null, label: labelOf(f), icon: iconOf(f, one.has_labels || one.preset === 'gmail'), sources: [{ account: one.id, folder: f.name }] }))
        .sort((a, b) => (a.role ? order.indexOf(a.role) : 99) - (b.role ? order.indexOf(b.role) : 99) || (a.role ? 0 : a.label.localeCompare(b.label)))
    : order.flatMap((role) => {
        const sources = role === 'inbox' ? accounts.map((a) => inboxOf(a.id)) : accounts.flatMap((a) => { const f = folderFor(a.id, role); return f ? [{ account: a.id, folder: f.name }] : [] })
        return sources.length ? [{ id: role, role, label: role === 'inbox' ? 'All inboxes' : ROLES[role]!.label, icon: ROLES[role]!.icon, sources }] : []
      })
  const first = one ? inboxOf(one.id).folder : 'inbox'
  const placeId = (asked && asked.who === who ? asked.place : null) ?? first
  const drafts = placeId === KEPT
  // One the folders do not name (they are not read yet, or it is gone) is still asked for by its name.
  const place: Place = places.find((p) => p.id === placeId) ?? { id: placeId, role: null, label: drafts ? 'Drafts' : labelOf({ name: placeId, role: null }), icon: drafts ? PenLine : iconOf({ name: placeId, role: null }), sources: one && !drafts ? [{ account: one.id, folder: placeId }] : [] }

  /* ───────── what is in them ───────── */
  const here = keyOf(place.sources)
  // The inboxes are read wherever the person is: how many are not read stands beside each. Each thing is read by one of
  // these three, so that it is asked for once.
  const mine = one ? [inboxOf(one.id)] : [], every = accounts.length > 1 ? accounts.map((a) => inboxOf(a.id)) : []
  const mineKey = keyOf(mine), everyKey = keyOf(every)
  const mineRead = useRead<Summary[]>(mineKey, () => readList(mine))
  const everyRead = useRead<Summary[]>(everyKey, () => readList(every))
  const otherRead = useRead<Summary[]>(here === mineKey || here === everyKey ? null : here, () => readList(place.sources))
  const mineIn = mineRead.data ?? NO_MAIL, everyIn = everyRead.data ?? NO_MAIL
  const { data: read, error: listError } = here === null ? otherRead : here === mineKey ? mineRead : here === everyKey ? everyRead : otherRead
  const list = read ?? NO_MAIL
  /** How many are not read in an account's inbox, or in all: "50+" where there may be more than what is listed. */
  const unreadOf = (account: string | null) => {
    const of = (account && account === one?.id ? mineIn : everyIn.length || accounts.length > 1 ? everyIn : mineIn).filter((m) => !account || m.account === account)
    const n = of.filter((m) => !m.seen).length
    return n && n === of.length && goesOn.get(listKey(inboxOf(of[0]!.account))) ? `${n}+` : n
  }
  const { data: kept = NO_KEPT } = useRead<KeptHere[]>(one ? draftsKey(one.id) : `${draftsKey(ALL)}/${ids}`, async () => {
    const all = await Promise.all((one ? [one] : accounts).map((a) => coreGet<KeptDraft[]>(`${base(a.id)}/drafts`).then((ds) => ds.map((d) => ({ ...d, account: a.id })))))
    return all.flat().sort((a, b) => b.updated_at - a.updated_at)
  })

  /** Which places are being asked of the server, and what went wrong with it. */
  const [asking, setAsking] = useState<Record<string, boolean>>({})
  const [askError, setAskError] = useState<{ in: string; text: string } | null>(null)
  const reading = Boolean(here && asking[here])
  /** Has the core ask the server for what is new, and then reads what it kept of it. `more`: older messages too. */
  const askServer = async (more = false) => {
    if (!here) return
    setAsking((a) => ({ ...a, [here]: true }))
    const wrong: string[] = []
    await Promise.all(place.sources.map(async (s) => {
      const key = listKey(s)
      if (more && goesOn.get(key) === false) return
      const n = many(s) + (more ? PAGE : 0)
      try {
        const got = await coreGet<Summary[]>(`${base(s.account)}/messages${inFolder(s.folder)}&fresh=true&many=${n}`)
        howFar.set(key, n)
        goesOn.set(key, got.length >= n)
      } catch (e) {
        wrong.push(place.sources.length > 1 ? `${calledIn(accountOf(s.account)?.label ?? 'A mailbox')}: ${(e as Error).message}` : (e as Error).message)
      }
    }))
    await readNow(here)
    setAskError((e) => (wrong.length ? { in: here, text: wrong.join(' ') } : e?.in === here ? null : e))
    setAsking((a) => ({ ...a, [here]: false }))
  }

  /* ───────── the search and the filters ───────── */
  const [q, say] = useState('')
  const [unread, setUnread] = useState(false)
  const [starred, setStarred] = useState(false)
  const [everywhere, setEverywhere] = useState(false)
  const sort = useSetting<Sort>('ui.email.sort', 'newest')
  const [search, setSearch] = useState<{ in: string; words: string; everywhere: boolean; found: Summary[] } | null>(null)
  const [searching, setSearching] = useState(false)
  const found = search && search.in === here ? search : null
  /** Counts the searches: only the one asked for last is shown. */
  const looking = useRef(0)
  const stopSearch = () => { looking.current++; setSearch(null); setSearching(false) }
  /** What is typed is looked for at once in what is listed; Enter has the server look through all of it. */
  const setQ = (text: string) => { say(text); if (!text.trim() || (search && text.trim() !== search.words)) stopSearch() }
  const lookFor = async (said = q, wide = everywhere) => {
    if (!here) return
    const words = said.trim()
    if (!words) { stopSearch(); return }
    const turn = ++looking.current
    setSearching(true)
    // Everywhere: where the server keeps all mail in one folder, that one; else every folder but what was thrown away.
    const where = !wide ? place.sources : (one ? [one] : accounts).flatMap((a) => {
      const all = folderFor(a.id, 'all')
      return (all ? [all] : foldersOf(a.id).filter((f) => f.role !== 'junk' && f.role !== 'trash').slice(0, 12)).map((f) => ({ account: a.id, folder: f.name }))
    })
    const got: Summary[] = [], wrong: string[] = []
    // Each is a sign-in of its own at the server: three at a time.
    for (let i = 0; i < where.length && looking.current === turn; i += 3) await Promise.all(where.slice(i, i + 3).map(async (s) => {
      try { got.push(...await coreGet<Summary[]>(`${base(s.account)}/search${inFolder(s.folder)}&q=${encodeURIComponent(words)}`)) } catch (e) { wrong.push((e as Error).message) }
    }))
    if (looking.current !== turn) return
    if (wrong.length) toast(wrong.length === where.length ? `Not searched. ${wrong[0]}` : `Some folders were not searched. ${wrong[0]}`, undefined, 'task-failed')
    if (wrong.length < where.length) setSearch({ in: here, words, everywhere: wide, found: where.length > 1 ? got.sort(newest) : got })
    setSearching(false)
  }

  /* ───────── the message being read ───────── */
  const at = useMemo(() => atOf(new URLSearchParams(query).get('m')), [query])
  const openId = at && accountOf(at.account) ? idOf(at) : null
  const { data: opened, error: openError, again: openAgain } = useRead<Opened>(openId && openKey(at!), () => coreGet<Opened>(`${base(at!.account)}/messages/${at!.uid}${inFolder(at!.folder)}`))
  const listed = openId ? [...(found?.found ?? NO_MAIL), ...list].find((m) => idOf(m) === openId) : undefined
  const open = (m: At) => navigate(pathOf(who, placeId, m))
  const close = () => navigate(pathOf(who, placeId), { replace: true })
  const goTo = (id: string) => { navigate(pathOf(who, id)); if (id === KEPT) refresh(draftsKey(one?.id ?? ALL)) }
  const goWho = (id: string) => { setSetting('ui.email.who', id); navigate(pathOf(id, id === ALL ? 'inbox' : inboxOf(id).folder)) }

  const words = found ? '' : q.trim().toLocaleLowerCase()
  const pool = found?.found ?? list
  const visible = useMemo(() => {
    const some = pool.filter((m) => idOf(m) === openId && !words ? true : (!unread || !m.seen) && (!starred || m.flagged) && (!words || `${m.from} ${m.to} ${m.subject}`.toLocaleLowerCase().includes(words)))
    if (sort === 'newest') return some
    return [...some].sort(sort === 'oldest' ? (a, b) => (a.date ?? 0) - (b.date ?? 0) : sort === 'size' ? (a, b) => b.size - a.size : (a, b) => nameOf(a.from).localeCompare(nameOf(b.from)) || newest(a, b))
  }, [pool, unread, starred, words, sort, openId])

  /* ───────── several chosen at once (DECISIONS Y16) ───────── */
  const [picks, setPicks] = useState<{ in: string; ids: ReadonlySet<string> } | null>(null)
  const chosen = picks && picks.in === here ? picks.ids : NONE
  const setChosen = (next: Iterable<string>) => here && setPicks({ in: here, ids: new Set(next) })
  const picked = visible.filter((m) => chosen.has(idOf(m)))
  const pivot = useRef<string | null>(null)
  const choose = (m: Summary, on = !chosen.has(idOf(m))) => { const next = new Set(chosen); if (on) next.add(idOf(m)); else next.delete(idOf(m)); pivot.current = idOf(m); setChosen(next) }
  /** From the one chosen last to this one, as with Shift in every list. */
  const chooseTo = (m: Summary) => {
    const from = visible.findIndex((x) => idOf(x) === (pivot.current ?? openId)), to = visible.indexOf(m)
    if (from < 0) { choose(m, true); return }
    setChosen([...chosen, ...visible.slice(Math.min(from, to), Math.max(from, to) + 1).map(idOf)])
  }
  const unchoose = (ms: Summary[]) => setPicks((p) => (p ? { ...p, ids: new Set([...p.ids].filter((id) => !ms.some((m) => idOf(m) === id))) } : p))

  useEffect(() => {
    say(''); stopSearch(); setPicks(null); pivot.current = null
    // What was kept first, at once; then what is new on the server.
    void askServer()
  }, [here])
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
    // Changed by a model, a schedule or another window: this one shows it too.
    const lists = (account: string | null) => { refresh(`email/${account}/in/`); refresh(`email/${ALL}/in/`) }
    const offs = ['email.moved', 'email.deleted'].map((k) => onCoreEvent(k, (e) => lists(e.subject)))
    offs.push(...['email.marked', 'email.labelled'].map((k) => onCoreEvent(k, (e) => { lists(e.subject); refresh(`email/${e.subject}/open/`) })))
    offs.push(onCoreEvent('email.sent', (e) => { refresh(`email/${e.subject}/`); refresh(`email/${ALL}/`) }))
    return () => offs.forEach((off) => off())
  }, [])

  /* ───────── changes on the server ───────── */
  /** One message as it is now, wherever it is shown. `null`: it is not there any more. */
  const change = (m: Summary, patch: Partial<Summary> | null) => {
    const same = (x: Summary) => idOf(x) === idOf(m)
    const apply = (all: Summary[]) => (patch ? all.map((x) => (same(x) ? { ...x, ...patch } : x)) : all.filter((x) => !same(x)))
    for (const key of new Set([listKey(m), here, mineKey, everyKey])) if (key) changeKept<Summary[]>(key, (all) => all && apply(all))
    setSearch((f) => (f ? { ...f, found: apply(f.found) } : f))
    if (patch) changeKept<Opened>(openKey(m), (o) => o && { ...o, ...patch })
    else if (idOf(m) === openId) close()
  }
  /** What the core has of these now, once it was asked to change them. */
  const settle = (ms: Summary[]) => { for (const key of new Set(ms.map(listKey))) refresh(key); if (accounts.length > 1) refresh(`email/${ALL}/in/`) }
  const mark = async (ms: Summary[], flags: { seen?: boolean; flagged?: boolean }) => {
    ms.forEach((m) => change(m, flags))
    await Promise.all(byFolder(ms).map(async (some) => {
      const { account, folder, uid } = some[0]!
      try {
        if (some.length === 1) await coreSend('POST', `${base(account)}/messages/${uid}/flags${inFolder(folder)}`, flags)
        else await coreSend('POST', `${base(account)}/chosen/flags`, { folder, uids: some.map((m) => m.uid), ...flags })
      } catch (e) {
        some.forEach((m) => change(m, { seen: m.seen, flagged: m.flagged }))
        toast(`Not changed on the server. ${(e as Error).message}`, undefined, 'task-failed')
      }
    }))
    settle(ms)
  }
  /** `to` says which folder of each account it is. */
  const move = async (ms: Summary[], to: (account: string) => Folder | null) => {
    let gone = 0, name = ''
    await Promise.all(byFolder(ms).map(async (some) => {
      const { account, folder, uid } = some[0]!, target = to(account)
      if (!target || target.name === folder) return
      try {
        if (some.length === 1) await coreSend('POST', `${base(account)}/messages/${uid}/move${inFolder(folder)}`, { to: target.name })
        else await coreSend('POST', `${base(account)}/chosen/move`, { folder, uids: some.map((m) => m.uid), to: target.name })
        some.forEach((m) => change(m, null))
        unchoose(some)
        gone += some.length
        name = labelOf(target)
      } catch (e) {
        toast(`Not moved. ${(e as Error).message}`, undefined, 'task-failed')
      }
    }))
    if (gone) toast(gone === 1 ? `Moved to ${name}.` : `${gone} messages moved to ${name}.`, undefined, 'task-done')
  }
  const finalFor = (m: At) => { const trash = trashOf(m.account); return !trash || trash.name === m.folder }
  /** What is to be deleted for good, once the person says so. */
  const [forGood, setForGood] = useState<Summary[] | null>(null)
  /** Into the trash; from the trash (or where there is none, as on POP3), for good. */
  const remove = async (ms: Summary[], sure = false) => {
    if (!ms.length) return
    if (!sure && ms.some(finalFor)) { setForGood(ms); return }
    await Promise.all(byFolder(ms).map(async (some) => {
      const { account, folder } = some[0]!
      try {
        const { moved_to } = await coreSend<{ moved_to: string | null }>('POST', `${base(account)}/chosen/delete`, { folder, uids: some.map((m) => m.uid) })
        some.forEach((m) => change(m, null))
        unchoose(some)
        const n = some.length === 1 ? '' : `${plural(some.length, 'message')} `
        const did = moved_to ? `moved to ${labelOf(foldersOf(account).find((f) => f.name === moved_to) ?? { name: moved_to, role: 'trash' })}.` : 'deleted for good.'
        toast(n ? `${n}${did}` : did[0]!.toUpperCase() + did.slice(1), undefined, 'task-done')
      } catch (e) {
        toast(`Not deleted. ${(e as Error).message}`, undefined, 'task-failed')
      }
    }))
  }
  /** Gmail's labels (Y16): added to the open message, or taken off it. */
  const relabel = async (m: Opened, add: string[], take: string[]) => {
    try {
      const labels = await coreSend<string[]>('POST', `${base(m.account)}/chosen/labels`, { folder: m.folder, uids: [m.uid], add, remove: take })
      changeKept<Opened>(openKey(m), (o) => o && { ...o, labels })
    } catch (e) {
      toast(`Labels not changed. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  const forgetKept = (d: KeptHere) => coreSend('DELETE', `${base(d.account)}/drafts/${encodeURIComponent(d.id)}`)
    .then(() => { refresh(draftsKey(d.account)); refresh(draftsKey(ALL)) }, (e: Error) => toast(`Not deleted. ${e.message}`, undefined, 'task-failed'))

  // Opening one marks it read where the person asked for that (Y10): once, so one marked unread again stays so.
  const readOnOpen = useSetting('email.read_on_open', false)
  const marked = useRef<string | null>(null)
  useEffect(() => {
    if (!opened || !openId || idOf(opened) !== openId || marked.current === openId) return
    marked.current = openId
    if (readOnOpen && !opened.seen) void mark([opened], { seen: true })
  }, [opened, openId])
  useEffect(() => { if (!openId) marked.current = null }, [openId])

  return {
    accounts, one, who, accountOf, goWho,
    places, place, drafts, goTo, foldersOf, trashOf, archiveOf, inboxOf, foldersProblem: boxes.problem ?? boxesError, readFolders, unreadOf, kept, forgetKept,
    list, visible, loaded: read !== undefined, reading, askServer, error: (askError && askError.in === here ? askError.text : null) ?? listError,
    more: !found && place.sources.some((s) => goesOn.get(listKey(s))),
    q, setQ, lookFor, found, searching, stopSearch: () => { say(''); setEverywhere(false); stopSearch() },
    unread, setUnread, starred, setStarred, everywhere, setEverywhere, sort, setSort: (s: Sort) => setSetting('ui.email.sort', s === 'newest' ? undefined : s),
    openId, opened, openError, openAgain, listed, open, close, pool: [...list, ...mineIn, ...everyIn],
    chosen, picked, choose, chooseTo, setChosen,
    mark, move, remove, finalFor, forGood, setForGood, relabel, readOnOpen,
  }
}
export type Mailbox = ReturnType<typeof useMailbox>
