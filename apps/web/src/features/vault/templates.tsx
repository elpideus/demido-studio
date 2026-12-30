/* Templates, as Obsidian's own plugin has them: notes in one folder (`.obsidian/templates.json`, else "Templates"), put into the
   note that is open or begun a new one with. `{{title}}`, `{{date}}` and `{{time}}` are filled in, also with a form of their own
   (`{{date:DD.MM.YYYY}}`); properties of the template go to those of the note, and none that is there is changed. */
import { useMemo, useState } from 'react'
import { isMap, isScalar, isSeq, parseDocument, type Document } from 'yaml'
import { FileText } from 'lucide-react'
import { newFile, readText, saveText } from '@/data/session-files'
import type { NoteSummary } from '@/data/places'
import { Button, Dialog, Icon } from '@/ui'
import { isSend } from '@/ui/keys'
import { dayWritten } from './daily'
import { answers } from './switcher'
import { joined, split } from './properties'

export interface TemplateSet { folder: string; date: string; time: string }
const FILE = '.obsidian/templates.json'
type Own = { folder?: unknown; dateFormat?: unknown; timeFormat?: unknown }
const word = (v: unknown, or: string) => (typeof v === 'string' && v.trim() ? v.trim() : or)
const own = (where: string) => readText(where, FILE, 0).then((o) => ({ ...o, is: (JSON.parse(o.text) ?? {}) as Own }))
export async function templateSet(where: string): Promise<TemplateSet> {
  const is = await own(where).then((o) => o.is, (): Own => ({}))
  return { folder: word(is.folder, 'Templates').replace(/^\/+|\/+$/g, ''), date: word(is.dateFormat, 'YYYY-MM-DD'), time: word(is.timeFormat, 'HH:mm') }
}
/** Keeps the templates in another folder: written where Obsidian looks for it too, and nothing else there is changed. */
export async function keepTemplatesIn(where: string, folder: string): Promise<void> {
  const was = await own(where).catch(() => null)
  if (!was) await newFile(where, FILE).catch(() => {})
  await saveText(where, FILE, `${JSON.stringify({ ...was?.is, folder }, null, 2)}\n`, was?.version ?? '*')
}
export const templatesIn = (notes: NoteSummary[], folder: string) => notes.filter((n) => !folder || n.path.toLowerCase().startsWith(`${folder.toLowerCase()}/`))

/** The text of a template with what it asks for filled in. */
export function filled(text: string, title: string, set: Pick<TemplateSet, 'date' | 'time'>, now = new Date()): string {
  return text.replace(/\{\{\s*(date|time|title)\s*(?::([^}]*))?\}\}/gi, (_, what: string, format?: string) => (what.toLowerCase() === 'title' ? title : dayWritten(format?.trim() || (what.toLowerCase() === 'time' ? set.time : set.date), now)))
}

const keyOf = (k: unknown) => String(isScalar(k) ? k.value : k)
/** The properties of a template put to those of a note: new ones after the others; what a list lacks, at its end; and a value
    where the note has none. `null` where either cannot be read: then the note's stay as they are. */
export function withProperties(front: string | null, more: string | null): string | null {
  if (more === null || !more.trim()) return front
  if (front === null || !front.trim()) return more
  const note = parseDocument(front) as Document, from = parseDocument(more)
  if (note.errors.length || from.errors.length || !isMap(note.contents) || !isMap(from.contents)) return front
  for (const pair of from.contents.items) {
    const key = keyOf(pair.key), at = note.contents.items.find((p) => keyOf(p.key) === key)
    if (!at) note.contents.items.push(pair as never)
    else if (at.value === null || (isScalar(at.value) && (at.value.value === null || at.value.value === ''))) at.value = pair.value as never
    else if (isSeq(at.value) && isSeq(pair.value)) {
      const has = new Set(at.value.items.map(keyOf))
      for (const v of pair.value.items) if (!has.has(keyOf(v))) at.value.items.push(v)
    }
  }
  return note.toString().replace(/\n+$/, '')
}

/** A template in a new note, whole. */
export const begunWith = (template: string, title: string, set: TemplateSet, now = new Date()) => filled(template, title, set, now)
/** What a template puts in a note that is there: the note's properties as they are with it, and the words for the place where the
    cursor is. */
export function putInto(note: string, template: string, title: string, set: TemplateSet, now = new Date()): { front: string | null; words: string } {
  const t = split(filled(template, title, set, now)), n = split(note)
  return { front: withProperties(n.front, t.front), words: t.body }
}
export const withFront = (note: string, front: string | null) => joined(front, split(note).body)

/** Asks which template. */
export function PickTemplate({ title, folder, templates, onPick, onFirst, onClose }: { title: string; folder: string; templates: NoteSummary[]; onPick: (n: NoteSummary) => void; onFirst: () => void; onClose: () => void }) {
  const [typed, setTyped] = useState(''), [at, setAt] = useState(0)
  const list = useMemo(() => templates.map((n) => ({ n, how: answers(n.title, typed) })).filter((x): x is { n: NoteSummary; how: number } => x.how !== null).sort((a, b) => b.how - a.how || a.n.title.localeCompare(b.n.title)).map((x) => x.n), [templates, typed])
  const take = (n: NoteSummary | undefined) => { if (n) { onClose(); onPick(n) } }
  if (!templates.length) return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title} text={`Templates are the notes in the folder “${folder || 'the vault itself'}”. There is none yet.`}
      actions={<><Button variant="ghost" onClick={onClose}>Close</Button><Button variant="primary" onClick={() => { onClose(); onFirst() }}>Make the first one</Button></>} />
  )
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title}>
      <div className="vault__go">
        <input className="d-input" autoFocus role="combobox" aria-expanded="true" aria-controls="vault-templates" aria-activedescendant={list.length ? `vault-template-${at}` : undefined} aria-label="The name of a template" placeholder="Its name, or a part of it" value={typed} spellCheck={false} autoComplete="off" onChange={(e) => { setTyped(e.target.value); setAt(0) }}
          onKeyDown={(e) => { if (e.nativeEvent.isComposing) return; if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && list.length) { e.preventDefault(); setAt((at + (e.key === 'ArrowDown' ? 1 : list.length - 1)) % list.length) } else if (isSend(e)) { e.preventDefault(); take(list[at]) } }} />
        <div id="vault-templates" role="listbox" aria-label="Templates" className="vault__go-list">
          {list.map((n, i) => <div key={n.path} id={`vault-template-${i}`} role="option" aria-selected={i === at} className="vault__go-row" onMouseMove={() => { if (i !== at) setAt(i) }} onClick={() => take(n)}><Icon icon={FileText} size="sm" /><span className="files__name" dir="auto">{n.title}</span></div>)}
          {!list.length && <p className="app-empty">No template is called so.</p>}
        </div>
      </div>
    </Dialog>
  )
}
/** What the first template says, to be written over. */
export const FIRST = '# {{title}}\n\n{{date}}\n\n'
