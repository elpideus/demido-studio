/* What the one search shows (DECISIONS I38): everything found, from the window and from the core, as rows of one shape;
   which of them come first, what stands under which heading, and what stays where it is when a later answer comes in.
   Nothing here draws or asks: `launcher.tsx` does. */
import type { LucideIcon } from 'lucide-react'
import { AppWindow, AudioLines, BookOpen, Box, CalendarClock, Cloud, Coins, Cpu, Download, File as FileIcon, FileText, Folder, Globe, KeyRound, ListPlus, Mail, MessageCircle, MessageSquare, Scale, Search, Server, Settings, Share2, Star, Users, UserRound, Wrench } from 'lucide-react'
import { near, plain, score } from '@/data/find'
import type { Answer, Hit, Part } from '@/data/search-all'
import { count as figures } from '@/ui/format'

/** What can be looked through by itself, in the order it is shown. `say`: "Only mail". `words`: what a person may call it. */
export type Kind = 'apps' | 'settings' | 'sessions' | 'chats' | 'mail' | 'notes' | 'files' | 'models' | 'characters' | 'schedules' | 'tools' | 'pages'
export const KINDS: { id: Kind; title: string; say: string; words: string; part?: Part }[] = [
  { id: 'apps', title: 'Apps', say: 'apps', words: 'app apps program programs', part: 'apps' },
  { id: 'settings', title: 'Settings', say: 'settings', words: 'setting settings options preferences' },
  { id: 'sessions', title: 'Sessions', say: 'sessions', words: 'session sessions talks', part: 'sessions' },
  { id: 'chats', title: 'Chats', say: 'chats', words: 'chat chats messages message whatsapp telegram discord', part: 'chats' },
  { id: 'mail', title: 'Mail', say: 'mail', words: 'mail mails email emails inbox letters', part: 'mail' },
  { id: 'notes', title: 'Notes', say: 'notes', words: 'note notes vault', part: 'notes' },
  { id: 'files', title: 'Files', say: 'files', words: 'file files folder folders documents', part: 'files' },
  { id: 'models', title: 'Models', say: 'models', words: 'model models', part: 'models' },
  { id: 'characters', title: 'Characters', say: 'characters', words: 'character characters', part: 'characters' },
  { id: 'schedules', title: 'Schedules', say: 'schedules', words: 'schedule schedules reminders', part: 'schedules' },
  { id: 'tools', title: 'Tools and skills', say: 'tools and skills', words: 'tool tools skill skills', part: 'tools' },
  { id: 'pages', title: 'Bookmarks and history', say: 'bookmarks and history', words: 'bookmark bookmarks history page pages web', part: 'pages' },
]
const TITLE = Object.fromEntries(KINDS.map((k) => [k.id, k])) as Record<Kind, (typeof KINDS)[number]>
export const kindOf = (id: Kind) => TITLE[id]
/** The kind a person means by one word: Tab after "mail" looks only through the mail. */
export const kindNamed = (word: string): Kind | null => (word.trim() ? (KINDS.find((k) => k.words.split(' ').includes(plain(word.trim())))?.id ?? null) : null)

export const SERVICES: Record<string, string> = { whatsapp: 'WhatsApp', telegram: 'Telegram', discord: 'Discord' }

export interface Row {
  key: string
  kind: Kind
  /** What it is, in a word: said where it does not stand under its heading. */
  is: string
  icon: LucideIcon
  title: string
  /** Where it is, whose it is, and the piece of it that was found. */
  where?: string
  text?: string
  at?: number | null
  score: number
  near?: readonly string[]
  /** What it is a way to. */
  path?: string
  /** What the screen is told beside its address: the message, the line. */
  state?: unknown
  /** Instead of a place: something done. */
  run?: () => void
  /** An app of the launcher's: opened, dragged and pinned as its tile is. */
  app?: string
  /** What Demido can be asked about beside it (`features/sessions/ask-beside.tsx`). */
  about?: { kind: 'chat'; named: string; title: string } | { kind: 'mail'; account: string; folder?: string; uid: number } | { kind: 'file'; place: string; path: string }
}

const enc = encodeURIComponent
const each = (path: string) => path.split('/').map(enc).join('/')

/* ───────── what the core found ───────── */

