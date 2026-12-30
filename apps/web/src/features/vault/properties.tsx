/* A note's properties (research note 46): the YAML between `---` lines at its very top, edited as a form, each by its
   type (text, list, number, checkbox, date, date and time; `tags` and `aliases` as lists). Only the one that is changed
   is written anew: every other stays letter for letter, for `yaml` would write a telephone number without its plus.
   Nested properties, which Obsidian does not edit either, are shown and left as they are. */
import { useEffect, useId, useMemo, useRef, useState } from 'react'
import { Document, isMap, isScalar, isSeq, parseDocument, type Pair, type Scalar, type Tags as KnownTags } from 'yaml'
import { AlignLeft, Braces, Calendar, CalendarClock, Hash, List, Plus, SquareCheck, Tags, X, type LucideIcon } from 'lucide-react'
import { Button, Icon, Menu, Signal } from '@/ui'
import { DateField } from '@/ui/date'
import { isSend } from '@/ui/keys'
import { plural } from '@/ui/format'
import { dayWritten } from './daily'

/** A note split into its properties' YAML (none when it has none) and the rest. */
export function split(text: string): { front: string | null; body: string } {
  const m = /^---\r?\n([\s\S]*?)\r?\n---[ \t]*(?:\r?\n|$)/.exec(text)
  if (!m) {
    const empty = /^---\r?\n---[ \t]*(?:\r?\n|$)/.exec(text)
    return empty ? { front: '', body: text.slice(empty[0].length) } : { front: null, body: text }
  }
  return { front: m[1], body: text.slice(m[0].length) }
}

/** A note again from its properties and the rest. */
export function joined(front: string | null, body: string): string {
  return front === null ? body : `---\n${front.replace(/\n+$/, '')}${front.trim() ? '\n' : ''}---\n${body}`
}

export const keyOf = (k: unknown) => String(isScalar(k) ? k.value : k)
/** Where the value of a property ends in the text it was read from; its own remark at the end of the line stays. */
const endOf = (front: string, pair: Pair) => {
  const range = (pair.value as Scalar | null)?.range, key = (pair.key as Scalar).range!
  let end = range ? range[1] : front.indexOf(':', key[1]) + 1
  while (end > key[1] && /\s/.test(front[end - 1]!)) end--
  return end
}
/** A property as it is written. */
export const sourceOf = (front: string, pair: Pair) => front.slice((pair.key as Scalar).range![0], endOf(front, pair))
/** A number is written as it was, where it was read from somewhere: "007" in a list stays so when the list gets longer. */
const asWas = (tags: KnownTags): KnownTags => tags.map((t) => (typeof t === 'object' && /:(int|float)$/.test(t.tag) && 'stringify' in t && t.stringify && !t.collection ? { ...t, stringify: (item, ...how) => item.source ?? t.stringify!(item, ...how) } : t))
/** The properties with one of them as `value` says (`undefined`: without it), or as a text that is it. The others are not touched. */
export function withOne(front: string, name: string, value: unknown, text?: string): string {
  const doc = parseDocument(front), map = doc.contents
  if (doc.errors.length || (map && !isMap(map))) return front
  const pair = map?.items.find((p) => keyOf(p.key) === name)
  const was = pair && front.slice(0, (pair.key as Scalar).range![0]).split('\n').at(-1)
  if (text === undefined && value !== undefined) {
    const own = new Document(undefined, { customTags: asWas }), node = own.createNode(value)
    // A link in a property is quoted, as Obsidian writes it.
    for (const it of isSeq(node) ? node.items : [node]) if (isScalar(it) && typeof it.value === 'string' && LINK.test(it.value)) it.type = 'QUOTE_DOUBLE'
    // A list in a line stays in its line.
    if (isSeq(node) && isSeq(pair?.value) && pair.value.flow) node.flow = true
    own.contents = own.createNode({}) as never
    own.set(name, node)
    text = own.toString({ lineWidth: 0, flowCollectionPadding: false }).trimEnd()
  }
  if (!pair) return text === undefined ? front : front.trim() ? `${front}\n${text}` : text
  // Written in a way no note has them (all in one line between braces, a name after "?"): the whole is written anew.
  if (was || (map as { flow?: boolean }).flow) {
    if (text === undefined) doc.delete(name)
    else doc.set(name, parseDocument(text).get(name, true))
    return doc.toString({ lineWidth: 0 }).trimEnd()
  }
  const from = (pair.key as Scalar).range![0], to = endOf(front, pair)
  if (text !== undefined) return front.slice(0, from) + text + front.slice(to)
  const next = front.indexOf('\n', to)
  return (next < 0 ? front.slice(0, from) : front.slice(0, from) + front.slice(next + 1)).replace(/\r?\n$/, '')
}

type Kind = 'text' | 'list' | 'number' | 'checkbox' | 'date' | 'datetime' | 'nested'
/** What is written as a number, and is more than one: a telephone number with its plus, a postcode that begins with 0, a long
    number of an account. It is shown as it is written. */
