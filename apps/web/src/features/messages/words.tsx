/* What others write, with its formatting, as the services' own apps show it (DECISIONS G30): WhatsApp's marks in
   the words themselves (*bold*, _italic_, ~struck~, `code`, ```blocks```, > quotes, lists), Telegram's beside
   the words (bold, italic, underlined, struck, code, spoilers, links behind words, mentions, quotes), Discord's own
   marks and its codes for people, roles, channels and times. Links open in the person's own browser; a mention shows the
   name Demido knows, and leads to that person or channel. It stays data: nothing in it is run.
   A Discord server's own emoji are fetched by the core, from Discord alone and once each (G64).
   Telegram's custom emoji (G51) are drawn in place of the emoji their words hold, large when a message is nothing
   else, and in the words' colour where Telegram says so; until one comes, and if it cannot, its emoji shows. */
import { createContext, Fragment, useContext, useEffect, useState, type ReactNode } from 'react'
import { coreGet } from '@/data/core'
import { longTime, moment } from '@/ui/format'
import { api, Sticker, stickerUrl } from './carried'
import './words.css'

/** The account whose words are shown: custom emoji are fetched through it. */
export const WordsAccount = createContext<string | null>(null)
/** Where a mention leads: to the person who is named, or to the channel. */
export interface WordsLead { person: (id: string) => void; chat: (id: string) => void }
export const WordsLeadContext = createContext<WordsLead | null>(null)

/** Somebody or something that is named in the words. */
function Mention({ to, chat, title, children }: { to?: string | null; chat?: boolean; title?: string; children: ReactNode }) {
  const lead = useContext(WordsLeadContext)
  if (!to || !lead) return <span className="wa__mention" title={title}>{children}</span>
  return <button type="button" className="wa__mention" title={title} onClick={(e) => { e.stopPropagation(); if (chat) lead.chat(to); else lead.person(to) }}>{children}</button>
}

/* ───────── a Discord server's own emoji ───────── */

const OWN_EMOJI = /^<(a?):(\w+):(\d+)>$/
/** Its picture. Still where the person asked for less movement. */
export const ownEmojiUrl = (account: string, id: string, moving: boolean) => api(`/linked/${encodeURIComponent(account)}/emoji/${id}/file${moving && !globalThis.matchMedia?.('(prefers-reduced-motion: reduce)').matches ? '?moving=true' : ''}`)
/** One that did not come is not asked for again and again: its name shows. */
const notCame = new Set<string>()
export function OwnEmoji({ id, name, moving, big }: { id: string; name: string; moving?: boolean; big?: boolean }) {
  const account = useContext(WordsAccount)
  const key = `${account}:${id}`
  const [none, setNone] = useState(() => notCame.has(key))
  if (!account || none) return <span title={`:${name}:`}>:{name}:</span>
  return <img className={`tg__emoji${big ? ' tg__emoji--big' : ''}`} src={ownEmojiUrl(account, id, !!moving)} alt={`:${name}:`} title={`:${name}:`} loading="lazy" draggable={false} onError={() => { notCame.add(key); setNone(true) }} />
}

/* ───────── Telegram's custom emoji: what each is drawn from, asked for together ───────── */

type Drawn = { doc: string; emoji: string; format: string; tinted: boolean }
const drawn = new Map<string, Drawn | null>()
const awaited = new Map<string, Set<(d: Drawn | null) => void>>()
const queued = new Map<string, Set<string>>()

function settle(account: string, doc: string, d: Drawn | null) {
  const key = `${account}:${doc}`
  drawn.set(key, d)
  awaited.get(key)?.forEach((f) => f(d))
  awaited.delete(key)
}

// What a chat's messages need, asked in one go a moment after they are drawn, 200 at a time as Telegram takes them.
function flush(account: string) {
  const ids = [...(queued.get(account) ?? [])]
  queued.delete(account)
  for (let i = 0; i < ids.length; i += 200) {
    const part = ids.slice(i, i + 200)
    void coreGet<Drawn[]>(`/linked/${encodeURIComponent(account)}/emoji?ids=${part.join(',')}`).then(
      (list) => part.forEach((id) => settle(account, id, list.find((d) => d.doc === id) ?? null)),
      () => part.forEach((id) => settle(account, id, null)),
    )
  }
}