const SIGN: Record<Hit['kind'], [LucideIcon, Kind, string]> = {
  session: [MessageSquare, 'sessions', 'Session'], chat: [Users, 'chats', 'Chat'], message: [MessageCircle, 'chats', 'Message'], mail: [Mail, 'mail', 'Mail'], note: [BookOpen, 'notes', 'Note'],
  file: [FileText, 'files', 'File'], folder: [Folder, 'files', 'Folder'], place: [Folder, 'files', 'Place'], model: [Box, 'models', 'Model'], character: [UserRound, 'characters', 'Character'],
  schedule: [CalendarClock, 'schedules', 'Schedule'], tool: [Wrench, 'tools', 'Tool'], app: [AppWindow, 'apps', 'App'],
  bookmark: [Star, 'pages', 'Bookmark'], page: [Globe, 'pages', 'Page you were on'],
}

/** Where a hit opens: the very thing, not only its app. What each screen takes is said in docs/DECISIONS.md, I38. */
export function placeOf(h: Hit): { path: string; state?: unknown } {
  const { of = '', among = '', chat = '', folder = '', id = '', line, hit } = h.open
  switch (h.kind) {
    case 'session': return { path: `/sessions/${enc(of)}`, state: id ? { at: id, hit: hit ?? '' } : undefined }
    case 'chat': return { path: `/messages/${among}?account=${enc(of)}&chat=${enc(chat)}` }
    case 'message': return { path: `/messages/${among}?account=${enc(of)}&chat=${enc(chat)}&message=${enc(id)}`, state: h.at ? { said: h.at } : undefined }
    case 'mail': return { path: `/email/${enc(of)}/${enc(folder)}?m=${enc(`${of}/${folder}/${id}`)}` }
    case 'note': return { path: `/vault/${enc(of)}/${each(id)}`, state: line ? { line } : undefined }
    case 'file': return { path: `/files?place=${enc(of)}&open=${enc(id)}` }
    case 'folder': return { path: `/files?place=${enc(of)}&in=${enc(id)}` }
    case 'place': return { path: among === 'vault' ? `/vault/${enc(of)}` : `/files?place=${enc(of)}` }
    case 'model': return { path: `/models/here/${each(id)}` }
    case 'character': return { path: `/characters/${enc(id)}` }
    case 'schedule': return { path: `/schedules/${enc(id)}` }
    case 'tool': return { path: `/tools/${among}/${enc(id)}` }
    case 'app': return { path: `/apps/${enc(id)}` }
    // The Browser opens a page of theirs by itself, and asks about any other (Z29).
    case 'bookmark': case 'page': return { path: `/browser?open=${enc(id)}` }
  }
}

export function rowOf(h: Hit): Row {
  const [icon, kind, is] = SIGN[h.kind]
  const service = h.open.among ? SERVICES[h.open.among] : undefined
  const who = h.mine ? 'You' : h.who
  const where = kind === 'chats' ? [service, h.within].filter(Boolean).join(' · ') : kind === 'mail' ? [h.who, h.within].filter(Boolean).join(' · ') : (h.within ?? undefined)
  // A channel's messages are its own: it is not named twice.
  const text = h.text && who && who !== h.title && kind !== 'mail' ? `${who}: ${h.text}` : (h.text ?? undefined)
  const { of = '', chat = '', folder, id = '' } = h.open
  const secret = chat.startsWith('secret:')
  return {
    key: h.key, kind, is: h.kind === 'tool' && h.open.among === 'skills' ? 'Skill' : h.kind === 'tool' && h.open.among === 'servers' ? 'Tool server' : is,
    icon: h.kind === 'file' && !/\.(md|txt|pdf|docx?|odt|rtf)$/i.test(h.title) ? FileIcon : h.kind === 'tool' && h.open.among === 'servers' ? Server : icon,
    title: h.title || (h.kind === 'mail' ? '(no subject)' : 'Without a name'), where: where || undefined, text, at: h.at, score: h.score, near: h.near, ...placeOf(h),
    app: h.kind === 'app' ? `apps/${id}` : undefined,
    about: h.kind === 'mail' ? { kind: 'mail', account: of, folder, uid: Number(id) } : h.kind === 'file' || h.kind === 'note' ? { kind: 'file', place: of, path: id }
      : kind === 'chats' && !secret ? { kind: 'chat', named: `${h.open.among}/${of}:${chat}`, title: h.title } : undefined,
  }
}

/* ───────── what the window knows itself ───────── */

