/* What a person writes in the box, and what goes to the service (DECISIONS G65).

   In the box, formatting is marks around the words, and somebody who is named is "@" and their name. WhatsApp and Discord
   take the marks as they are. Telegram takes plain words with the formatting beside them, so its marks (those of Telegram
   Desktop, and "<u>" and a link to an emoji for what those lack) are taken out here and said by their places. Who is named
   goes as each service names them: by number for WhatsApp, by id for Discord, and for Telegram beside the words, or by
   username, which is what stands in the box then. A Discord channel ("#general") and a server's own emoji (":heron:") are
   named by their ids in the same way.

   Only who was picked is named: "@Mary" typed by hand, or pasted, names nobody. */
import type { Entity } from './words'

/** Somebody or something picked to be named: what stands in the box for it, and which it is. */
export interface Pick { at: string; id: string; kind: 'person' | 'role' | 'everyone' | 'channel' | 'emoji'; /** An emoji that moves. */ moving?: boolean }
export const NO_PICKS: Pick[] = []
/** What goes to the core with a message, beside its other parts. */
export interface Wire { text: string; mentions?: string[]; entities?: Entity[] }

/** Whether a letter or a number begins at a place, or ends right before it: a name does not begin or end in the middle of
    a word. Some letters are two places long. */
const begins = (text: string, at: number) => /^[\p{L}\p{N}_]/u.test(text.slice(at, at + 2))
const ends = (text: string, at: number) => /[\p{L}\p{N}_]$/u.test(text.slice(Math.max(0, at - 2), at))

/** Every place where one of the picked stands in the words, from the first; the longest name where two begin alike. */
function placesOf(text: string, picks: Pick[]): { from: number; to: number; pick: Pick }[] {
  const by = [...picks].sort((a, b) => b.at.length - a.at.length), out: { from: number; to: number; pick: Pick }[] = []
  if (!by.length) return out
  for (let i = 0; i < text.length; i++) {
    // An emoji may stand right after another, or in a word; a name may not.
    if (!'@#:'.includes(text[i]!)) continue
    const pick = by.find((p) => text.startsWith(p.at, i) && (p.kind === 'emoji' || (!ends(text, i) && !begins(text, i + p.at.length))))
    if (pick) { out.push({ from: i, to: i + pick.at.length, pick }); i += pick.at.length - 1 }
  }
  return out
}

const PAIRS: [string, string, string][] = [['**', '**', 'bold'], ['__', '__', 'italic'], ['~~', '~~', 'strike'], ['||', '||', 'spoiler'], ['`', '`', 'code'], ['<u>', '</u>', 'underline']]
const LINK = /^\[([^\]\n]+)\]\((https?:\/\/[^\s)]+|tg:\/\/[^\s)]+)\)/
/** One of Telegram's custom emoji, written as Telegram's own Markdown writes it: a link whose words are the plain one. */
const EMOJI = 'tg://emoji?id='

/** Telegram's marks taken out of the words: what is left, and the formatting by its places. A mark that is not closed, or
    holds nothing, stays as it was written. */
export function fromMarks(text: string): { text: string; entities: Entity[] } {
  const entities: Entity[] = []
  let out = ''
  const lines = (from: string): void => {
    let i = 0
    while (i < from.length) {
      const rest = from.slice(i), start = i === 0 || from[i - 1] === '\n'
      const block = /^```([\w+#.-]*)\n?([\s\S]+?)\n?```/.exec(rest)
      if (block) {
        // "```word```": the word is what is in it, not the name of a language.
        const inside = block[2]!
        entities.push({ kind: 'pre', offset: out.length, length: inside.length, ...(block[1] ? { language: block[1] } : {}) })
        out += inside
        i += block[0].length
        continue
      }
      // Lines that begin with "> ", one after the other, are one quote.
      const quote = start ? /^(?:> ?[^\n]*(?:\n|$))+/.exec(rest) : null
      if (quote && quote[0].replace(/^> ?/gm, '').trim()) {
        const body = quote[0].replace(/^> ?/gm, '').replace(/\n$/, ''), at = out.length
        lines(body)
        entities.push({ kind: 'quote', offset: at, length: out.length - at })
        i += quote[0].length
        if (quote[0].endsWith('\n')) out += '\n'
        continue
      }
      const link = LINK.exec(rest)
      if (link) {
        const at = out.length
        lines(link[1]!)
        entities.push({ kind: 'link', offset: at, length: out.length - at, url: link[2] })
        if (link[2]!.startsWith(EMOJI)) entities[entities.length - 1] = { kind: 'emoji', offset: at, length: out.length - at, id: link[2]!.slice(EMOJI.length) }
        i += link[0].length
        continue
      }
      const pair = PAIRS.find(([m]) => rest.startsWith(m))
      if (pair) {
        const [mark, after, kind] = pair, end = rest.indexOf(after, mark.length), inside = end > 0 ? rest.slice(mark.length, end) : ''
        if (inside && inside.trim() === inside && (kind !== 'code' || !inside.includes('\n'))) {
          const at = out.length
          if (kind === 'code') out += inside
          else lines(inside)
          entities.push({ kind, offset: at, length: out.length - at })
          i += end + after.length
          continue
        }
      }
      out += from[i]
      i++
    }
  }
  lines(text)
  return { text: out, entities: entities.filter((e) => e.length > 0).sort((a, b) => a.offset - b.offset || b.length - a.length) }
}

