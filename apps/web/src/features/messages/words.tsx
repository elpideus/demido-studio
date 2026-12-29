/* What others write, with its formatting, as the services' own apps show it (DECISIONS G30): WhatsApp's marks in
   the words themselves (*bold*, _italic_, ~struck~, `code`, ```blocks```, > quotes, lists), Telegram's beside
   the words (bold, italic, underlined, struck, code, spoilers, links behind words, mentions, quotes), Discord's own
   marks and its codes for people, channels and times. Links open
   in the person's own browser; a mention shows the name Demido knows. It stays data: nothing in it is run.
   Telegram's custom emoji (G51) are drawn in place of the emoji their words hold, large when a message is nothing
   else, and in the words' colour where Telegram says so; until one comes, and if it cannot, its emoji shows. */
import { createContext, Fragment, useContext, useEffect, useState, type ReactNode } from 'react'
import { coreGet } from '@/data/core'
import { longTime } from '@/ui/format'
import { Sticker, stickerUrl } from './carried'
import { moment } from './when'
import './words.css'

/** The account whose words are shown: Telegram's custom emoji are fetched through it. */
export const WordsAccount = createContext<string | null>(null)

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

/** A reaction's face: its emoji, or Telegram's custom emoji (`custom:<id>`) drawn as in words. */
export function ReactionFace({ emoji }: { emoji: string }) {
  return emoji.startsWith('custom:') ? <CustomEmoji id={emoji.slice(7)} alt="" big={false} /> : <>{emoji}</>
}

export interface Entity { kind: string; offset: number; length: number; url?: string; id?: string; language?: string }