/** Places inside the apps, each with an address of its own. */
const INSIDE: { app: string; name: string; path: string; icon: LucideIcon; words: string }[] = [
  { app: 'Providers', name: 'Keys', path: '/providers/keys', icon: KeyRound, words: 'provider api key token secret vault passphrase password locked' },
  { app: 'Providers', name: 'Spending', path: '/providers/spending', icon: Coins, words: 'provider cost money bill budget price paid usage' },
  { app: 'Models', name: 'Models that fit this computer', path: '/models/fits', icon: Search, words: 'download new model find hugging face recommended' },
  { app: 'Models', name: 'All models', path: '/models/all', icon: Search, words: 'download new model find hugging face' },
  { app: 'Models', name: 'Downloads', path: '/models/downloads', icon: Download, words: 'model downloading progress stopped waiting' },
  { app: 'Models', name: 'For other programs', path: '/models/programs', icon: Share2, words: 'openai anthropic api key endpoint base url server local programs editor give share log' },
  { app: 'Models', name: 'Runtime', path: '/models/runtime', icon: Cpu, words: 'model llama.cpp engine graphics card gpu vulkan cuda install' },
  { app: 'Tools', name: 'Installed tools', path: '/tools/installed', icon: Wrench, words: 'plugins extensions' },
  { app: 'Tools', name: 'Tool servers', path: '/tools/servers', icon: Server, words: 'mcp servers connect' },
  { app: 'Tools', name: 'Skills', path: '/tools/skills', icon: BookOpen, words: 'instructions how to' },
  { app: 'Tools', name: 'Lists to install from', path: '/tools/lists', icon: ListPlus, words: 'store shop catalogue marketplace registry' },
  { app: 'Setup', name: 'This computer', path: '/setup/computer', icon: Cpu, words: 'hardware graphics card memory processor gpu ram specs' },
  { app: 'Updates', name: 'Made with', path: '/updates/made-with', icon: Scale, words: 'licence license open source free software gpl third party notices credits attribution libraries about' },
  { app: 'Setup', name: 'Speech and voice', path: '/setup/voice', icon: AudioLines, words: 'install microphone speech recognition' },
]

export interface OwnSetting { id: string; name: string; words: string; section: string; sectionId: string; icon: LucideIcon }
export interface OwnApp { key: string; app: string; title: string; icon: LucideIcon; path: string }
export interface OwnTool { id: string; name: string; words: string; icon: LucideIcon }
/** A provider of models elsewhere or a model server of the person's own (`own/<id>`), and the models chosen there. */
export interface OwnProvider { id: string; name: string; chosen: readonly { id: string; name: string }[] }
/** Something done from here: its name, and what a person may call it. */
export interface Doing { id: string; name: string; hint?: string; words: string; icon: LucideIcon; run: () => void }
export interface Own { apps: readonly OwnApp[]; also: Record<string, string>; settings: readonly OwnSetting[]; tools: readonly OwnTool[]; providers: readonly OwnProvider[]; sessions: readonly { id: string; title: string; updated_at?: number }[]; doings: readonly Doing[] }

/** What the window finds by itself, at once. */
export function ownRows(words: string, own: Own): Row[] {
  const found: Row[] = [], close: Row[] = []
  // An app is meant by its other names as much as by its own ("mail" is Email); a setting somewhat less than by its own.
  const typed = plain(words).split(/\s+/).filter(Boolean)
  const called = (also: string) => { const all = plain(also).split(' '); return typed.every((w) => all.includes(w)) ? 95 : 78 }
  const add = (row: Omit<Row, 'score'>, also: string, other: number, name = row.title) => {
    const n = score(words, name, also, other)
    if (n) return void found.push({ ...row, score: n })
    const like = near(words, name)
    if (like) close.push({ ...row, score: 30, near: like })
  }
  for (const a of own.apps) { const also = own.also[a.key] ?? own.also[a.app] ?? ''; add({ key: a.key.startsWith('apps/') ? `app:${a.key.slice(5)}` : `own:${a.key}`, kind: 'apps', is: 'App', icon: a.icon, title: a.title, path: a.path, app: a.key }, also, called(also)) }
  for (const p of INSIDE) add({ key: `inside:${p.path}`, kind: 'apps', is: 'Place', icon: p.icon, title: p.name, where: `In ${p.app}`, path: p.path }, `${p.app} ${p.words}`, 62)
  for (const p of own.providers) {
    const path = `/providers/${each(p.id)}`, is = p.id.startsWith('own/') ? 'your own server models lm studio ollama llama.cpp vllm' : 'provider models cloud api'
    add({ key: `provider:${p.id}`, kind: 'apps', is: 'Place', icon: Cloud, title: p.name, where: 'In Providers', path }, is, 62)
    for (const m of p.chosen) add({ key: `model:${m.id}`, kind: 'models', is: 'Model', icon: Cloud, title: m.name, where: `Through ${p.name}`, path }, `${m.id} ${p.name}`, 45)
  }
  for (const d of own.doings) add({ key: `do:${d.id}`, kind: 'apps', is: 'Action', icon: d.icon, title: d.name, where: d.hint, run: d.run }, d.words, 62)
  const pages = new Map(own.settings.map((s) => [s.sectionId, s.section]))
  for (const [id, name] of pages) add({ key: `settings:${id}`, kind: 'settings', is: 'Settings', icon: Settings, title: name, where: 'All its settings', path: `/settings/${id}` }, '', 0)
  for (const s of own.settings) add({ key: `setting:${s.id}`, kind: 'settings', is: 'Setting', icon: s.icon, title: s.name, where: s.section, path: `/settings/${s.sectionId}/${s.id}` }, s.words, 60)
  for (const t of own.tools) add({ key: `tool:built-in:${t.id}`, kind: 'tools', is: 'Tool', icon: t.icon, title: t.name, where: 'Built in', path: `/tools/built-in/${t.id}` }, t.words, 45)
  for (const s of own.sessions) add({ key: `session:${s.id}`, kind: 'sessions', is: 'Session', icon: MessageSquare, title: s.title, at: s.updated_at, path: `/sessions/${enc(s.id)}` }, '', 0)
  // What is a letter off is only for when nothing is right.
  return found.length ? found : close
}

