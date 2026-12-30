/* What mail is made of, and how it is put in words: folders and their names, people out of an address line, a message's
   text split into what is written and what is quoted. Nothing here asks the core for anything. */
import type { LucideIcon } from 'lucide-react'
import { AlertOctagon, Archive, FileText, Folder as FolderIcon, Inbox, Mails, Send, Star, Tag, Trash2 } from 'lucide-react'
import { longTime } from '@/ui/format'

export interface Summary {
  account: string; folder: string; uid: number
  /** How its folder was numbered when it was listed: its number means it only together with this (DECISIONS Y27). */
  validity?: number
  from: string; to: string; cc: string; subject: string; date: number | null; seen: boolean; size: number; flagged: boolean
  answered?: boolean; forwarded?: boolean; has_files?: boolean
  /** The first words of its text. `null`: not known yet. */
  preview?: string | null
  /** Put off until then, and when it came back from that. */
  snoozed_until?: number | null; back_at?: number | null
  /** Those with the same one are a conversation. */
  thread?: string | null
}
/** How to get off a mailing list: a page, or an address to write to. `at_once`: the page does it without being opened. */
export interface Unsubscribe { page: string | null; mail: string | null; at_once: boolean }
export interface Opened extends Summary { text: string; files: string[]; message_id: string | null; references: string[]; labels: string[]; reply_to?: string; /** It has a layout of its own (letter.tsx). */ layout?: boolean; unsubscribe?: Unsubscribe | null }
/** `unseen`, `total`: how many are not read, and how many there are, as its server counts them. `delim`: what parts its name
    from the folder it is in. */
