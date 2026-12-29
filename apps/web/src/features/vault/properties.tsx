/* A note's properties (research note 46): the YAML between `---` lines at its very top, edited as a form, each by its
   type (text, list, number, checkbox, date, date and time; `tags` and `aliases` as lists), and written back with
   `yaml`'s document, which keeps the comments, the order and the form of what was not changed. Nested properties,
   which Obsidian does not edit either, are shown and left as they are. */
import { useMemo, useState } from 'react'
import { isMap, isScalar, isSeq, parseDocument, type Document } from 'yaml'
import { Plus, X } from 'lucide-react'
import { Button, Icon, Tip } from '@/ui'
import { isSend } from '@/ui/keys'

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

type Kind = 'text' | 'list' | 'number' | 'checkbox' | 'date' | 'datetime' | 'nested'
const DATE = /^\d{4}-\d{2}-\d{2}$/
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

/** `[[Name]]` in a property: a link (Obsidian quotes them). */
const LINK = /^\[\[([^\]]+)\]\]$/

function ListValue({ values, tag, onChange, onFollow }: { values: string[]; tag: boolean; onChange: (v: string[]) => void; onFollow: (target: string) => void }) {
  const [adding, setAdding] = useState('')
  const add = () => {
    const v = adding.trim().replace(tag ? /^#/ : /^$/, '')
    if (v && !values.includes(v)) onChange([...values, v])
    setAdding('')
  }
  return (
    <span className="vault__list">
      {values.map((v) => {
        const link = LINK.exec(v)
        return (
          <span key={v} className={tag ? 'vault__chip vault__chip--tag' : 'vault__chip'}>
            {link ? <button type="button" className="vault__prop-link" onClick={() => onFollow(link[1])}>{link[1]}</button> : tag ? `#${v}` : v}
            <button type="button" className="vault__chip-x" aria-label={`Take ${v} out`} onClick={() => onChange(values.filter((x) => x !== v))}><Icon icon={X} size="sm" /></button>
          </span>
        )
      })}
      <input className="vault__chip-input" value={adding} placeholder={values.length ? '' : tag ? 'Add a tag' : 'Add one'} aria-label="Add one" onChange={(e) => setAdding(e.target.value)}
        onKeyDown={(e) => { if (isSend(e) || (e.key === ',' && !e.nativeEvent.isComposing)) { e.preventDefault(); add() } else if (e.key === 'Backspace' && !adding && values.length) onChange(values.slice(0, -1)) }} onBlur={add} />
    </span>
  )
}

export function Properties({ front, readOnly, onChange, onFollow }: { front: string; readOnly: boolean; onChange: (front: string) => void; onFollow: (target: string) => void }) {
  const doc = useMemo(() => parseDocument(front), [front])
  const [naming, setNaming] = useState<string | null>(null)
  const problem = doc.errors[0]?.message
  if (problem) return <div className="vault__props vault__props--wrong">The properties at the top cannot be read ({problem.split('\n')[0]}). Edit them in Source.</div>
  const map = doc.contents
  const entries: [string, unknown][] = isMap(map) ? map.items.map((pair) => [String(isScalar(pair.key) ? pair.key.value : pair.key), (doc.toJS() as Record<string, unknown>)?.[String(isScalar(pair.key) ? pair.key.value : pair.key)]]) : []
  const change = (mutate: (d: Document) => void) => {
    const d = parseDocument(front)
    mutate(d)
    onChange(d.toString().replace(/\n+$/, ''))
  }
  const set = (key: string, value: unknown) => change((d) => {
    if (value === undefined) d.delete(key)
    else {
      const node = d.createNode(value)
      // A link in a property is quoted, as Obsidian writes it.
      if (isScalar(node) && typeof value === 'string' && LINK.test(value)) node.type = 'QUOTE_DOUBLE'
      if (isSeq(node)) node.items.forEach((it) => { if (isScalar(it) && typeof it.value === 'string' && LINK.test(it.value)) it.type = 'QUOTE_DOUBLE' })
      d.set(key, node)
    }
  })
  return (
    <div className="vault__props" aria-label="Properties">
      {entries.map(([key, value]) => {
        const kind = kindOf(key, value)
        const id = `prop-${key}`
        return (
          <div key={key} className="vault__prop">
            <label htmlFor={id} className="vault__prop-name">{key}</label>
            <span className="vault__prop-value">
              {kind === 'list' ? <ListValue values={(Array.isArray(value) ? value : value === null || value === undefined ? [] : String(value).split(/[,\s]+/).filter(Boolean)).map(String)} tag={key === 'tags'} onChange={(v) => set(key, v)} onFollow={onFollow} />
                : kind === 'checkbox' ? <input id={id} type="checkbox" checked={Boolean(value)} disabled={readOnly} onChange={(e) => set(key, e.target.checked)} />
                : kind === 'number' ? <input id={id} className="vault__prop-input" type="number" value={String(value)} disabled={readOnly} onChange={(e) => set(key, e.target.value === '' ? null : Number(e.target.value))} />
                : kind === 'date' ? <input id={id} className="vault__prop-input" type="date" value={String(value)} disabled={readOnly} onChange={(e) => set(key, e.target.value)} />
                : kind === 'datetime' ? <input id={id} className="vault__prop-input" type="datetime-local" value={String(value).slice(0, 16)} disabled={readOnly} onChange={(e) => set(key, e.target.value.length === 16 ? `${e.target.value}:00` : e.target.value)} />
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
            {!readOnly && <Tip label={`Take out ${key}`}><Button size="sm" variant="ghost" iconOnly aria-label={`Take out ${key}`} onClick={() => set(key, undefined)}><Icon icon={X} size="sm" /></Button></Tip>}
          </div>
        )
      })}
      {!readOnly && (naming === null
        ? <Button size="sm" variant="ghost" onClick={() => setNaming('')}><Icon icon={Plus} size="sm" />Add a property</Button>
        : <form className="vault__prop" onSubmit={(e) => { e.preventDefault(); const k = (naming ?? '').trim(); if (k && !entries.some(([x]) => x === k)) set(k, k === 'tags' || k === 'aliases' ? [] : ''); setNaming(null) }}>
            <input className="vault__prop-input" autoFocus placeholder="Its name" value={naming} onChange={(e) => setNaming(e.target.value)} onBlur={() => setNaming(null)} onKeyDown={(e) => { if (e.key === 'Escape') setNaming(null) }} />
          </form>)}
    </div>
  )
}