function want(account: string, doc: string, done: (d: Drawn | null) => void) {
  const key = `${account}:${doc}`
  if (drawn.has(key)) { done(drawn.get(key) ?? null); return () => {} }
  let waiting = awaited.get(key)
  if (!waiting) awaited.set(key, (waiting = new Set()))
  waiting.add(done)
  let ids = queued.get(account)
  if (!ids) { queued.set(account, (ids = new Set())); setTimeout(() => flush(account), 30) }
  ids.add(doc)
  return () => { waiting.delete(done) }
}

function CustomEmoji({ id, alt, big }: { id: string; alt: string; big: boolean }) {
  const account = useContext(WordsAccount)
  const [d, setD] = useState<Drawn | null | undefined>(() => (account ? drawn.get(`${account}:${id}`) : null))
  useEffect(() => (account && d === undefined ? want(account, id, setD) : undefined), [account, id])
  // A reaction names no emoji of its own: a space its size while it comes, a mark if it cannot be shown.
  if (!alt && d === undefined && account) return <span className="tg__emoji" aria-hidden />
  if (!alt && !d) return <span role="img" aria-label="A custom emoji">✦</span>
  if (!account || !d) return <>{alt}</>
  const className = `tg__emoji${big ? ' tg__emoji--big' : ''}`
  const src = stickerUrl(account, d.doc)
  // One drawn in the words' colour: its picture as a mask over that colour.
  if (d.tinted && d.format === 'webp') return <span className={`${className} tg__emoji--tinted`} style={{ maskImage: `url("${src}")`, WebkitMaskImage: `url("${src}")` }} role="img" aria-label={alt || d.emoji} />
  return <Sticker src={src} format={d.format} emoji={alt || d.emoji} label={alt || d.emoji} className={className} />
}

/** A reaction's face: its emoji, or a custom one drawn as in words: Telegram's (`custom:<id>`), a Discord server's. */
export function ReactionFace({ emoji }: { emoji: string }) {
  const own = OWN_EMOJI.exec(emoji)
  if (own) return <OwnEmoji id={own[3]!} name={own[2]!} moving={own[1] === 'a'} />
  return emoji.startsWith('custom:') ? <CustomEmoji id={emoji.slice(7)} alt="" big={false} /> : <>{emoji}</>
}
/** A reaction in words, for who cannot see it. */
export const reactionName = (emoji: string) => { const own = OWN_EMOJI.exec(emoji); return own ? `:${own[2]}:` : emoji.startsWith('custom:') ? 'a custom emoji' : emoji }

export interface Entity { kind: string; offset: number; length: number; url?: string; id?: string; language?: string }

