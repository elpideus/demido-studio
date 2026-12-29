/* Email (DECISIONS Y): the person's own accounts, read by IMAP and sent from by SMTP.

   A message is shown as text, so none of its pictures is loaded and the sender cannot tell it was opened. Opening
   one marks nothing as read unless the person turned that on; what changes a mailbox (read, starred, moved,
   deleted) is done on the server, only when the person says so here (Y10, Y11), to one message or several chosen
   at once (Y16). Deleting moves to the trash; from the trash (and on POP3, which has none) it is for good, and the
   window asks first. Gmail's labels are shown and changed on a Gmail account; "Ask Demido about this" asks in a
   session of its own, whose model reads the message as someone else's words. A password is given once and never
   shown again. */
import { useEffect, useRef, useState, type ReactNode } from 'react'
import type { LucideIcon } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { AlertOctagon, Archive, ChevronDown, Copy, FileText, Folder as FolderIcon, FolderInput, Forward, Inbox, Mail, MailOpen, Mails, MessageCircleQuestion, Paperclip, PenLine, Plus, RefreshCw, Reply, ReplyAll, Search, Send, Star, Tag, Trash2, X } from 'lucide-react'
import { coreGet, coreSend, onCoreEvent } from '@/data/core'
import { change as changeKept, readNow, refresh, useRead } from '@/data/read'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { AskBeside } from '@/features/sessions/ask-beside'
import { Button, ContextMenu, Dialog, Empty, Glyph, Icon, Menu, Page, Segmented, Signal, Skeleton, Switch, Tip, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { asBase64, Compose, type Account, type Composing, type KeptDraft } from './compose'
import { draftsKey, keepTheRest, startWriting } from './writing'

interface Summary { account: string; folder: string; uid: number; from: string; to: string; cc: string; subject: string; date: number | null; seen: boolean; size: number; flagged: boolean }
interface Opened extends Summary { text: string; files: string[]; message_id: string | null; references: string[]; labels: string[]; reply_to?: string }
interface Folder { name: string; role: string | null }

const when = (ms: number | null) => (ms ? new Date(ms).toLocaleString(undefined, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }) : '')
const ROLE: Record<string, { label: string; icon: LucideIcon }> = {
  inbox: { label: 'Inbox', icon: Inbox }, drafts: { label: 'Drafts', icon: FileText }, sent: { label: 'Sent', icon: Send }, archive: { label: 'Archive', icon: Archive },
  all: { label: 'All mail', icon: Mails }, flagged: { label: 'Starred', icon: Star }, junk: { label: 'Junk', icon: AlertOctagon }, trash: { label: 'Trash', icon: Trash2 },
}
const INBOX: Folder = { name: 'INBOX', role: 'inbox' }
/** Demido's own drafts, shown where a folder would be. */
const KEPT = '\u0000kept'
const labelOf = (f: Folder) => (f.role && ROLE[f.role] ? ROLE[f.role].label : f.name.replace(/^\[(Gmail|Google Mail)\]\//, ''))
const addressOf = (who: string) => (who.match(/<([^>]+)>/)?.[1] ?? who).trim()
const base = (account: string) => `/email/accounts/${encodeURIComponent(account)}`
const inFolder = (folder: string) => `?folder=${encodeURIComponent(folder)}`
const fileUrl = (m: Opened, n: number) => `/api/v1${base(m.account)}/messages/${m.uid}/files/${n}${inFolder(m.folder)}`
const quote = (m: Opened) => `\n\nOn ${when(m.date) || 'an earlier day'}, ${m.from} wrote:\n${m.text.split('\n').map((l) => `> ${l}`).join('\n')}`
const re = (subject: string, mark: 'Re' | 'Fwd') => (new RegExp(`^${mark}:`, 'i').test(subject.trim()) ? subject : `${mark}: ${subject}`)

/** The name a folder's newest messages are kept under. */
const listKey = (account: string, folder: string) => `email/${account}/in/${folder}`
/** How many of a folder's newest messages are read at a time, and how many each is shown by now: more, once older mail
    was asked for. Not in the list's key: it is the same list, further back. */
const PAGE = 50
const howFar = new Map<string, number>()
const many = (key: string) => howFar.get(key) ?? PAGE
/** Whether the server has older messages than those listed, as it last said. */
const goesOn = new Map<string, boolean>()
const INBOX_ONLY = [INBOX]
const NO_MAIL: Summary[] = []
const NO_KEPT: KeptDraft[] = []
const NONE_CHOSEN: number[] = []

function AddAccount({ onClose, onAdded }: { onClose: () => void; onAdded: (a: Account) => void }) {
  const [kind, setKind] = useState<'gmail' | 'other'>('gmail')
  const [incoming, setIncoming] = useState<'imap' | 'pop3'>('imap')
  const [address, setAddress] = useState('')
  const [password, setPassword] = useState('')
  const [imap, setImap] = useState('')
  const [smtp, setSmtp] = useState('')
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const hostPort = (s: string, port: number): [string, number] => { const [h, p] = s.trim().split(':'); return [h ?? '', Number(p) || port] }
  const add = async () => {
    setBusy(true); setProblem(null)
    const [imapHost, imapPort] = hostPort(imap, incoming === 'pop3' ? 995 : 993)
    const [smtpHost, smtpPort] = hostPort(smtp, 465)
    try {
      const added = await coreSend<Account>('POST', '/email/accounts', kind === 'gmail'
        ? { address, preset: 'gmail', password }
        : { address, preset: 'other', incoming, password, imap_host: imapHost, imap_port: imapPort, smtp_host: smtpHost, smtp_port: smtpPort })
      toast(`Added: ${added.address}. Its password is kept in ${added.password?.kept_in === 'keyring' ? 'the system keyring' : 'a file only your user can read'}.`, undefined, 'task-done')
      onAdded(added)
    } catch (e) {
      setProblem((e as Error).message)
    }
    setBusy(false)
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title="Add a mail account" text="Demido signs in first, and keeps the account only if that works. The password is kept in the vault and never shown again."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !address.trim() || !password} onClick={() => void add()}>{busy ? 'Signing in…' : 'Check and add'}</Button></>}>
      <div className="app-stack" style={{ marginBlockStart: 'var(--d-space-16)' }}>
        <Segmented label="Account type" value={kind} onChange={setKind} options={[{ value: 'gmail', label: 'Gmail' }, { value: 'other', label: 'Other (IMAP or POP3)' }]} />
        <label className="d-field"><span className="d-field__label">Address</span><input className="d-input" type="email" autoFocus placeholder="you@example.com" value={address} onChange={(e) => setAddress(e.target.value)} /></label>
        {kind === 'gmail' ? (
          <>
            <label className="d-field"><span className="d-field__label">App password</span><input className="d-input d-input--mono" type="password" autoComplete="off" placeholder="16 letters, as Google shows them" value={password} onChange={(e) => setPassword(e.target.value)} />
              <span className="d-field__help">Made in your Google account under Security, with 2-Step Verification on (<a href="https://myaccount.google.com/apppasswords" target="_blank" rel="noreferrer noopener">myaccount.google.com/apppasswords</a>). Not your Google password.</span></label>
            <Signal level="note">An app password does not work for a work or school account, an account with only security keys, or Advanced Protection; Google discourages app passwords. Demido does not offer "Sign in with Google": that needs Google to verify the app, which costs money every year.</Signal>
          </>
        ) : (
          <>
            <Segmented label="Mail is read by" small value={incoming} onChange={setIncoming} options={[{ value: 'imap', label: 'IMAP' }, { value: 'pop3', label: 'POP3' }]} />
            <label className="d-field"><span className="d-field__label">Incoming server ({incoming === 'pop3' ? 'POP3' : 'IMAP'}, over TLS)</span><input className="d-input d-input--mono" placeholder={incoming === 'pop3' ? 'pop.example.com:995 (or :110, with STLS)' : 'imap.example.com:993 (or :143, with STARTTLS)'} value={imap} onChange={(e) => setImap(e.target.value)} />
              {incoming === 'pop3' && <span className="d-field__help">POP3 has one mailbox and nothing kept on the server but the messages: read and starred are kept in Demido, and deleting is for good. Reading takes nothing off the server.</span>}</label>
            <label className="d-field"><span className="d-field__label">Outgoing server (SMTP, over TLS)</span><input className="d-input d-input--mono" placeholder="smtp.example.com:465 (or :587)" value={smtp} onChange={(e) => setSmtp(e.target.value)} /></label>
            <label className="d-field"><span className="d-field__label">Password</span><input className="d-input d-input--mono" type="password" autoComplete="off" value={password} onChange={(e) => setPassword(e.target.value)} /></label>
          </>
        )}
        {problem && <Signal level="caution">{problem}</Signal>}
      </div>
    </Dialog>
  )
}