/** Whether a row still answers to words that were typed since: it is kept until the core has answered those. */
export const still = (row: Row, words: string) => {
  const all = plain([row.title, row.where, row.text].filter(Boolean).join(' '))
  return plain(words).replace(/"/g, '').split(/\s+/).filter(Boolean).every((w) => w.startsWith('-') || all.includes(w))
}

/* ───────── in which order ───────── */

/** What was shown for these words before the newest answer, once that was to be relied on: it stays where it is. */
export interface Shown { best: readonly string[]; keys: readonly string[] }
export interface Group { id: Kind | 'best' | 'do'; title: string; rows: Row[] }

/** From this on something is meant by its name: a best answer. */
const GOOD = 58
const BEST = 3
/** How many of each kind are shown among everything, and of one alone. */
export const FEW = 4
export const MANY_ROWS = 50

/** The rows in the order they are shown: the best, whatever their kind, then each kind under its heading. `shown` holds
    what is there already where it is; what is new comes after it. */
export function grouped(rows: readonly Row[], only: Kind | null, shown: Shown | null, most = FEW): Group[] {
  const unique = [...new Map(rows.map((r) => [r.key, r])).values()].filter((r) => !only || r.kind === only)
  const place = (r: Row) => { const i = shown?.keys.indexOf(r.key) ?? -1; return i < 0 ? Infinity : i }
  const order = (a: Row, b: Row) => {
    const x = place(a), y = place(b)
    return x === y ? b.score - a.score || (b.at ?? 0) - (a.at ?? 0) : x - y
  }
  if (only) return unique.length ? [{ id: only, title: kindOf(only).title, rows: unique.sort(order).slice(0, MANY_ROWS) }] : []
  const byScore = [...unique].sort((a, b) => b.score - a.score || (b.at ?? 0) - (a.at ?? 0))
  const kept = (shown?.best ?? []).flatMap((k) => unique.find((r) => r.key === k) ?? [])
  const good = byScore.filter((r) => r.score >= GOOD && !kept.includes(r))
  const best = kept.length || shown?.keys.length ? [...kept, ...good.filter((r) => place(r) === Infinity)].slice(0, Math.max(BEST, kept.length)) : good.length ? good.slice(0, BEST) : byScore.slice(0, 1)
  const groups: Group[] = best.length ? [{ id: 'best', title: best.length > 1 ? 'Best matches' : 'Best match', rows: best }] : []
  for (const k of KINDS) {
    const here = unique.filter((r) => r.kind === k.id && !best.includes(r)).sort(order).slice(0, most)
    if (here.length) groups.push({ id: k.id, title: k.title, rows: here })
  }
  return groups
}

/** Everything found, once each: the window's own, then the core's, whose word for the same thing is the newer one. What
    the names' answer had and the whole one has not (a name a letter off) stays. The window's own that are a letter off
    wait for the names' answer, and are shown when nothing in it is right; `alone`: no answer will come. */
export function together(own: readonly Row[], names: Answer | null, all: Answer | null, alone = false): Row[] {
  const rows = new Map<string, Row>()
  const answered = names ?? all
  const close = alone || (answered && !answered.hits.some((h) => !h.near.length))
  for (const r of own) if (close || !r.near?.length) rows.set(r.key, r)
  const right = own.some((r) => !r.near?.length)
  for (const h of [...(names?.hits ?? []), ...(all?.hits ?? [])]) {
    if (h.near.length && right) continue
    const r = rowOf(h), mine = rows.get(r.key)
    // An app of the person's own is known here, with its own icon; what the core found in its description is added.
    rows.set(r.key, mine && r.kind === 'apps' ? { ...mine, score: Math.max(mine.score, r.score) } : mine ? { ...r, score: Math.max(mine.score, r.score) } : r)
  }
  return [...rows.values()]
}

/** How many there are of each kind, those not shown included. */
export function counts(rows: readonly Row[], answer: Answer | null): Map<Kind, number> {
  const n = new Map<Kind, number>()
  for (const r of rows) n.set(r.kind, (n.get(r.kind) ?? 0) + 1)
  for (const k of KINDS) {
    const there = answer?.found.filter((f) => f.part === k.part).reduce((sum, f) => sum + f.found, 0) ?? 0
    if (there > (n.get(k.id) ?? 0)) n.set(k.id, there)
  }
  return n
}

/** `only`: no other place shows all of them, so they are shown here, that kind alone. */
export interface More { key: string; label: string; where?: string; path?: string; only?: Kind }
/** So many accounts or vaults have a row of their own; the rest are behind their kind alone. */
const OWN_WAYS = 3
/** The ways to all of a kind, in the app that has it, with the same words searched there. Each account's chats and each
    vault's notes are searched by themselves there, so each has its own way. `alone`: only this kind is looked through. */
export function ways(kind: Kind, words: string, shown: number, rows: readonly Row[], answer: Answer | null, alone = false): More[] {
  const q = `?q=${enc(words)}`
  const count = counts(rows, answer).get(kind) ?? 0
  const all = (n: number, app: string, path: string): More => ({ key: `all:${path}`, label: `All ${figures(n)} in ${app}`, path: `${path}${q}` })
  if (kind === 'chats' || kind === 'notes') {
    if (count <= shown) return []
    const each = (answer?.found ?? []).filter((f) => f.part === kind && f.of).sort((a, b) => b.found - a.found).map((f) => {
      const [app, path] = kind === 'chats' ? [SERVICES[f.among ?? ''] ?? 'Messages', `/messages/${f.among}${q}&account=${enc(f.of!)}`] : ['the Vault', `/vault/${enc(f.of!)}${q}`]
      return { key: `all:${kind}:${f.of}`, label: `All ${figures(f.found)} in ${app}${f.name ? ` · ${f.name}` : ''}`, path, found: f.found }
    })
    const own = alone || each.length <= OWN_WAYS ? each : each.slice(0, OWN_WAYS), rest = each.slice(own.length)
    const more = rest.reduce((n, f) => n + f.found, 0), [one, many] = kind === 'chats' ? ['account', 'accounts'] : ['vault', 'vaults']
    return [...own.map(({ key, label, path }) => ({ key, label, path })), ...(rest.length ? [{ key: `all:${kind}`, label: `${figures(more)} more in ${rest.length === 1 ? `another ${one}` : `${rest.length} other ${many}`}`, only: kind }] : [])]
  }
  if (kind === 'mail') {
    // Only what Demido keeps was looked through: the Mail app asks the server too, when the person goes there for it.
    const server = answer?.elsewhere.some((e) => e.part === 'mail')
    if (server) return [{ ...all(count, 'Mail', '/email'), label: count > shown ? `All ${figures(count)} in Mail, and older mail` : 'Look through older mail too', where: 'Older mail is on the server: Mail asks it' }]
    return count > shown ? [all(count, 'Mail', '/email')] : []
  }
  if (count <= shown) return []
  const at: Partial<Record<Kind, [string, string]>> = { settings: ['Settings', '/settings'], sessions: ['Sessions', '/sessions'], models: ['Models', '/models/here'], characters: ['Characters', '/characters'], schedules: ['Schedules', '/schedules'], tools: ['Tools', '/tools'] }
  const to = at[kind]
  if (!to) return shown > FEW + BEST ? [] : [{ key: `all:${kind}`, label: `All ${figures(count)} ${kindOf(kind).say}`, only: kind }]
  // Sessions were looked through for what was said in them, and are there too.
  return [kind === 'sessions' ? { ...all(count, to[0], to[1]), path: `${to[1]}${q}&inside=1` } : all(count, to[0], to[1])]
}