const URL_RE = /(https?:\/\/[^\s<>"']+[^\s<>"'.,;:!?)\]}])/g

/** Who a WhatsApp mention (`@<number>`) names. */
type Named = (digits: string) => { id: string; name: string } | null

/** Plain words with their links made links, and WhatsApp's mentions named. */
function linked(text: string, key: string, mention?: Named): ReactNode[] {
  const out: ReactNode[] = []
  text.split(URL_RE).forEach((part, i) => {
    if (i % 2) {
      out.push(<a key={`${key}u${i}`} href={part} target="_blank" rel="noreferrer noopener">{part}</a>)
      return
    }
    if (!mention) {
      out.push(part)
      return
    }
    part.split(/(@\d{5,})/g).forEach((bit, j) => {
      const who = j % 2 ? mention(bit.slice(1)) : null
      out.push(who ? <Mention key={`${key}m${i}-${j}`} to={who.id}>@{who.name}</Mention> : bit)
    })
  })
  return out
}

/** A spoiler: hidden until it is clicked. */
function Spoiler({ children }: { children: ReactNode }) {
  const [shown, setShown] = useState(false)
  return <span className="wa__spoiler" data-shown={shown ? '' : undefined} role="button" tabIndex={0} onClick={(e) => { e.stopPropagation(); setShown(true) }} onKeyDown={(e) => e.key === 'Enter' && setShown(true)}>{children}</span>
}

/* ───────── WhatsApp: marks in the words ───────── */

const MARKS: Record<string, (c: ReactNode, k: string) => ReactNode> = {
  '*': (c, k) => <strong key={k}>{c}</strong>,
  _: (c, k) => <em key={k}>{c}</em>,
  '~': (c, k) => <s key={k}>{c}</s>,
  '`': (c, k) => <code key={k} className="wa__code">{c}</code>,
}
// A mark opens after the start, a space or a bracket, before something that is not a space; it closes after
// something that is not a space, before the end, a space or punctuation.
const MARK_RE = /(^|[\s([{"'“‘])([*_~`])(?!\s)((?:(?!\2).)*?[^\s])\2(?=$|[\s.,!?;:)\]}"'”’-])/

/** One mark after the other, and not each within the last: a message has room for thousands. */
function marked(text: string, key: string, mention?: Named): ReactNode[] {
  const out: ReactNode[] = []
  let rest = text
  for (let n = 0; ; n++) {
    const k = `${key}.${n}`, m = MARK_RE.exec(rest)
    if (!m) { out.push(...linked(rest, k, mention)); return out }
    const start = m.index + m[1].length
    out.push(...linked(rest.slice(0, start), `${k}a`, mention), MARKS[m[2]](m[2] === '`' ? [m[3]] : marked(m[3], `${k}i`, mention), `${k}m`))
    rest = rest.slice(start + m[3].length + 2)
  }
}

/** WhatsApp's words: blocks of code, quotes, lists, then marks within lines. */
function WhatsAppWords({ text, mention }: { text: string; mention?: Named }) {
  const blocks = text.split(/```/)
  const out: ReactNode[] = []
  blocks.forEach((block, b) => {
    if (b % 2 && b < blocks.length - 1) {
      out.push(<pre key={`p${b}`} className="wa__pre">{block.replace(/^\n/, '')}</pre>)
      return
    }
    const lines = (b % 2 ? '```' + block : block).split('\n')
    lines.forEach((line, i) => {
      const k = `${b}-${i}`
      const quote = /^>\s?/.exec(line)
      const bullet = /^([-*•])\s+/.exec(line)
      const number = /^(\d{1,3})\.\s+/.exec(line)
      if (quote) out.push(<span key={k} className="wa__quoteline">{marked(line.slice(quote[0].length), k, mention)}</span>)
      else if (bullet) out.push(<span key={k} className="wa__listline"><span aria-hidden>•</span>{marked(line.slice(bullet[0].length), k, mention)}</span>)
      else if (number) out.push(<span key={k} className="wa__listline"><span>{number[1]}.</span>{marked(line.slice(number[0].length), k, mention)}</span>)
      else {
        out.push(...marked(line, k, mention))
        if (i < lines.length - 1) out.push(<br key={`${k}br`} />)
      }
    })
  })
  return <>{out}</>
}

/* ───────── Telegram: formatting beside the words ───────── */

const hostOf = (address: string) => { try { return new URL(/^https?:/i.test(address) ? address : `https://${address}`).hostname.replace(/^www\./, '') } catch { return null } }
/** Where a link leads, behind words that are an address of another site: nobody presses "bank.example" to land elsewhere. */
function elsewhere(words: string, url: string): string {
  const address = /^\s*((?:https?:\/\/|www\.)\S+|[\w-]+(?:\.[\w-]+)*\.[a-z]{2,}(?:[/:?#]\S*)?)\s*$/i.exec(words)?.[1]
  const to = address && /^https?:/i.test(url) && hostOf(url)
  return to && hostOf(address) !== to ? ` (${to})` : ''
}

function wrap(kind: string, e: Entity, text: string, inner: ReactNode, key: string, last: boolean, name?: (id: string) => string | null): ReactNode {
  switch (kind) {
    case 'bold': return <strong key={key}>{inner}</strong>
    case 'italic': return <em key={key}>{inner}</em>
    case 'underline': return <u key={key}>{inner}</u>
    case 'strike': return <s key={key}>{inner}</s>
    case 'code': return <code key={key} className="wa__code">{inner}</code>
    case 'spoiler': return <Spoiler key={key}>{inner}</Spoiler>
    case 'link': return /^(https?|tg|mailto):/.test(e.url ?? '') ? <a key={key} href={e.url} target="_blank" rel="noreferrer noopener" title={e.url}>{inner}{last && elsewhere(text, e.url!)}</a> : <span key={key}>{inner}</span>
    case 'url': return <a key={key} href={/^https?:\/\//.test(text) ? text : `https://${text}`} target="_blank" rel="noreferrer noopener">{inner}</a>
    case 'email': return <a key={key} href={`mailto:${text}`}>{inner}</a>
    case 'mention': return <Mention key={key} to={e.id} title={e.id ? name?.(e.id) ?? undefined : undefined}>{inner}</Mention>
    case 'hashtag':
    case 'command': return <span key={key} className="wa__mention">{inner}</span>
    default: return inner
  }
}

// From outside in: a link holds the others; code is innermost.
const ORDER = ['quote', 'pre', 'link', 'url', 'email', 'mention', 'hashtag', 'command', 'spoiler', 'bold', 'italic', 'underline', 'strike', 'code']

function TelegramWords({ text, entities, name }: { text: string; entities: Entity[]; name?: (id: string) => string | null }) {
  // A message of a few custom emoji and nothing else shows them large, as Telegram's apps do.
  const emoji = entities.filter((e) => e.kind === 'emoji' && e.id)
  const rest = emoji.reduceRight((t, e) => t.slice(0, e.offset) + t.slice(e.offset + e.length), text)
  const big = emoji.length > 0 && emoji.length <= 3 && !rest.trim()
  const cuts = new Set([0, text.length])
  for (const e of entities) { cuts.add(Math.max(0, e.offset)); cuts.add(Math.min(text.length, e.offset + e.length)) }
  const points = [...cuts].sort((a, b) => a - b)
  const out: ReactNode[] = []
  let block: { kind: string; parts: ReactNode[]; start: number; language?: string } | null = null
  for (let i = 0; i < points.length - 1; i++) {
    const [from, to] = [points[i], points[i + 1]]
    const piece = text.slice(from, to)
    const on = entities.filter((e) => e.offset <= from && e.offset + e.length >= to).sort((a, b) => ORDER.indexOf(b.kind) - ORDER.indexOf(a.kind))
    const custom = on.find((e) => e.kind === 'emoji' && e.id)
    let node: ReactNode = custom ? <CustomEmoji key={`e${i}`} id={custom.id!} alt={piece} big={big} /> : on.some((e) => ['url', 'link', 'email', 'pre', 'code'].includes(e.kind)) ? piece : linked(piece, `t${i}`)
    for (const e of on) if (e.kind !== 'quote' && e.kind !== 'pre' && e.kind !== 'emoji') node = wrap(e.kind, e, text.slice(e.offset, e.offset + e.length), node, `t${i}${e.kind}`, to >= e.offset + e.length, name)
    const blocky = on.find((e) => e.kind === 'quote' || e.kind === 'pre')
    if (blocky) {
      if (!block || block.start !== blocky.offset) {
        if (block) out.push(block.kind === 'pre' ? <pre key={`b${block.start}`} className="wa__pre">{block.parts}</pre> : <blockquote key={`b${block.start}`} className="wa__blockquote">{block.parts}</blockquote>)
        block = { kind: blocky.kind, parts: [], start: blocky.offset, language: blocky.language }
      }
      block.parts.push(<span key={`p${i}`}>{node}</span>)
      continue
    }
    if (block) { out.push(block.kind === 'pre' ? <pre key={`b${block.start}`} className="wa__pre">{block.parts}</pre> : <blockquote key={`b${block.start}`} className="wa__blockquote">{block.parts}</blockquote>); block = null }
    out.push(<span key={`s${i}`} style={{ whiteSpace: 'pre-wrap' }}>{node}</span>)
  }
  if (block) out.push(block.kind === 'pre' ? <pre key={`b${block.start}`} className="wa__pre">{block.parts}</pre> : <blockquote key={`b${block.start}`} className="wa__blockquote">{block.parts}</blockquote>)
  return <>{out}</>
}

/* ───────── Discord: its own marks, and people, channels and times as codes ───────── */

const D_BLOCK = /```(?:[\w+#.-]*\n)?([\s\S]*?)```/
// In the order they are tried at one place: what is code is never looked into, and two marks before one.
const D_RE = new RegExp([
  /(https?:\/\/[^\s<>"')\]]+)/, /\\([*_~`|\\<>#-])/, /`([^`\n]+)`/, /\*\*([\s\S]+?)\*\*(?!\*)/, /__([\s\S]+?)__(?!_)/, /~~([\s\S]+?)~~/, /\|\|([\s\S]+?)\|\|/,
  /\*(?![\s*])([^*\n]+?)\*/, /(?<!\w)_(?![\s_])([^_\n]+?)_(?!\w)/, /<@!?(\d+)>/, /<@&(\d+)>/, /<#(\d+)>/, /(<a?:\w+:\d+>)/, /<t:(\d+)(?::\w)?>/, /<(https?:\/\/[^>\s]+)>/, /\[([^\]\n]+)\]\((https?:\/\/[^)\s]+)\)/, /(?<!\w)@(everyone|here)\b/,
].map((r) => r.source).join('|'))

function discordMarked(text: string, key: string, name?: (id: string) => string | null, big = false): ReactNode[] {
  const m = D_RE.exec(text)
  if (!m) return linked(text, key)
  const [web, escaped, code, bold, under, strike, spoiler, star, line, person, role, channel, emoji, time, bareLink, label, url, all] = m.slice(1)
  const k = `${key}m`
  const inside = (t: string) => discordMarked(t, `${key}i`, name, big)
  const own = emoji ? OWN_EMOJI.exec(emoji) : null
  const called = (id: string, other: string) => { const n = name?.(id); return n && n !== id ? n : other }
  const it: ReactNode = web ? <Fragment key={k}>{linked(web, k)}</Fragment>
    : escaped ? escaped
    : code ? <code key={k} className="wa__code">{code}</code>
    : bold ? <strong key={k}>{inside(bold)}</strong>
    : under ? <u key={k}>{inside(under)}</u>
    : strike ? <s key={k}>{inside(strike)}</s>
    : spoiler ? <Spoiler key={k}>{inside(spoiler)}</Spoiler>
    : star ?? line ? <em key={k}>{inside((star ?? line)!)}</em>
    : person ? <Mention key={k} to={person}>@{called(person, 'someone')}</Mention>
    : role ? <Mention key={k}>@{called(`&${role}`, 'a role')}</Mention>
    : channel ? <Mention key={k} to={name?.(channel) && name(channel) !== channel ? channel : null} chat>#{called(channel, 'a channel').replace(/^#/, '')}</Mention>
    : own ? <OwnEmoji key={k} id={own[3]!} name={own[2]!} moving={own[1] === 'a'} big={big} />
    : time ? <span key={k} title={longTime(Number(time) * 1000)}>{moment(Number(time) * 1000)}</span>
    : bareLink ? <a key={k} href={bareLink} target="_blank" rel="noreferrer noopener">{bareLink}</a>
    : label ? <a key={k} href={url} target="_blank" rel="noreferrer noopener" title={url}>{label}{elsewhere(label, url!)}</a>
    : <span key={k} className="wa__mention">@{all}</span>
  return [...linked(text.slice(0, m.index), `${key}a`), it, ...discordMarked(text.slice(m.index + m[0].length), `${key}b`, name, big)]
}

function DiscordWords({ text, name }: { text: string; name?: (id: string) => string | null }) {
  const out: ReactNode[] = []
  // A message of emoji and nothing else shows them large, as Discord does.
  const codes = text.match(/<a?:\w+:\d+>/g)?.length ?? 0
  const big = codes > 0 && codes <= 30 && !text.replace(/<a?:\w+:\d+>/g, '').trim()
  let rest = text
  for (let b = 0; rest; b++) {
    const block = D_BLOCK.exec(rest)
    const before = block ? rest.slice(0, block.index).replace(/\n$/, '') : rest
    if (before) {
      const lines = before.split('\n')
      lines.forEach((line, i) => {
        const k = `${b}-${i}`
        const quote = /^>\s/.exec(line), bullet = /^\s*[-*]\s+/.exec(line), number = /^\s*(\d{1,3})\.\s+/.exec(line), head = /^(#{1,3})\s+/.exec(line), small = /^-#\s+/.exec(line)
        const said = (from: number) => discordMarked(line.slice(from), k, name, big)
        if (quote) out.push(<span key={k} className="wa__quoteline">{said(quote[0].length)}</span>)
        else if (small) out.push(<small key={k} className="wa__small">{said(small[0].length)}</small>)
        else if (head) out.push(<strong key={k} className="wa__headline" data-level={head[1]!.length}>{said(head[0].length)}</strong>)
        else if (bullet) out.push(<span key={k} className="wa__listline"><span aria-hidden>•</span><span>{said(bullet[0].length)}</span></span>)
        else if (number) out.push(<span key={k} className="wa__listline"><span>{number[1]}.</span><span>{said(number[0].length)}</span></span>)
        else {
          out.push(...said(0))
          if (i < lines.length - 1) out.push(<br key={`${k}br`} />)
        }
      })
    }
    if (!block) break
    out.push(<pre key={`p${b}`} className="wa__pre">{block[1]!.replace(/\n$/, '')}</pre>)
    rest = rest.slice(block.index + block[0].length).replace(/^\n/, '')
  }
  return <>{out}</>
}

/** A message in one line, for a list or a quote: without its service's marks and codes. */
export function plainWords(text: string, service: string, name?: (id: string) => string | null): string {
  if (service === 'telegram') return text
  // A very long one keeps its marks: with thousands that never close, looking for their ends takes seconds.
  const long = text.length > 4000
  const said = service === 'discord'
    ? text.replace(/<@!?(\d+)>/g, (_, id: string) => { const n = name?.(id); return `@${n && n !== id ? n : 'someone'}` }).replace(/<#(\d+)>/g, (_, id: string) => { const n = name?.(id); return n && n !== id ? `#${n.replace(/^#/, '')}` : '#channel' }).replace(/<@&(\d+)>/g, (_, id: string) => { const n = name?.(`&${id}`); return `@${n && n !== `&${id}` ? n.replace(/^@/, '') : 'a role'}` }).replace(/<t:(\d+)(?::\w)?>/g, (_, at: string) => moment(Number(at) * 1000)).replace(/<a?:(\w+):\d+>/g, ':$1:').replace(long ? /$^/ : /(\*\*|__|~~|\|\|)(\S(?:.*?\S)?)\1/g, '$2')
    : text.replace(/@(\d{6,})/g, (all, digits: string) => { const n = name?.(`${digits}@s.whatsapp.net`); return n && n !== digits ? `@${n}` : all })
  return long ? said : said.replace(/([*_~`])(\S(?:.*?\S)?)\1/g, '$2')
}

/** A message's words, formatted as its service formats them. */
export function Words({ text, entities, mentions, nameFor, service }: { text: string; entities?: Entity[] | null; mentions?: string[] | null; nameFor?: (id: string) => string | null; service?: string }) {
  if (entities?.length) return <TelegramWords text={text} entities={entities} name={nameFor} />
  const mention: Named | undefined = mentions?.length ? (digits) => { const id = mentions.find((m) => m.split('@')[0] === digits); return id ? { id, name: nameFor?.(id) ?? `+${digits}` } : null } : undefined
  if (service === 'discord') return <DiscordWords text={text} name={nameFor} />
  if (service === 'whatsapp' || service === undefined) return <WhatsAppWords text={text} mention={mention} />
  return <>{linked(text, 'w', mention)}</>
}
