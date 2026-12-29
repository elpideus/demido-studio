/* What mail is made of, and how it is put in words: folders and their names, people out of an address line, a message's
   text split into what is written and what is quoted. Nothing here asks the core for anything. */
import type { LucideIcon } from 'lucide-react'
import { AlertOctagon, Archive, FileText, Folder as FolderIcon, Inbox, Mails, Send, Star, Tag, Trash2 } from 'lucide-react'
import { longTime } from '@/ui/format'

export interface Summary { account: string; folder: string; uid: number; from: string; to: string; cc: string; subject: string; date: number | null; seen: boolean; size: number; flagged: boolean }
export interface Opened extends Summary { text: string; files: string[]; message_id: string | null; references: string[]; labels: string[]; reply_to?: string }
export interface Folder { name: string; role: string | null }
/** Where a message is: its number counts only within its folder. */
export type At = Pick<Summary, 'account' | 'folder' | 'uid'>

export const idOf = (m: At) => `${m.account}/${m.folder}/${m.uid}`
/** The other way round. A folder's name may have strokes of its own. */
export function atOf(id: string | null): At | null {
  const [, account, folder, uid] = /^([^/]+)\/(.+)\/(\d+)$/.exec(id ?? '') ?? []
  return account && folder && uid ? { account, folder, uid: Number(uid) } : null
}

/* ───────── folders ───────── */