export interface Folder { name: string; role: string | null; unseen?: number | null; total?: number | null; delim?: string | null }
/** Where a message is: its number counts only within its folder, as that was numbered. */
export type At = Pick<Summary, 'account' | 'folder' | 'uid' | 'validity'>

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
export const labelOf = (f: Folder) => (f.role && ROLES[f.role] ? ROLES[f.role]!.label : (f.delim && f.delim !== '/' ? f.name.split(f.delim).join('/') : f.name).replace(/^\[(Gmail|Google Mail)\]\//, ''))
/** A folder's own name, without those it is in. */
export const lastName = (f: Folder) => (f.delim ? f.name.split(f.delim).at(-1)! : f.name)
export const iconOf = (f: Folder, labels = false): LucideIcon => (f.role ? ROLES[f.role]?.icon : undefined) ?? (labels ? Tag : FolderIcon)
/** Gmail's own labels begin with a stroke (`\Inbox`); the others are the person's. */
export const labelName = (l: string) => (l.startsWith('\\') ? l.slice(1) : l)

/* ───────── the core's paths ───────── */

export const base = (account: string) => `/email/accounts/${encodeURIComponent(account)}`
export const inFolder = (folder: string) => `?folder=${encodeURIComponent(folder)}`
/** A message by its number, and how its folder was numbered then: the core says so when that has changed since. */
export const whereIn = (m: At) => `${inFolder(m.folder)}${m.validity ? `&validity=${m.validity}` : ''}`
export const messagePath = (m: At, what = '') => `${base(m.account)}/messages/${m.uid}${what}${whereIn(m)}`
export const fileUrl = (m: At, n: number) => `/api/v1${messagePath(m, `/files/${n}`)}`
/** The whole message as it was sent. */
export const sourceUrl = (m: At) => `/api/v1${messagePath(m, '/source')}`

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
/** Whether a mail can be sent to it, as far as its look tells. */
export const isAddress = (text: string) => /^[^\s@,;<>]+@[^\s@,;<>]+\.[^\s@.,;<>]{2,}$/.test(text.trim())
/** Every address that is the person's, in these accounts. */
export const ownOf = (...accounts: { address: string; also?: string[] }[]): Set<string> => new Set(accounts.flatMap((a) => [a.address, ...(a.also ?? [])]).map((a) => a.toLowerCase()))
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

/** People as the line they are written in, each closed by a comma: the box they are typed in shows those as whole. */
export const joined = (all: Person[]) => (all.length ? `${all.map(written).join(', ')}, ` : '')
/** A line that was written before, whole: only its last one may still be half typed. */
export const closed = (line: string) => { const all = people(line); return all.every((p) => isAddress(p.address)) ? joined(all) : line }

/* ───────── answering ───────── */

export const quote = (m: Opened) => `\n\nOn ${m.date ? longTime(m.date) : 'an earlier day'}, ${m.from} wrote:\n${m.text.split('\n').map((l) => `> ${l}`).join('\n')}`
export const passedOn = (m: Opened) => `\n\n---------- Forwarded message ----------\nFrom: ${m.from}\nDate: ${m.date ? longTime(m.date) : 'not said'}\nSubject: ${m.subject}\nTo: ${m.to}\n\n${m.text}`
export const re = (subject: string, mark: 'Re' | 'Fwd') => (new RegExp(`^${mark}:`, 'i').test(subject.trim()) ? subject : `${mark}: ${subject}`)

/** What is put under a mail, by the convention every mail program knows: a line of two strokes and a space. */
export const SIGNED = '\n\n-- \n'
/** A text with another signature in the place of the one it has: above what it quotes, as answers are written. */
export function signed(text: string, was: string, now: string): string {
  const old = was.trim() ? SIGNED + was.trim() : '', next = now.trim() ? SIGNED + now.trim() : ''
  if (old && text.includes(old)) return text.replace(old, () => next)
  const at = text.search(QUOTED)
  return at < 0 ? text.trimEnd() + next : text.slice(0, at) + next + text.slice(at)
}
/** Where what is quoted or passed on begins, in a mail that is being written. */
export const QUOTED = /\n\n(On [^\n]* wrote:\n|---------- Forwarded message ----------\n)/

/** What answering and passing on put before a subject, in the languages mail comes in. */
const MARKS = /^\s*(?:(?:re|aw|sv|vs|antw|fwd?|wg|tr|rv|r|i)(?:\[\d+\])?\s*:\s*)+/i
/** An account's name or address within a sentence or a menu: a very long one would be most of it. */
export const calledIn = (label: string, most = 40) => ([...label].length > most ? `${[...label].slice(0, most - 1).join('').trimEnd()}…` : label)
/** A subject to show: something is always said, also of an answer to a message that had none. */
export const titleOf = (subject: string) => { const s = subject.trim(); return !s ? '(no subject)' : s.replace(MARKS, '').trim() ? s : `${s} (no subject)` }
/** The rows of a list: each a message, or a conversation of several under the newest of them that is listed. */
export interface Row { m: Summary; all: Summary[] }
export function inRows(list: readonly Summary[], together: boolean): Row[] {
  if (!together) return list.map((m) => ({ m, all: [m] }))
  const rows: Row[] = [], of = new Map<string, Row>()
  for (const m of list) {
    const key = m.thread ? `${m.account}/${m.thread}` : null, had = key ? of.get(key) : undefined
    if (had) { had.all.push(m); continue }
    const row = { m, all: [m] }
    rows.push(row)
    if (key) of.set(key, row)
  }
  return rows
}
/** Who wrote in a conversation, the first first, each once: "Anna, Ben, you". */
export function voices(all: readonly Summary[], mine: ReadonlySet<string>, most = 3): string {
  const names = [...new Map([...all].sort((a, b) => (a.date ?? 0) - (b.date ?? 0)).map((m) => { const p = people(m.from)[0]; return [p?.address.toLowerCase() ?? '', p] as const })).entries()]
    .map(([address, p]) => (mine.has(address) ? 'you' : (p?.name && !/@/.test(p.name) ? p.name.replace(/^.*,\s*/, '').split(/\s+/)[0]! : p?.name || p?.address) || '(no sender)'))
  return names.length > most ? `${names[0]} … ${names.slice(-most + 1).join(', ')}` : names.join(', ')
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
