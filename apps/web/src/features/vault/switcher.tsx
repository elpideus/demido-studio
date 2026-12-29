/* Going to a note by its name, from anywhere in the Vault (Ctrl+O): the letters may be anywhere in the name, in order; the notes
   opened last stand first while nothing is typed; a name no note has makes one. */
import { useEffect, useId, useMemo, useRef, useState } from 'react'
import { Plus, Search } from 'lucide-react'
import type { NoteSummary } from '@/data/places'
import { Dialog, Icon } from '@/ui'
import { noteName } from './links'

/** How well a name answers what was typed; none when it does not. More is better. */
export function answers(name: string, typed: string): number | null {
  const n = name.toLocaleLowerCase(), t = typed.toLocaleLowerCase().trim()
  if (!t) return 0
  if (n === t) return 1000
  if (n.startsWith(t)) return 800 - n.length
  const at = n.indexOf(t)
  if (at > 0) return (/[\s\-_/.]/.test(n[at - 1]!) ? 600 : 400) - n.length
  const words = t.split(/\s+/)
  if (words.length > 1 && words.every((w) => n.includes(w))) return 300 - n.length
  // Its letters in order: the closer together, the better.
  let i = -1, gaps = 0
  for (const c of t.replace(/\s+/g, '')) { const next = n.indexOf(c, i + 1); if (next < 0) return null; if (i >= 0) gaps += next - i - 1; i = next }
  return 200 - gaps - n.length
}

interface Offer { path: string; title: string; folder: string; by?: string }
const MOST = 50
/** While nothing is typed, the note that is open is not one to go to. */
export function offers(notes: NoteSummary[], recent: string[], typed: string, now = ''): Offer[] {
  const of = (n: NoteSummary, by?: string): Offer => ({ path: n.path, title: n.title, folder: n.path.split('/').slice(0, -1).join('/'), by })
  if (!typed.trim()) {
    const known = new Map(notes.map((n) => [n.path, n])), first = recent.filter((p) => p !== now).map((p) => known.get(p)).filter((n): n is NoteSummary => Boolean(n)), seen = new Set(first)
    return [...first, ...notes.filter((n) => !seen.has(n) && n.path !== now).sort((a, b) => (b.modified ?? 0) - (a.modified ?? 0))].slice(0, MOST).map((n) => of(n))
  }
  const found: { o: Offer; how: number }[] = []
  for (const n of notes) {
    let best = answers(n.title, typed), by: string | undefined
    for (const a of n.aliases) { const how = answers(a, typed); if (how !== null && (best === null || how > best)) { best = how; by = a } }
    // With a "/" the folders count too.
    if (best === null && typed.includes('/')) { const how = answers(n.path.replace(/\.md$/i, ''), typed); if (how !== null) best = how - 100 }
    if (best !== null) found.push({ o: of(n, by), how: best })
  }
  return found.sort((a, b) => b.how - a.how || a.o.title.localeCompare(b.o.title)).slice(0, MOST).map((f) => f.o)
}

export function Switcher({ notes, now, recent, onOpen, onMake, onClose }: { notes: NoteSummary[]; now: string; recent: string[]; onOpen: (path: string, newWindow: boolean) => void; onMake: (name: string) => void; onClose: () => void }) {
  const [typed, setTyped] = useState('')
  const [at, setAt] = useState(0)
  const id = useId()
  const box = useRef<HTMLDivElement>(null)
  const list = useMemo(() => offers(notes, recent, typed, now), [notes, recent, typed, now])
  const name = typed.trim().replace(/\.md$/i, '')
  const makes = Boolean(name) && !/[#|^:[\]\\]/.test(name) && !notes.some((n) => noteName(n.path).toLocaleLowerCase() === name.toLocaleLowerCase() || n.path.toLocaleLowerCase() === `${name.toLocaleLowerCase()}.md`)
  const count = list.length + (makes ? 1 : 0)
  useEffect(() => { box.current?.querySelector(`[data-n="${at}"]`)?.scrollIntoView?.({ block: 'nearest' }) }, [at])
  const go = (i: number, newWindow: boolean) => { const o = list[i]; if (o) onOpen(o.path, newWindow); else if (makes) onMake(name); else return; onClose() }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Go to a note">
      <div className="vault__go">
        <label className="d-input-wrap"><Icon icon={Search} /><input className="d-input" autoFocus role="combobox" aria-expanded="true" aria-controls={`${id}-list`} aria-activedescendant={count ? `${id}-${at}` : undefined} aria-label="The name of a note" placeholder="Its name, or a part of it" value={typed} spellCheck={false} autoComplete="off"
          onChange={(e) => { setTyped(e.target.value); setAt(0) }}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing) return
            if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); if (count) setAt((at + (e.key === 'ArrowDown' ? 1 : count - 1)) % count) }
            else if (e.key === 'Enter') { e.preventDefault(); go(at, e.ctrlKey || e.metaKey) }
          }} /></label>
        <div ref={box} id={`${id}-list`} role="listbox" aria-label="Notes" className="vault__go-list">
          {list.map((o, i) => (
            <div key={o.path} id={`${id}-${i}`} data-n={i} role="option" aria-selected={i === at} className="vault__go-row" onMouseMove={() => { if (i !== at) setAt(i) }} onClick={(e) => go(i, e.ctrlKey || e.metaKey)}>
              <span className="files__name" dir="auto">{o.title}</span>
              <span className="files__inside" dir="auto">{o.by ? `also called ${o.by}` : o.folder}</span>
            </div>
          ))}
          {makes && <div id={`${id}-${list.length}`} data-n={list.length} role="option" aria-selected={at === list.length} className="vault__go-row" onMouseMove={() => { if (at !== list.length) setAt(list.length) }} onClick={() => go(list.length, false)}><Icon icon={Plus} size="sm" /><span className="files__name" dir="auto">Make “{name}”</span></div>}
          {!count && <p className="app-empty">{typed.trim() ? 'No note is called so.' : notes.length ? 'There is no other note yet. Write a name to make one.' : 'No notes yet. Write a name to make the first one.'}</p>}
        </div>
        <p className="d-type-caption d-text-tertiary">Enter opens it, Ctrl+Enter in a new window.</p>
      </div>
    </Dialog>
  )
}