/** The places every mailbox has, in the order they are shown. */
export const ROLES: Record<string, { label: string; icon: LucideIcon }> = {
  inbox: { label: 'Inbox', icon: Inbox }, flagged: { label: 'Starred', icon: Star }, sent: { label: 'Sent', icon: Send }, archive: { label: 'Archive', icon: Archive },
  all: { label: 'All mail', icon: Mails }, drafts: { label: 'Drafts on the server', icon: FileText }, junk: { label: 'Junk', icon: AlertOctagon }, trash: { label: 'Trash', icon: Trash2 },
}
export const INBOX: Folder = { name: 'INBOX', role: 'inbox' }
export const labelOf = (f: Folder) => (f.role && ROLES[f.role] ? ROLES[f.role]!.label : f.name.replace(/^\[(Gmail|Google Mail)\]\//, ''))
export const iconOf = (f: Folder, labels = false): LucideIcon => (f.role ? ROLES[f.role]?.icon : undefined) ?? (labels ? Tag : FolderIcon)
/** Gmail's own labels begin with a stroke (`\Inbox`); the others are the person's. */
export const labelName = (l: string) => (l.startsWith('\\') ? l.slice(1) : l)

/* ───────── the core's paths ───────── */

export const base = (account: string) => `/email/accounts/${encodeURIComponent(account)}`
export const inFolder = (folder: string) => `?folder=${encodeURIComponent(folder)}`
export const fileUrl = (m: At, n: number) => `/api/v1${base(m.account)}/messages/${m.uid}/files/${n}${inFolder(m.folder)}`

/* ───────── people ───────── */

export interface Person { name: string; address: string }
/** The people in an address line: `"Nair, Priya" <priya@example.org>, sam@example.org`. A comma within quotes parts nobody. */
export function people(line: string): Person[] {
  const parts: string[] = []
  let part = '', quoted = false, inside = false
  for (const c of line) {
    if (c === '"') quoted = !quoted
    else if (c === '<' && !quoted) inside = true
    else if (c === '>' && !quoted) inside = false
    if ((c === ',' || c === ';') && !quoted && !inside) { parts.push(part); part = '' } else part += c
  }
  return [...parts, part].map((p) => p.trim()).filter(Boolean).map((p) => {
    const [, name, address] = /^(.*?)\s*<([^>]*)>\s*$/.exec(p) ?? []
    if (address === undefined) return { name: '', address: p }
    return { name: name!.replace(/^["']|["']$/g, '').replace(/\\(.)/g, '$1').trim(), address: address.trim() }
  })
}
export const addressOf = (who: string) => people(who)[0]?.address ?? who.trim()
/** Who it is, in as few words as say it: the name, or the address where there is none. */
export const nameOf = (who: string) => { const p = people(who)[0]; return p ? p.name || p.address : '' }
/** "Anna, Ben and 3 more". */
export function namesOf(line: string, most = 2): string {
  const all = people(line).map((p) => p.name || p.address)
  return all.length > most + 1 ? `${all.slice(0, most).join(', ')} and ${all.length - most} more` : all.join(', ')
}
/** As it is written in To: a name with a comma in it needs its quotes. */
export const written = (p: Person) => (p.name ? `${/[,;<>"@]/.test(p.name) ? `"${p.name.replace(/"/g, '')}"` : p.name} <${p.address}>` : p.address)

/* ───────── answering ───────── */

export const quote = (m: Opened) => `\n\nOn ${m.date ? longTime(m.date) : 'an earlier day'}, ${m.from} wrote:\n${m.text.split('\n').map((l) => `> ${l}`).join('\n')}`
export const passedOn = (m: Opened) => `\n\n---------- Forwarded message ----------\nFrom: ${m.from}\nDate: ${m.date ? longTime(m.date) : 'not said'}\nSubject: ${m.subject}\nTo: ${m.to}\n\n${m.text}`
export const re = (subject: string, mark: 'Re' | 'Fwd') => (new RegExp(`^${mark}:`, 'i').test(subject.trim()) ? subject : `${mark}: ${subject}`)

const MARKS = /^\s*(?:(?:re|aw|sv|vs|antw|fwd?|wg|tr|rv|r|i)(?:\[\d+\])?\s*:\s*)+/i
/** A subject to show: something is always said, also of an answer to a message that had none. */
/** An account's name or address within a sentence or a menu: a very long one would be most of it. */
export const calledIn = (label: string, most = 40) => ([...label].length > most ? `${[...label].slice(0, most - 1).join('').trimEnd()}…` : label)
export const titleOf = (subject: string) => { const s = subject.trim(); return !s ? '(no subject)' : s.replace(MARKS, '').trim() ? s : `${s} (no subject)` }
/** A subject without what answering and passing on put before it. */
export const bare = (subject: string) => subject.replace(MARKS, '').replace(/\s+/g, ' ').trim().toLocaleLowerCase()

/** The messages that belong with this one: the same subject, at least one of them an answer, and somebody in both besides the
    person. The core does not say which conversation a listed message is of, so this is told by what they say. */
export function together(m: Summary, pool: readonly Summary[], mine: ReadonlySet<string>): Summary[] {
  const about = bare(m.subject)
  if (!about) return []
  const who = (x: Summary) => [x.from, x.to, x.cc].flatMap(people).map((p) => p.address.toLowerCase()).filter((a) => !mine.has(a))
  const near = new Set(who(m))
  const found = new Map<string, Summary>()
  for (const x of pool) if (x.account === m.account && idOf(x) !== idOf(m) && bare(x.subject) === about && who(x).some((a) => near.has(a))) found.set(idOf(x), x)
  const all = [...found.values()]
  return [m, ...all].some((x) => MARKS.test(x.subject)) ? all.sort((a, b) => (a.date ?? 0) - (b.date ?? 0)) : []
}

/* ───────── a message's text ───────── */

export interface Piece { kind: 'said' | 'quoted'; text: string }
/** What is written, and what is quoted under or between it. The line that says who wrote what is quoted goes with it. */
export function pieces(text: string): Piece[] {
  const lines = text.replace(/\r\n?/g, '\n').split('\n')
  const out: Piece[] = []
  const add = (kind: Piece['kind'], some: string[]) => { const t = some.join('\n').replace(/^\n+|\s+$/g, ''); if (t) out.push({ kind, text: t }) }
  let said: string[] = []
  for (let i = 0; i < lines.length; i++) {
    if (!lines[i]!.startsWith('>')) { said.push(lines[i]!); continue }
    let end = i
    // An empty line between two that are quoted belongs to them.
    for (let j = i; j < lines.length && (lines[j]!.startsWith('>') || !lines[j]!.trim()); j++) if (lines[j]!.startsWith('>')) end = j
    const last = said.findLastIndex((l) => l.trim())
    // "On Friday, Anna wrote:", on one line or broken over two.
    const opener = last >= 0 && said[last]!.trim().endsWith(':') && said[last]!.length < 200 ? (last > 0 && said[last - 1]!.trim() && !/^(on|am|le|el|il|op|den)\b/i.test(said[last]!.trim()) && /^(on|am|le|el|il|op|den)\b/i.test(said[last - 1]!.trim()) ? last - 1 : last) : said.length
    add('said', said.slice(0, opener))
    add('quoted', [...said.slice(opener), ...lines.slice(i, end + 1).map((l) => l.replace(/^> ?/, ''))])
    said = []
    i = end
  }
  add('said', said)
  return out
}

/** A text cut where its addresses are: those of the web, and those of people. */
export function linked(text: string): (string | { web: string } | { mail: string })[] {
  const out: (string | { web: string } | { mail: string })[] = []
  let from = 0
  for (const m of text.matchAll(/https?:\/\/[^\s<>"“”]+|[\p{L}\p{N}._%+-]+@[\p{L}\p{N}-]+(?:\.[\p{L}\p{N}-]+)+/gu)) {
    // The full stop after an address ends the sentence; a bracket is its own only where it was opened in it.
    let it = m[0].replace(/[.,;:!?'*_]+$/, '')
    while (/[)\]]$/.test(it) && (it.match(/[([]/g)?.length ?? 0) < (it.match(/[)\]]/g)?.length ?? 0)) it = it.slice(0, -1).replace(/[.,;:!?]+$/, '')
    if (m.index > from) out.push(text.slice(from, m.index))
    out.push(it.startsWith('http') ? { web: it } : { mail: it })
    from = m.index + it.length
  }
  if (from < text.length) out.push(text.slice(from))
  return out
}