const URL_RE = /(https?:\/\/[^\s<>"']+[^\s<>"'.,;:!?)\]}])/g

/** Plain words with their links made links, and WhatsApp's mentions (`@<number>`) named. */
function linked(text: string, key: string, mention?: (digits: string) => string | null): ReactNode[] {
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
      const name = j % 2 ? mention(bit.slice(1)) : null
      out.push(name ? <span key={`${key}m${i}-${j}`} className="wa__mention">@{name}</span> : bit)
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

function marked(text: string, key: string, mention?: (d: string) => string | null): ReactNode[] {
  const m = MARK_RE.exec(text)
  if (!m) return linked(text, key, mention)
  const start = m.index + m[1].length
  const inner = m[2] === '`' ? [m[3]] : marked(m[3], `${key}i`, mention)
  return [...linked(text.slice(0, start), `${key}a`, mention), MARKS[m[2]](inner, `${key}m`), ...marked(text.slice(start + m[3].length + 2), `${key}b`, mention)]
}

/** WhatsApp's words: blocks of code, quotes, lists, then marks within lines. */
function WhatsAppWords({ text, mention }: { text: string; mention?: (d: string) => string | null }) {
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

function wrap(kind: string, e: Entity, text: string, inner: ReactNode, key: string, name?: (id: string) => string | null): ReactNode {
  switch (kind) {
    case 'bold': return <strong key={key}>{inner}</strong>
    case 'italic': return <em key={key}>{inner}</em>
    case 'underline': return <u key={key}>{inner}</u>
    case 'strike': return <s key={key}>{inner}</s>
    case 'code': return <code key={key} className="wa__code">{inner}</code>
    case 'spoiler': return <Spoiler key={key}>{inner}</Spoiler>
    case 'link': return /^(https?|tg|mailto):/.test(e.url ?? '') ? <a key={key} href={e.url} target="_blank" rel="noreferrer noopener" title={e.url}>{inner}</a> : <span key={key}>{inner}</span>
    case 'url': return <a key={key} href={/^https?:\/\//.test(text) ? text : `https://${text}`} target="_blank" rel="noreferrer noopener">{inner}</a>
    case 'email': return <a key={key} href={`mailto:${text}`}>{inner}</a>
    case 'mention': return <span key={key} className="wa__mention" title={e.id ? name?.(e.id) ?? undefined : undefined}>{inner}</span>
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
    for (const e of on) if (e.kind !== 'quote' && e.kind !== 'pre' && e.kind !== 'emoji') node = wrap(e.kind, e, text.slice(e.offset, e.offset + e.length), node, `t${i}${e.kind}`, name)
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
  /\*(?![\s*])([^*\n]+?)\*/, /(?<!\w)_(?![\s_])([^_\n]+?)_(?!\w)/, /<@!?(\d+)>/, /<@&(\d+)>/, /<#(\d+)>/, /<a?:(\w+):\d+>/, /<t:(\d+)(?::\w)?>/, /<(https?:\/\/[^>\s]+)>/, /\[([^\]\n]+)\]\((https?:\/\/[^)\s]+)\)/, /(?<!\w)@(everyone|here)\b/,
].map((r) => r.source).join('|'))

function discordMarked(text: string, key: string, name?: (id: string) => string | null): ReactNode[] {
  const m = D_RE.exec(text)
  if (!m) return linked(text, key)
  const [web, escaped, code, bold, under, strike, spoiler, star, line, person, role, channel, emoji, time, bareLink, label, url, all] = m.slice(1)
  const k = `${key}m`
  const inside = (t: string) => discordMarked(t, `${key}i`, name)
  const called = (id: string, other: string) => { const n = name?.(id); return n && n !== id ? n : other }
  const it: ReactNode = web ? <Fragment key={k}>{linked(web, k)}</Fragment>
    : escaped ? escaped
    : code ? <code key={k} className="wa__code">{code}</code>
    : bold ? <strong key={k}>{inside(bold)}</strong>
    : under ? <u key={k}>{inside(under)}</u>
    : strike ? <s key={k}>{inside(strike)}</s>
    : spoiler ? <Spoiler key={k}>{inside(spoiler)}</Spoiler>
    : star ?? line ? <em key={k}>{inside((star ?? line)!)}</em>
    : person ? <span key={k} className="wa__mention">@{called(person, 'someone')}</span>
    : role ? <span key={k} className="wa__mention">@a role</span>
    : channel ? <span key={k} className="wa__mention">#{called(channel, 'a channel').replace(/^#/, '')}</span>
    // Its picture is Discord's to give: the window asks nothing of Discord by itself.
    : emoji ? <span key={k} title={`:${emoji}:`}>:{emoji}:</span>
    : time ? <span key={k} title={longTime(Number(time) * 1000)}>{moment(Number(time) * 1000)}</span>
    : bareLink ? <a key={k} href={bareLink} target="_blank" rel="noreferrer noopener">{bareLink}</a>
    : label ? <a key={k} href={url} target="_blank" rel="noreferrer noopener" title={url}>{label}</a>
    : <span key={k} className="wa__mention">@{all}</span>
  return [...linked(text.slice(0, m.index), `${key}a`), it, ...discordMarked(text.slice(m.index + m[0].length), `${key}b`, name)]
}

function DiscordWords({ text, name }: { text: string; name?: (id: string) => string | null }) {
  const out: ReactNode[] = []
  let rest = text
  for (let b = 0; rest; b++) {
    const block = D_BLOCK.exec(rest)
    const before = block ? rest.slice(0, block.index).replace(/\n$/, '') : rest
    if (before) {
      const lines = before.split('\n')
      lines.forEach((line, i) => {
        const k = `${b}-${i}`
        const quote = /^>\s/.exec(line), bullet = /^\s*[-*]\s+/.exec(line), number = /^\s*(\d{1,3})\.\s+/.exec(line), head = /^(#{1,3})\s+/.exec(line), small = /^-#\s+/.exec(line)
        const said = (from: number) => discordMarked(line.slice(from), k, name)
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
  const said = service === 'discord'
    ? text.replace(/<@!?(\d+)>/g, (_, id: string) => { const n = name?.(id); return `@${n && n !== id ? n : 'someone'}` }).replace(/<#(\d+)>/g, (_, id: string) => { const n = name?.(id); return n && n !== id ? `#${n.replace(/^#/, '')}` : '#channel' }).replace(/<a?:(\w+):\d+>/g, ':$1:').replace(/(\*\*|__|~~|\|\|)(\S(?:.*?\S)?)\1/g, '$2')
    : text.replace(/@(\d{6,})/g, (all, digits: string) => { const n = name?.(`${digits}@s.whatsapp.net`); return n && n !== digits ? `@${n}` : all })
  return said.replace(/([*_~`])(\S(?:.*?\S)?)\1/g, '$2')
}

/** A message's words, formatted as its service formats them. */
export function Words({ text, entities, mentions, nameFor, service }: { text: string; entities?: Entity[] | null; mentions?: string[] | null; nameFor?: (id: string) => string | null; service?: string }) {
  if (entities?.length) return <TelegramWords text={text} entities={entities} name={nameFor} />
  const mention = mentions?.length ? (digits: string) => { const id = mentions.find((m) => m.split('@')[0] === digits); return id ? nameFor?.(id) ?? `+${digits}` : null } : undefined
  if (service === 'discord') return <DiscordWords text={text} name={nameFor} />
  if (service === 'whatsapp' || service === undefined) return <WhatsAppWords text={text} mention={mention} />
  return <>{linked(text, 'w', mention)}</>
}