export function Email() {
  const { data: accounts, error: accountsError, again: readAccounts } = useRead<Account[]>('/email/accounts')
  const [current, setCurrent] = useState<string | null>(null)
  const account = accounts?.find((a) => a.id === current) ?? accounts?.[0] ?? null
  // Everything of a mailbox is kept under its account and its folder, so an answer that comes late is never shown in
  // another's place.
  const { data: folders = INBOX_ONLY, error: foldersProblem } = useRead<Folder[]>(account && `email/${account.id}/folders`, () => coreGet<Folder[]>(`${base(account!.id)}/folders`).then((f) => (f.length ? f : INBOX_ONLY)))
  const { data: kept = NO_KEPT } = useRead<KeptDraft[]>(account && draftsKey(account.id), () => coreGet<KeptDraft[]>(`${base(account!.id)}/drafts`))
  const [went, setWent] = useState<{ account: string; place: string } | null>(null)
  const place = went && went.account === account?.id ? went.place : INBOX.name
  const setPlace = (to: string) => account && setWent({ account: account.id, place: to })
  const here = account && place !== KEPT ? listKey(account.id, place) : null
  const { data: list = NO_MAIL, error: listError } = useRead<Summary[]>(here, () => coreGet<Summary[]>(`${base(account!.id)}/messages${inFolder(place)}&many=${many(here!)}`))
  const hereNow = useRef(here)
  hereNow.current = here
  const [search, setSearch] = useState<{ in: string; found: Summary[] } | null>(null)
  const found = search && search.in === here ? search.found : null
  const [q, setQ] = useState('')
  const [searching, setSearching] = useState(false)
  const [unread, setUnread] = useState(false)
  const [starred, setStarred] = useState(false)
  const [open, setOpen] = useState<Opened | null>(null)
  /** Which folders are being asked of the server, and what went wrong with it. */
  const [asking, setAsking] = useState<Record<string, boolean>>({})
  const [askError, setAskError] = useState<{ in: string; text: string } | null>(null)
  const reading = Boolean(here && asking[here])
  const error = (askError && askError.in === here ? askError.text : null) ?? listError
  const [forGood, setForGood] = useState<Summary[] | null>(null)
  /** Messages chosen at once in the list (Y16), by UID, in this place. */
  const [picks, setPicks] = useState<{ in: string; uids: number[] } | null>(null)
  const chosen = picks && picks.in === here ? picks.uids : NONE_CHOSEN
  const setChosen = (next: number[] | ((was: number[]) => number[])) => here && setPicks((p) => ({ in: here, uids: typeof next === 'function' ? next(p?.in === here ? p.uids : NONE_CHOSEN) : next }))
  // The one ask panel (I26), beside the open message.
  const [askOpen, setAskOpen] = useState(false)
  const [forwarding, setForwarding] = useState(false)
  const [adding, setAdding] = useState(false)
  const [removing, setRemoving] = useState(false)
  const readOnOpen = useSetting('email.read_on_open', false)
  const folder = folders.find((f) => f.name === place) ?? (place === KEPT ? null : { name: place, role: null })
  const trash = folders.find((f) => f.role === 'trash') ?? null
  const archive = folders.find((f) => f.role === 'archive') ?? folders.find((f) => f.role === 'all') ?? null

  /** Has the core ask the server for what is new, and then reads what it kept of it. `more`: older messages too. */
  const askServer = async (more = false) => {
    if (!account || !here) return
    const asked = many(here) + (more ? PAGE : 0)
    setAsking((a) => ({ ...a, [here]: true }))
    try {
      const got = await coreGet<Summary[]>(`${base(account.id)}/messages${inFolder(place)}&fresh=true&many=${asked}`)
      howFar.set(here, asked)
      goesOn.set(here, got.length >= asked)
      await readNow(here)
      setAskError((e) => (e?.in === here ? null : e))
    } catch (e) {
      setAskError({ in: here, text: (e as Error).message })
    }
    setAsking((a) => ({ ...a, [here]: false }))
  }
  /** Counts what is asked for one at a time, a message to open and a search: only the last one asked for is shown. */
  const opening = useRef(0)
  const looking = useRef(0)
  const stopSearch = () => { looking.current++; setSearch(null); setSearching(false) }
  useEffect(() => {
    opening.current++
    setOpen(null); setQ(''); stopSearch(); setPicks(null)
    // What was kept first, at once; then what is new on the server.
    void askServer()
  }, [here])
  useEffect(keepTheRest, [])
  useEffect(() => {
    // Changed by a model, a schedule or another window: this one shows it too.
    const offs = ['email.marked', 'email.moved', 'email.deleted', 'email.labelled'].map((k) => onCoreEvent(k, (e) => refresh(`email/${e.subject}/in/`)))
    offs.push(onCoreEvent('email.sent', (e) => refresh(`email/${e.subject}/`)))
    offs.push(...['email.account.added', 'email.account.removed'].map((k) => onCoreEvent(k, () => refresh('/email/accounts'))))
    return () => offs.forEach((off) => off())
  }, [])

  /** One message as it is now, in the list, the search and the open message. */
  const change = (m: Summary, patch: Partial<Summary> | null) => {
    const same = (x: Summary) => x.uid === m.uid && x.folder === m.folder && x.account === m.account
    const apply = (all: Summary[]) => (patch ? all.map((x) => (same(x) ? { ...x, ...patch } : x)) : all.filter((x) => !same(x)))
    changeKept<Summary[]>(listKey(m.account, m.folder), (all) => all && apply(all))
    setSearch((f) => (f ? { ...f, found: apply(f.found) } : f))
    setOpen((o) => (o && same(o) ? (patch ? { ...o, ...patch } : null) : o))
  }
  /** What the core has of these now, once it was asked to change them. */
  const settle = (ms: Summary[]) => ms[0] && refresh(listKey(ms[0].account, ms[0].folder))
  const unchoose = (ms: Summary[]) => setPicks((p) => (p && p.in === listKey(ms[0].account, ms[0].folder) ? { ...p, uids: p.uids.filter((u) => !ms.some((m) => m.uid === u)) } : p))
  const mark = async (m: Summary, flags: { seen?: boolean; flagged?: boolean }) => {
    change(m, flags)
    try {
      await coreSend('POST', `${base(m.account)}/messages/${m.uid}/flags${inFolder(m.folder)}`, flags)
    } catch (e) {
      change(m, { seen: m.seen, flagged: m.flagged })
      toast(`Not changed on the server. ${(e as Error).message}`, undefined, 'task-failed')
    }
    settle([m])
  }
  const pick = async (s: Summary) => {
    const mine = ++opening.current
    try {
      const opened = await coreGet<Opened>(`${base(s.account)}/messages/${s.uid}${inFolder(s.folder)}`)
      // Another was picked meanwhile, or the folder left: this one was not looked at.
      if (opening.current !== mine) return
      setOpen(opened)
      if (readOnOpen && !s.seen) void mark(s, { seen: true })
    } catch (e) {
      if (opening.current === mine) toast(`Not opened. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  const moveTo = async (m: Summary, to: Folder) => {
    try {
      await coreSend('POST', `${base(m.account)}/messages/${m.uid}/move${inFolder(m.folder)}`, { to: to.name })
      change(m, null)
      toast(`Moved to ${labelOf(to)}.`, undefined, 'task-done')
    } catch (e) {
      toast(`Not moved. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  /** Into the trash; from the trash (or where there is none, as on POP3), for good, once the person says so. One
      message, or several chosen at once (Y16). */
  const remove = async (ms: Summary[], sure = false) => {
    if (!ms.length) return
    const final = !trash || trash.name === ms[0].folder
    if (final && !sure) { setForGood(ms); return }
    try {
      const { moved_to } = await coreSend<{ moved_to: string | null }>('POST', `${base(ms[0].account)}/chosen/delete`, { folder: ms[0].folder, uids: ms.map((m) => m.uid) })
      ms.forEach((m) => change(m, null))
      unchoose(ms)
      const n = ms.length === 1 ? '' : `${ms.length} messages `
      toast(moved_to ? `${n}Moved to ${labelOf(folders.find((f) => f.name === moved_to) ?? { name: moved_to, role: 'trash' })}.` : `${n}Deleted for good.`, undefined, 'task-done')
    } catch (e) {
      toast(`Not deleted. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  /** Several chosen at once (Y16): marked, or moved. */
  const markMany = async (ms: Summary[], flags: { seen?: boolean; flagged?: boolean }) => {
    ms.forEach((m) => change(m, flags))
    try {
      await coreSend('POST', `${base(ms[0].account)}/chosen/flags`, { folder: ms[0].folder, uids: ms.map((m) => m.uid), ...flags })
      unchoose(ms)
    } catch (e) {
      ms.forEach((m) => change(m, { seen: m.seen, flagged: m.flagged }))
      toast(`Not changed on the server. ${(e as Error).message}`, undefined, 'task-failed')
    }
    settle(ms)
  }
  const moveMany = async (ms: Summary[], to: Folder) => {
    try {
      await coreSend('POST', `${base(ms[0].account)}/chosen/move`, { folder: ms[0].folder, uids: ms.map((m) => m.uid), to: to.name })
      ms.forEach((m) => change(m, null))
      unchoose(ms)
      toast(`${ms.length === 1 ? 'Moved' : `${ms.length} messages moved`} to ${labelOf(to)}.`, undefined, 'task-done')
    } catch (e) {
      toast(`Not moved. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  /** Gmail's labels (Y16): added to the open message, or taken off it. */
  const relabel = async (m: Opened, add: string[], take: string[]) => {
    try {
      const labels = await coreSend<string[]>('POST', `${base(m.account)}/chosen/labels`, { folder: m.folder, uids: [m.uid], add, remove: take })
      setOpen((o) => (o && o.uid === m.uid && o.folder === m.folder && o.account === m.account ? { ...o, labels } : o))
    } catch (e) {
      toast(`Labels not changed. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  const lookFor = async () => {
    if (!account || !here) return
    const words = q.trim()
    if (!words) { stopSearch(); return }
    const mine = ++looking.current
    setSearching(true)
    try {
      const got = await coreGet<Summary[]>(`${base(account.id)}/search${inFolder(place)}&q=${encodeURIComponent(words)}`)
      if (looking.current !== mine) return
      setSearch({ in: here, found: got })
    } catch (e) {
      if (looking.current !== mine) return
      toast(`Not searched. ${(e as Error).message}`, undefined, 'task-failed')
    }
    setSearching(false)
  }
  const write = (patch: Partial<Composing>) => {
    if (!account) return
    startWriting({ draft: null, mode: 'new', account: account.id, to: '', cc: '', bcc: '', subject: '', text: '', in_reply_to: null, references: [], files: [], about: null, ...patch })
  }
  const thread = (m: Opened) => ({ in_reply_to: m.message_id, references: m.message_id ? [...m.references.filter((r) => r !== m.message_id), m.message_id] : m.references })
  /** A reply goes where the message asks answers to go (Reply-To, DECISIONS Y17), else to its sender; to everyone, the
   *  others it went to are in Cc, as mail programs do. Never the person. */
  const reply = (m: Opened, everyone: boolean) => {
    const mine = account?.address.toLowerCase()
    const unique = (people: string[], not: string[]) => [...new Map(people.map((p) => addressOf(p)).filter((a) => a.includes('@') && !/\s/.test(a) && a.toLowerCase() !== mine && !not.includes(a.toLowerCase())).map((a) => [a.toLowerCase(), a])).values()]
    const to = unique(m.reply_to?.trim() ? m.reply_to.split(',') : [m.from], [])
    const cc = everyone ? unique([m.from, ...m.to.split(','), ...m.cc.split(',')], to.map((a) => a.toLowerCase())) : []
    write({ mode: everyone ? 'replyAll' : 'reply', to: to.join(', '), cc: cc.join(', '), subject: re(m.subject, 'Re'), text: quote(m), about: { folder: m.folder, uid: m.uid }, ...thread(m) })
  }
  const forward = async (m: Opened) => {
    const text = `\n\n---------- Forwarded message ----------\nFrom: ${m.from}\nDate: ${when(m.date)}\nSubject: ${m.subject}\nTo: ${m.to}\n\n${m.text}`
    setForwarding(true)
    try {
      const files = await Promise.all(m.files.map(async (name, n) => {
        const res = await fetch(fileUrl(m, n))
        if (!res.ok) throw new Error(`${name} could not be fetched (${res.status}).`)
        const blob = await res.blob()
        return { name, content_type: blob.type || null, base64: await asBase64(blob), size: blob.size }
      }))
      write({ mode: 'forward', subject: re(m.subject, 'Fwd'), text, files })
    } catch (e) {
      toast(`Forwarded without its files. ${(e as Error).message}`, undefined, 'task-failed')
      write({ mode: 'forward', subject: re(m.subject, 'Fwd'), text })
    }
    setForwarding(false)
  }
  const resume = (d: KeptDraft) => account && startWriting({ draft: d.id, mode: d.in_reply_to ? 'reply' : 'new', account: account.id, to: d.to, cc: d.cc, bcc: d.bcc, subject: d.subject, text: d.text, in_reply_to: d.in_reply_to, references: d.references, files: [], about: null })
  const removeAccount = async () => {
    setRemoving(false)
    if (!account) return
    await coreSend('DELETE', base(account.id)).then(() => toast(`${account.address} is no longer in Demido. Its mailbox is as it was.`, undefined, 'task-done'), (e: Error) => toast(`Not removed. ${e.message}`, undefined, 'task-failed'))
    setCurrent(null)
    void readAccounts()
  }
  const added = (a: Account) => { setAdding(false); void readAccounts().then(() => setCurrent(a.id)) }

  if (accountsError && !accounts) return <Page title="Email"><Signal level="caution">The core did not say. {accountsError}</Signal></Page>
  if (!accounts) return <Page title="Email"><p className="app-empty"><Glyph name="task-running" busy /> Reading your accounts…</p></Page>
  if (accounts.length === 0 || !account) {
    return (
      <Page title="Email" lead="Your own mail accounts, read and sent from by Demido."
        about={<><p>A message is shown as text, so its pictures are never loaded. Opening one marks nothing as read unless you turn that on. Sending asks you first and cannot be undone.</p><p>Models can list and search your mail, in any of your accounts, read a message and write one when Settings › Email allows it.</p></>}>
        <Empty icon={Mail} title="No mail account yet" text="Your mail, read as text: folders, search, stars, labels, files and replies in their thread, by IMAP or POP3. Sending always asks you first." action={<Button variant="primary" onClick={() => setAdding(true)}><Icon icon={Plus} />Add a mail account</Button>} />
        {adding && <AddAccount onClose={() => setAdding(false)} onAdded={added} />}
      </Page>
    )
  }

  const shown = (found ?? list).filter((m) => (!unread || !m.seen) && (!starred || m.flagged))
  const title = place === KEPT ? 'Drafts kept here' : folder ? labelOf(folder) : place
  const others = (m: Summary) => folders.filter((f) => f.name !== m.folder)
  const moveItems = (ms: Summary[]): MenuEntry[] => [{ kind: 'label', label: 'Move to' }, ...others(ms[0]).map((f) => ({ label: labelOf(f), lead: <Icon icon={f.role ? ROLE[f.role]?.icon ?? FolderIcon : FolderIcon} size="sm" />, onSelect: () => void (ms.length === 1 ? moveTo(ms[0], f) : moveMany(ms, f)) }))]
  const pop = account.incoming === 'pop3'
  const labels = account.has_labels || account.preset === 'gmail'
  /** Gmail's own labels are the person's folders; `\\Inbox` and the like are Gmail's. */
  const labelName = (l: string) => (l.startsWith('\\') ? l.slice(1) : l)
  const mine = folders.filter((f) => !f.role && f.name !== 'INBOX')
  const picked = shown.filter((m) => chosen.includes(m.uid))
  const choose = (uid: number, on: boolean) => setChosen((c) => (on ? [...new Set([...c, uid])] : c.filter((x) => x !== uid)))
  const finalHere = (m: Summary) => !trash || trash.name === m.folder
  const rowMenu = (m: Summary): MenuEntry[] => [
    { label: 'Open', lead: <Icon icon={MailOpen} size="sm" />, onSelect: () => void pick(m) },
    { label: m.seen ? 'Mark as unread' : 'Mark as read', lead: <Icon icon={m.seen ? Mail : MailOpen} size="sm" />, onSelect: () => void mark(m, { seen: !m.seen }) },
    { label: m.flagged ? 'Remove the star' : 'Star', lead: <Icon icon={Star} size="sm" />, onSelect: () => void mark(m, { flagged: !m.flagged }) },
    ...(archive && archive.name !== m.folder ? [{ label: `Move to ${labelOf(archive)}`, lead: <Icon icon={Archive} size="sm" />, onSelect: () => void moveTo(m, archive) }] : []),
    { label: chosen.includes(m.uid) ? 'Leave out of the chosen' : 'Choose, with others', lead: <Icon icon={Mails} size="sm" />, onSelect: () => choose(m.uid, !chosen.includes(m.uid)) },
    { kind: 'sep' },
    { label: 'Copy the sender', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(addressOf(m.from)) },
    { label: 'Copy the subject', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(m.subject) },
    { kind: 'sep' },
    { label: finalHere(m) ? 'Delete for good…' : 'Move to the trash', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => void remove([m]) },
  ]
  const act = (label: string, icon: LucideIcon, run: () => void, on?: boolean): ReactNode => (
    <Tip label={label} side="bottom"><Button variant="ghost" size="sm" iconOnly pressed={on} aria-label={label} onClick={run}><Icon icon={icon} /></Button></Tip>
  )
  const chip = (on: boolean, set: (v: boolean) => void, text: string, icon: LucideIcon) => (
    <button type="button" className="d-chip email__chip" aria-pressed={on} onClick={() => set(!on)}><Icon icon={icon} size="sm" />{text}</button>
  )
  const sent = folder?.role === 'sent' || folder?.role === 'drafts'

  return (
    <div className="app-split email" data-ask={askOpen && open ? '' : undefined}>
      <aside className="app-side" aria-label="Accounts and folders">
        <Menu
          trigger={<button type="button" className="email__account"><span className="d-avatar">{account.label.slice(0, 2)}</span><span className="d-row__text"><span className="d-row__title">{account.label}</span><span className="d-row__sub">{account.address} · {account.preset === 'gmail' ? 'Gmail' : account.imap_host}</span></span><Icon icon={ChevronDown} size="sm" /></button>}
          items={[
            { kind: 'label', label: 'Show mail from' },
            ...accounts.map((a, i) => ({ label: a.label, hint: i === 0 ? 'models use this one' : a.address, checked: a.id === account.id, onSelect: () => setCurrent(a.id) })),
            { kind: 'sep' },
            { label: 'Add an account…', lead: <Icon icon={Plus} size="sm" />, onSelect: () => setAdding(true) },
            { label: `Remove ${account.label}…`, lead: <Icon icon={Trash2} size="sm" />, onSelect: () => setRemoving(true) },
          ]}
        />
        <Button variant="primary" onClick={() => write({})}><Icon icon={PenLine} />Write</Button>
        <div className="app-side__scroll">
          <ul className="d-list">
            {folders.map((f) => (
              <li key={f.name}><button type="button" className="d-row d-row--compact" aria-current={place === f.name} onClick={() => setPlace(f.name)} title={f.name}>
                <span className="d-row__lead"><Icon icon={f.role ? ROLE[f.role]?.icon ?? FolderIcon : FolderIcon} /></span><span className="d-row__text"><span className="d-row__title">{labelOf(f)}</span></span>
                <span className="d-row__meta">{place === f.name && f.role === 'inbox' ? list.filter((m) => !m.seen).length || '' : ''}</span>
              </button></li>
            ))}
          </ul>
          <p className="d-list__label">In Demido</p>
          <ul className="d-list">
            <li><button type="button" className="d-row d-row--compact" aria-current={place === KEPT} onClick={() => { setPlace(KEPT); refresh(draftsKey(account.id)) }}>
              <span className="d-row__lead"><Icon icon={PenLine} /></span><span className="d-row__text"><span className="d-row__title">Drafts kept here</span></span><span className="d-row__meta">{kept.length || ''}</span>
            </button></li>
          </ul>
          {foldersProblem && <p className="d-type-caption d-text-tertiary" style={{ paddingInline: 'var(--d-space-8)' }}>Only the inbox: the folders were not read. {foldersProblem}</p>}
        </div>
        <label className="d-check email__images"><Switch label="Mark a message read when I open it" checked={readOnOpen} onChange={(v) => setSetting('email.read_on_open', v)} /><span className="d-check__text">Mark read when I open one<small>{readOnOpen ? 'Opening a message marks it read on the server.' : 'Off: opening changes nothing on the server.'}</small></span></label>
        <p className="app-side__foot">Pictures in mail are never loaded. What you change here is changed on the server.</p>
      </aside>

      <div className="app-side email__list" aria-label={place === KEPT ? 'Drafts' : 'Messages'}>
        {place === KEPT ? (
          <>
            <div className="app-side__head"><span className="d-type-headline">{title}</span><span className="d-type-caption d-text-tertiary">{kept.length} {kept.length === 1 ? 'draft' : 'drafts'}</span></div>
            <div className="app-side__scroll">
              <ul className="d-list">
                {kept.map((d) => (
                  <li key={d.id}>
                    <ContextMenu items={[
                      { label: 'Go on writing', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => resume(d) },
                      { kind: 'sep' },
                      { label: 'Throw it away', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => void coreSend('DELETE', `${base(account.id)}/drafts/${encodeURIComponent(d.id)}`).then(() => refresh(draftsKey(account.id)), (e: Error) => toast(`Not deleted. ${e.message}`, undefined, 'task-failed')) },
                    ]}>
                      <button type="button" className="d-row" onClick={() => resume(d)}>
                        <span className="d-row__text"><span className="d-row__title">To: {d.to || 'nobody yet'}</span><span className="d-row__sub" style={{ color: 'var(--d-color-text-secondary)' }}>{d.subject || '(no subject)'}</span></span>
                        <span className="d-row__meta" style={{ display: 'grid', justifyItems: 'end', gap: 2 }}>{when(d.updated_at)}<span className="d-badge d-badge--outline">draft</span></span>
                      </button>
                    </ContextMenu>
                  </li>
                ))}
              </ul>
              {!kept.length && <Empty icon={PenLine} title="No drafts" text="Close a message you are writing and it is kept here, without its files." />}
            </div>
          </>
        ) : (
          <>
            <form className="d-input-wrap" role="search" onSubmit={(e) => { e.preventDefault(); void lookFor() }}>
              <Icon icon={Search} />
              <input className="d-input" type="search" placeholder={pop ? 'Search what Demido has kept' : `Search ${title.toLowerCase()} on the server`} aria-label="Search mail" value={q}
                onChange={(e) => { setQ(e.target.value); if (!e.target.value) stopSearch() }} onKeyDown={(e) => { if (e.key === 'Escape' && q && !e.nativeEvent.isComposing) { e.preventDefault(); setQ(''); stopSearch() } }} />
            </form>
            {picked.length > 0 ? (
              <div className="email__filters email__chosen" role="toolbar" aria-label="What to do with the messages chosen">
                <span className="d-type-caption">{picked.length} chosen</span>
                {act('Mark them read', MailOpen, () => void markMany(picked, { seen: true }))}
                {act('Mark them unread', Mail, () => void markMany(picked, { seen: false }))}
                {act('Star them', Star, () => void markMany(picked, { flagged: true }))}
                {archive && archive.name !== picked[0].folder && act(`Move them to ${labelOf(archive)}`, Archive, () => void moveMany(picked, archive))}
                {!pop && <Menu trigger={<Button variant="ghost" size="sm" iconOnly aria-label="Move them to"><Icon icon={FolderInput} /></Button>} items={moveItems(picked)} />}
                {act(finalHere(picked[0]) ? 'Delete them for good…' : 'Move them to the trash', Trash2, () => void remove(picked))}
                <span className="app-spacer" />
                <Button size="sm" variant="ghost" onClick={() => setChosen(chosen.length === shown.length ? [] : shown.map((m) => m.uid))}>{chosen.length === shown.length ? 'Choose none' : 'Choose all'}</Button>
                <Tip label="Choose none"><Button size="sm" variant="ghost" iconOnly aria-label="Choose none" onClick={() => setChosen([])}><Icon icon={X} size="sm" /></Button></Tip>
              </div>
            ) : (
              <div className="email__filters">
                {chip(unread, setUnread, 'Unread', Mail)}
                {chip(starred, setStarred, 'Starred', Star)}
                <span className="app-spacer" />
                <Tip label={pop ? 'Ask the POP3 server for what is new' : 'Ask the server for what is new'}><Button size="sm" variant="ghost" disabled={reading} onClick={() => void askServer()}><Icon icon={RefreshCw} size="sm" />{reading ? 'Reading…' : 'Read again'}</Button></Tip>
              </div>
            )}
            <div className="app-side__head">
              <span className="d-type-headline">{found ? `Found in ${title}` : title}</span>
              <span className="d-type-caption d-text-tertiary">{searching ? 'Searching…' : found ? <>{shown.length} found · <button type="button" className="app-link" onClick={() => { setQ(''); stopSearch() }}>show all</button></> : `${shown.length} newest`}</span>
            </div>
            {error && <Signal level="caution">{error}</Signal>}
            <div className="app-side__scroll">
              <ul className="d-list">
                {shown.map((m) => (
                  <li key={`${m.account}-${m.folder}-${m.uid}`} className="email__row">
                    <input type="checkbox" className="email__pick" aria-label={`Choose “${m.subject || '(no subject)'}”`} checked={chosen.includes(m.uid)} data-shown={chosen.length ? '' : undefined} onChange={(e) => choose(m.uid, e.target.checked)} />
                    <ContextMenu items={rowMenu(m)}>
                      <button type="button" className="d-row" aria-current={open?.uid === m.uid && open.folder === m.folder} onClick={(e) => { if (e.shiftKey || e.ctrlKey || e.metaKey) { e.preventDefault(); choose(m.uid, !chosen.includes(m.uid)) } else void pick(m) }}>
                        <span className="d-row__text">
                          <span className="d-row__title" style={{ fontWeight: m.seen ? undefined : 'var(--d-font-weight-semibold)' }}>{sent ? `To: ${m.to || 'nobody'}` : m.from || '(no sender)'}{m.flagged && <Icon icon={Star} size="sm" label="Starred" />}</span>
                          <span className="d-row__sub" style={{ color: 'var(--d-color-text-secondary)' }}>{m.subject || '(no subject)'}</span>
                        </span>
                        <span className="d-row__meta">{when(m.date)}</span>
                      </button>
                    </ContextMenu>
                  </li>
                ))}
              </ul>
              {!shown.length && !reading && !searching && (found || unread || starred
                ? <p className="app-empty">Nothing here matches.</p>
                : <Empty icon={Inbox} title="Nothing read yet" action={<Button size="sm" onClick={() => void askServer()}>Read {title.toLowerCase()}</Button>} />)}
              {(reading || searching) && !shown.length && <Skeleton rows={6} />}
              {!found && !searching && here && goesOn.get(here) && <Button size="sm" variant="ghost" disabled={reading} onClick={() => void askServer(true)}>{reading ? 'Reading…' : 'Show older mail'}</Button>}
            </div>
          </>
        )}
      </div>

      <section className="chat" style={{ gridTemplateRows: open ? 'auto auto minmax(0, 1fr)' : 'minmax(0, 1fr)' }} aria-label="Message">
        {open ? (
          <>
            <header className="chat__head"><span className="chat__title">{open.subject || '(no subject)'}</span><span className="app-spacer" /><Tip label="Close the message"><Button size="sm" variant="ghost" iconOnly aria-label="Close the message" onClick={() => setOpen(null)}><Icon icon={X} /></Button></Tip></header>
            <div className="email__actions" role="toolbar" aria-label="What to do with this message">
              <Button size="sm" onClick={() => reply(open, false)}><Icon icon={Reply} size="sm" />Reply</Button>
              <Button size="sm" variant="ghost" onClick={() => reply(open, true)}><Icon icon={ReplyAll} size="sm" />Reply to everyone</Button>
              <Button size="sm" variant="ghost" disabled={forwarding} onClick={() => void forward(open)}><Icon icon={Forward} size="sm" />{forwarding ? 'Fetching its files…' : 'Forward'}</Button>
              <span className="browser__sep" />
              {archive && archive.name !== open.folder && act(`Move to ${labelOf(archive)}`, Archive, () => void moveTo(open, archive))}
              {act(finalHere(open) ? 'Delete for good…' : 'Move to the trash', Trash2, () => void remove([open]))}
              {act(open.seen ? 'Mark as unread' : 'Mark as read', open.seen ? Mail : MailOpen, () => void mark(open, { seen: !open.seen }))}
              {act(open.flagged ? 'Remove the star' : 'Star', Star, () => void mark(open, { flagged: !open.flagged }), open.flagged)}
              {!pop && <Menu trigger={<Button variant="ghost" size="sm" iconOnly aria-label="Move to"><Icon icon={FolderInput} /></Button>} items={moveItems([open])} />}
              {labels && <Menu trigger={<Button variant="ghost" size="sm" iconOnly aria-label="Labels"><Icon icon={Tag} /></Button>} items={[
                { kind: 'label', label: 'Gmail labels' },
                ...mine.map((f) => ({ label: labelOf(f), checked: open.labels.includes(f.name), onSelect: () => void (open.labels.includes(f.name) ? relabel(open, [], [f.name]) : relabel(open, [f.name], [])) })),
              ]} />}
              <span className="browser__sep" />
              <Tip label="Ask about this message, beside it" side="bottom"><Button size="sm" variant="ghost" pressed={askOpen} onClick={() => setAskOpen(!askOpen)}><Icon icon={MessageCircleQuestion} size="sm" />Ask Demido</Button></Tip>
            </div>
            <div className="app-page"><div className="app-page__inner app-page__inner--narrow" style={{ gap: 'var(--d-space-16)' }}>
              <div className="app-row"><span className="d-avatar">{open.from.slice(0, 2)}</span><div className="app-stack" style={{ gap: 0, minWidth: 0 }}><span style={{ fontWeight: 'var(--d-font-weight-medium)' }}>{open.from}</span><span className="d-type-caption d-text-tertiary d-mono">to {open.to}{open.cc ? ` · cc ${open.cc}` : ''} · {when(open.date)}</span></div><span className="app-spacer" /><span className="d-untrusted">From an email · treated as data</span></div>
              {labels && open.labels.length > 0 && (
                <div className="app-row" style={{ flexWrap: 'wrap', gap: 'var(--d-space-4)' }} aria-label="Gmail labels">
                  {open.labels.map((l) => (
                    <span key={l} className="d-chip"><Icon icon={Tag} size="sm" />{labelName(l)}
                      {!l.startsWith('\\') && <button type="button" className="mk__mini" style={{ opacity: 1 }} aria-label={`Take the label ${l} off`} onClick={() => void relabel(open, [], [l])}><Icon icon={X} size="sm" /></button>}</span>
                  ))}
                </div>
              )}
              <div className="d-prose" style={{ whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>{open.text || '(The message has no text.)'}</div>
              {open.files.length > 0 && (
                <div className="app-stack" style={{ gap: 'var(--d-space-6)' }}>
                  <span className="d-type-caption d-text-secondary">{open.files.length === 1 ? 'A file with it' : `${open.files.length} files with it`}: saved, never opened here.</span>
                  <div className="app-row" style={{ flexWrap: 'wrap' }}>{open.files.map((f, n) => <a key={`${f}-${n}`} className="d-chip" href={fileUrl(open, n)} download={f}><Icon icon={Paperclip} size="sm" />{f}</a>)}</div>
                </div>
              )}
              <div className="app-row"><Button onClick={() => reply(open, false)}><Icon icon={Reply} />Reply</Button><Button variant="ghost" disabled={forwarding} onClick={() => void forward(open)}><Icon icon={Forward} />{forwarding ? 'Fetching its files…' : 'Forward'}</Button></div>
            </div></div>
          </>
        ) : (
          <div className="app-stack" style={{ placeContent: 'center', justifyItems: 'center', padding: 'var(--d-space-24)' }}>
            <Empty icon={MailOpen} title="No message open" text="Pick one in the list. Hold Ctrl or Shift as you press to choose several." />
          </div>
        )}
      </section>
      {askOpen && open && <AskBeside about={{ kind: 'mail', account: open.account, folder: open.folder, uid: open.uid }} title={`About “${open.subject || '(no subject)'}”`} onClose={() => setAskOpen(false)}
        suggestions={['What do they want from me, and by when?', 'Sum it up in two lines.', 'Draft a reply for me to look at. Do not send it.']} />}
      <Compose accounts={accounts} onSent={(id) => refresh(`email/${id}/`)} />
      {adding && <AddAccount onClose={() => setAdding(false)} onAdded={added} />}
      {forGood && <Dialog open onOpenChange={(o) => !o && setForGood(null)} title={forGood.length === 1 ? 'Delete it for good?' : `Delete ${forGood.length} messages for good?`}
        text={`${forGood.length === 1 ? `"${forGood[0].subject || '(no subject)'}" is` : 'They are'} taken off the server${trash ? ` from ${labelOf(trash)}` : pop ? ' (POP3 has no trash)' : ''}. ${forGood.length === 1 ? 'It' : 'They'} cannot be had back.`}
        actions={<><Button onClick={() => setForGood(null)}>Keep {forGood.length === 1 ? 'it' : 'them'}</Button><Button variant="danger" onClick={() => { const ms = forGood; setForGood(null); void remove(ms, true) }}>Delete for good</Button></>} />}

      {removing && <Dialog open onOpenChange={(o) => !o && setRemoving(false)} title={`Remove ${account.address} from Demido?`} text="Its password, its drafts and what Demido kept of its mail are deleted. The mailbox itself is not touched." actions={<><Button onClick={() => setRemoving(false)}>Cancel</Button><Button variant="danger" onClick={() => void removeAccount()}>Remove</Button></>} />}
    </div>
  )
}

export const feature: Feature = {
  id: 'email', title: 'Email', icon: Mail, group: 'connect', order: 1, path: 'email', Page: Email,
  settings: [
    {
      id: 'email', title: 'Email', order: 6.7,
      settings: [
        {
          id: 'email.read_on_open', type: 'switch', label: 'Mark a message read when I open it', default: false,
          desc: 'Off: opening a message on the Email screen changes nothing on the server.',
          details: 'Default off. On: opening a message marks it read on the server, as other mail programs do, so it shows as read on your phone too. A model reading your mail never marks anything, either way.',
        },
      ],
    },
  ],
}