const asSaid = (node: unknown, value: unknown) => {
  const source = isScalar(node) && typeof value === 'number' ? (node as Scalar & { source?: string }).source : undefined
  return source === undefined || String(value) === source || /^-?(0|[1-9]\d{0,14})\.\d+$/.test(source) ? value : source
}
const DATE = /^\d{4}-\d{2}-\d{2}$/
/** How a day with its time is written, for `dayWritten`. */
const WHEN = 'YYYY-MM-DD[T]HH:mm[:00]'
const DATETIME = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(:\d{2})?$/

function kindOf(key: string, value: unknown): Kind {
  if (key === 'tags' || key === 'aliases' || key === 'cssclasses' || Array.isArray(value)) return 'list'
  if (typeof value === 'boolean') return 'checkbox'
  if (typeof value === 'number') return 'number'
  if (typeof value === 'string' && DATE.test(value)) return 'date'
  if (typeof value === 'string' && DATETIME.test(value)) return 'datetime'
  if (value !== null && typeof value === 'object') return 'nested'
  return 'text'
}

const SIGN: Record<Kind, LucideIcon> = { text: AlignLeft, list: List, number: Hash, checkbox: SquareCheck, date: Calendar, datetime: CalendarClock, nested: Braces }
const KINDS: [Kind, string][] = [['text', 'Text'], ['list', 'List'], ['number', 'Number'], ['checkbox', 'Yes or no'], ['date', 'Date'], ['datetime', 'Date and time']]
/** What a value becomes when it is to be of another kind, as near to what it was as that kind can say. */
export function turned(value: unknown, to: Kind, now = new Date()): unknown {
  const words = Array.isArray(value) ? value.join(', ') : value === null || value === undefined ? '' : String(value)
  const day = /^\d{4}-\d{2}-\d{2}/.exec(words)?.[0] ?? dayWritten('YYYY-MM-DD', now)
  if (to === 'list') return Array.isArray(value) ? value : words ? words.split(/,\s*/) : []
  if (to === 'number') return Number.isFinite(parseFloat(words)) ? parseFloat(words) : 0
  if (to === 'checkbox') return /^(true|yes|1|x)$/i.test(words)
  if (to === 'date') return day
  if (to === 'datetime') return DATETIME.test(words) ? words : `${day}${dayWritten(WHEN.slice(10), now)}`
  return words
}

/** `[[Name]]` in a property: a link (Obsidian quotes them). */
const LINK = /^\[\[([^\]]+)\]\]$/
/** As many of a list are shown at first. */
const MANY = 12