/** The other way: Telegram's words and formatting as they are written in the box, to be changed there. Who is named beside
    the words comes back as a pick. */
export function toMarks(text: string, entities: Entity[]): { text: string; picks: Pick[] } {
  const picks: Pick[] = [], puts: { at: number; end: boolean; size: number; mark: string }[] = []
  for (const e of entities) {
    const to = e.offset + e.length
    const around = (before: string, after: string) => { puts.push({ at: e.offset, end: false, size: e.length, mark: before }, { at: to, end: true, size: e.length, mark: after }) }
    const pair = PAIRS.find(([, , kind]) => kind === e.kind)
    if (pair) around(pair[0], pair[1])
    else if (e.kind === 'pre') around(`\`\`\`${e.language ?? ''}\n`, '\n```')
    else if (e.kind === 'link' && e.url) around('[', `](${e.url})`)
    else if (e.kind === 'emoji' && e.id) around('[', `](${EMOJI}${e.id})`)
    else if (e.kind === 'quote') {
      for (let i = e.offset; i < to; i++) if (i === e.offset || text[i - 1] === '\n') puts.push({ at: i, end: false, size: Infinity, mark: '> ' })
    } else if (e.kind === 'mention' && e.id) {
      const said = text.slice(e.offset, to), at = said.startsWith('@') ? said : `@${said}`
      if (at !== said) puts.push({ at: e.offset, end: false, size: 0, mark: '@' })
      picks.push({ at, id: e.id, kind: 'person' })
    }
  }
  // At one place what ends goes first, the shorter before the longer; then what begins, the longer before the shorter.
  puts.sort((a, b) => a.at - b.at || Number(b.end) - Number(a.end) || (a.end ? a.size - b.size : b.size - a.size))
  let out = '', from = 0
  for (const p of puts) { out += text.slice(from, p.at) + p.mark; from = p.at }
  return { text: out + text.slice(from), picks }
}

/** How a service names it in the words themselves. */
function codeOf(service: string, { id, kind, at, moving }: Pick): string {
  if (service === 'whatsapp') return `@${id.split('@')[0]}`
  switch (kind) {
    case 'role': return `<@&${id}>`
    case 'everyone': return `@${id}`
    case 'channel': return `<#${id}>`
    case 'emoji': return `<${moving ? 'a' : ''}${at}${id}>`
    default: return `<@${id}>`
  }
}