function ListValue({ values, tag, name, onChange, onFollow, onTag }: { values: string[]; tag: boolean; name: string; onChange: (v: string[]) => void; onFollow: (target: string) => void; onTag?: (tag: string) => void }) {
  const [adding, setAdding] = useState('')
  // A note with hundreds of tags still leaves room for the rest of what is said about it.
  const [all, setAll] = useState(false)
  const shown = all || values.length <= MANY + 3 ? values : values.slice(0, MANY)
  const add = () => {
    const v = adding.trim().replace(tag ? /^#/ : /^$/, '')
    if (v && !values.includes(v)) onChange([...values, v])
    setAdding('')
  }
  return (
    <span className="vault__list">
      {shown.map((v) => {
        const link = LINK.exec(v)
        return (
          <span key={v} className={tag ? 'vault__chip vault__chip--tag' : 'vault__chip'}>
            {link ? <button type="button" className="vault__prop-link" onClick={() => onFollow(link[1])}>{link[1]}</button> : tag && onTag ? <button type="button" className="vault__prop-link" title={`Notes with #${v}`} onClick={() => onTag(v)}>#{v}</button> : <span>{tag ? `#${v}` : v}</span>}
            <button type="button" className="vault__chip-x" aria-label={`Take ${v} out`} onClick={() => onChange(values.filter((x) => x !== v))}><Icon icon={X} size="sm" /></button>
          </span>
        )
      })}
      {values.length > MANY + 3 && <button type="button" className="vault__chip vault__chip--more" aria-expanded={all} onClick={() => setAll(!all)}>{all ? 'Show fewer' : plural(values.length - MANY, 'more', 'more')}</button>}
      <input className="vault__chip-input" value={adding} placeholder={values.length ? '+' : tag ? 'Add a tag' : 'Add one'} aria-label={`Add one to ${name}`} onChange={(e) => setAdding(e.target.value)}
        onKeyDown={(e) => { if (isSend(e) || (e.key === ',' && !e.nativeEvent.isComposing)) { e.preventDefault(); add() } else if (e.key === 'Backspace' && !adding && values.length) onChange(values.slice(0, -1)) }} onBlur={add} />
    </span>
  )
}

export function Properties({ front, readOnly, onChange, onFollow, onTag }: { front: string; readOnly: boolean; onChange: (front: string) => void; onFollow: (target: string) => void; onTag?: (tag: string) => void }) {
  const doc = useMemo(() => parseDocument(front), [front])
  const [naming, setNaming] = useState<string | null>(null)
  // One just made is written in at once.
  const [made, setMade] = useState<string | null>(null)
  const ids = useId(), box = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const at = made === null ? null : [...(box.current?.querySelectorAll<HTMLElement>('.vault__prop') ?? [])].find((p) => p.dataset.name === made)?.querySelector<HTMLInputElement>('.vault__prop-value input')
    if (at) { at.focus(); setMade(null) }
  }, [made, front])
  const problem = doc.errors[0]?.message
  if (problem) return <Signal level="caution">The properties at the top of the note cannot be read: {problem.split('\n')[0]} Show its source to mend them.</Signal>
  const map = doc.contents
  if (map && !isMap(map)) return <Signal level="caution">What stands at the top of the note is no list of properties. Show its source to change it.</Signal>
  const all = (map ? doc.toJS() : {}) as Record<string, unknown>
  const entries: [string, unknown][] = map ? map.items.map((pair) => { const key = keyOf(pair.key); return [key, asSaid(pair.value, all[key])] }) : []
  const set = (key: string, value: unknown) => onChange(withOne(front, key, value))
  return (
    <div ref={box} className="vault__props" role="group" aria-label="Properties">
      {entries.map(([key, value]) => {
        const kind = kindOf(key, value)
        const id = `${ids}-${key}`
        return (
          <div key={key} className="vault__prop" data-name={key}>
            <Menu trigger={<button type="button" className="vault__prop-kind" disabled={readOnly} aria-label={`${key}: its kind, and more`}><Icon icon={key === 'tags' ? Tags : SIGN[kind]} size="sm" /></button>} items={[
              ...(kind === 'nested' || key === 'tags' || key === 'aliases' ? [] : [{ kind: 'label' as const, label: 'Its kind' }, ...KINDS.map(([k, label]) => ({ label, lead: <Icon icon={SIGN[k]} size="sm" />, checked: k === kind, onSelect: () => { if (k !== kind) set(key, turned(value, k)) } })), { kind: 'sep' as const }]),
              { label: `Take out ${key}`, lead: <Icon icon={X} size="sm" />, danger: true, onSelect: () => set(key, undefined) },
            ]} />
            <label htmlFor={id} className="vault__prop-name" title={key}>{key}</label>
            <span className="vault__prop-value">
              {kind === 'list' ? <ListValue values={(Array.isArray(value) ? value : value === null || value === undefined ? [] : String(value).split(/[,\s]+/).filter(Boolean)).map(String)} tag={key === 'tags'} name={key} onChange={(v) => set(key, v)} onFollow={onFollow} onTag={onTag} />
                : kind === 'checkbox' ? <input id={id} type="checkbox" checked={Boolean(value)} disabled={readOnly} onChange={(e) => set(key, e.target.checked)} />
                : kind === 'number' ? <input id={id} className="vault__prop-input" type="number" value={String(value)} disabled={readOnly} onChange={(e) => set(key, e.target.value === '' ? null : Number(e.target.value))} />
                : kind === 'date' ? <DateField id={id} className="vault__prop-input" at={Date.parse(`${value}T00:00`)} disabled={readOnly} onChange={(at) => { if (at !== null) set(key, dayWritten('YYYY-MM-DD', new Date(at))) }} />
                : kind === 'datetime' ? <DateField time id={id} className="vault__prop-input" at={Date.parse(String(value))} disabled={readOnly} onChange={(at) => { if (at !== null) set(key, dayWritten(WHEN, new Date(at))) }} />
                : kind === 'nested' ? <code className="vault__prop-nested">{JSON.stringify(value)}</code>
                : (() => {
                    const link = typeof value === 'string' ? LINK.exec(value) : null
                    return (
                      <>
                        <input id={id} className="vault__prop-input" value={value === null || value === undefined ? '' : String(value)} disabled={readOnly} onChange={(e) => set(key, e.target.value)} />
                        {link && <button type="button" className="vault__prop-link" onClick={() => onFollow(link[1])}>Open {link[1]}</button>}
                      </>
                    )
                  })()}
            </span>
          </div>
        )
      })}
      {!readOnly && (naming === null
        ? <Button size="sm" variant="ghost" onClick={() => setNaming('')}><Icon icon={Plus} size="sm" />Add a property</Button>
        : <form className="vault__prop-new" onSubmit={(e) => { e.preventDefault(); const k = (naming ?? '').trim(); if (k && !entries.some(([x]) => x === k)) { set(k, k === 'tags' || k === 'aliases' ? [] : ''); setMade(k) } setNaming(null) }}>
            <input className="d-input" autoFocus placeholder="Its name" aria-label="The name of the new property" value={naming} onChange={(e) => setNaming(e.target.value)} onBlur={() => setNaming(null)} onKeyDown={(e) => { if (e.key === 'Escape') { e.preventDefault(); setNaming(null) } }} />
          </form>)}
    </div>
  )
}