/** A message as its service takes it. */
export function wire(service: string, said: string, picks: Pick[]): Wire {
  if (service === 'telegram') {
    const plain = fromMarks(said), entities = plain.entities
    let text = plain.text
    // From the last to the first, so that the places before stay as they are. What is code names nobody.
    for (const { from, to, pick } of placesOf(text, picks).reverse()) {
      if (entities.some((e) => (e.kind === 'code' || e.kind === 'pre') && e.offset <= from && e.offset + e.length >= to)) continue
      // The name alone, without the "@" that stands for it in the box.
      const by = pick.at.slice(1)
      text = text.slice(0, from) + by + text.slice(to)
      for (const e of entities) {
        if (e.offset >= to) e.offset--
        else if (e.offset + e.length >= to) e.length--
      }
      entities.push({ kind: 'mention', offset: from, length: by.length, id: pick.id })
    }
    return { text, ...(entities.length ? { entities: entities.sort((a, b) => a.offset - b.offset || b.length - a.length) } : {}) }
  }
  const named = new Set<string>()
  let text = '', from = 0
  for (const p of placesOf(said, picks)) {
    const { id, kind } = p.pick
    if (kind !== 'channel' && kind !== 'emoji') named.add(kind === 'role' ? `&${id}` : id)
    text += said.slice(from, p.from) + codeOf(service, p.pick)
    from = p.to
  }
  return { text: text + said.slice(from), ...(named.size ? { mentions: [...named] } : {}) }
}

/** A pick for somebody of this name. Where another one of that name is picked already, what stands in the box tells them
    apart: two people are never taken for one. */
export function pickOf(picks: Pick[], sign: string, name: string, more: Omit<Pick, 'at'>, apart = more.id.split('@')[0]!.slice(-4)): Pick {
  const at = sign === ':' ? `:${name}:` : `${sign}${name.replace(/^[@#]/, '').replace(/\s+/g, ' ').trim()}`
  return { ...more, at: picks.some((p) => p.at === at && (p.id !== more.id || p.kind !== more.kind)) ? (sign === ':' ? `:${name}~${apart}:` : `${at} (${apart})`) : at }
}

/** What a sent message was, as it is written in the box, to be changed: its marks, and the names of those it names. */
export function unwire(service: string, text: string, extra: { entities?: Entity[]; mentions?: string[] } | null | undefined, name: (id: string) => string | null | undefined): { text: string; picks: Pick[] } {
  if (service === 'telegram') return toMarks(text, extra?.entities ?? [])
  const picks: Pick[] = []
  const as = (sign: string, called: string, more: Omit<Pick, 'at'>) => {
    const had = picks.find((p) => p.id === more.id && p.kind === more.kind)
    if (had) return had.at
    const pick = pickOf(picks, sign, called, more)
    picks.push(pick)
    return pick.at
  }
  const known = (id: string) => { const n = name(id); return n && n !== id ? n : null }
  if (service === 'whatsapp') {
    return { text: text.replace(/@(\d{5,})/g, (all, digits: string) => { const id = extra?.mentions?.find((m) => m.split('@')[0] === digits); return id ? as('@', known(id) ?? digits, { id, kind: 'person' }) : all }), picks }
  }
  // Whoever has no name here stays as Discord writes them, which it takes as well.
  const out = text.replace(/<(@!?|@&|#)(\d+)>|<(a?):(\w+):(\d+)>/g, (all, sign: string | undefined, id: string, moving: string, emoji: string, number: string) => {
    if (emoji) return as(':', emoji, { id: number, kind: 'emoji', ...(moving ? { moving: true } : {}) })
    const called = known(sign === '@&' ? `&${id}` : id)
    return called ? as(sign === '#' ? '#' : '@', called, { id, kind: sign === '#' ? 'channel' : sign === '@&' ? 'role' : 'person' }) : all
  })
  for (const all of ['everyone', 'here']) if (extra?.mentions?.includes(all) || new RegExp(`(?<!\\w)@${all}\\b`).test(out)) picks.push({ at: `@${all}`, id: all, kind: 'everyone' })
  return { text: out, picks }
}

/** What may be typed after each sign for it to be a name that is begun. A person's may have a space in it. */
const BEGUN: Record<string, RegExp> = { '@': /^(?:[^\s@][^\s@]*(?: [^\s@]*)?)?$/u, '#': /^[\p{L}\p{N}_-]*$/u, ':': /^\w{2,}$/ }
/** The name that is being typed at the caret: its sign, where it begins, and the letters so far. `signs`: those that mean
    something here. */
export function naming(text: string, caret: number, signs = '@'): { sign: string; from: number; q: string } | null {
  const before = text.slice(0, caret)
  let from = -1
  for (const s of signs) from = Math.max(from, before.lastIndexOf(s))
  if (from < 0 || ends(before, from)) return null
  const sign = before[from]!, q = before.slice(from + 1)
  return q.length <= 32 && BEGUN[sign]?.test(q) ? { sign, from, q } : null
}
