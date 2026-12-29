/* A line of addresses: as each is typed, the people the person has mail from or to are offered. */
import { useId, useMemo, useState, type KeyboardEvent } from 'react'
import { Face } from '@/ui/list'
import { people as read, written, type Person } from './words'

/** Everybody in these lines, those met most often first, each once. */
export function met(lines: string[], not: ReadonlySet<string>): Person[] {
  const all = new Map<string, Person & { n: number }>()
  for (const line of lines) for (const p of read(line)) {
    const key = p.address.toLowerCase()
    if (!key.includes('@') || not.has(key) || /^(no-?reply|do-?not-?reply|mailer-daemon)/.test(key)) continue
    const was = all.get(key)
    all.set(key, { address: p.address, name: was?.name || p.name, n: (was?.n ?? 0) + 1 })
  }
  return [...all.values()].sort((a, b) => b.n - a.n)
}

export function To({ value, onChange, known, label, placeholder, autoFocus }: { value: string; onChange: (v: string) => void; known: Person[]; label: string; placeholder?: string; autoFocus?: boolean }) {
  const id = useId()
  const [open, setOpen] = useState(false)
  /** The one gone to with the arrows, or under the pointer. */
  const [gone, setGone] = useState<number | null>(null)
  // What is being typed is what stands after the last comma.
  const cut = Math.max(value.lastIndexOf(','), value.lastIndexOf(';')) + 1
  const typed = value.slice(cut).trim().toLocaleLowerCase()
  const fits = useMemo(() => {
    if (!typed) return []
    const there = new Set(read(value.slice(0, cut)).map((p) => p.address.toLowerCase()))
    return known.filter((p) => !there.has(p.address.toLowerCase()) && p.address.toLowerCase() !== typed && (p.address.toLowerCase().startsWith(typed) || p.name.toLocaleLowerCase().split(/\s+/).some((w) => w.startsWith(typed)) || p.name.toLocaleLowerCase().startsWith(typed))).slice(0, 6)
  }, [known, typed, value, cut])
  const shown = open && fits.length > 0
  // An address that is whole is what the person means, though a longer one begins with it: no other is taken for it
  // unless they went to one.
  const whole = /^\S+@[^\s@]+\.[^\s@.]{2,}$/.test(typed)
  const at = gone ?? (whole ? -1 : 0)
  const take = (p: Person) => { onChange(`${value.slice(0, cut)}${cut ? ' ' : ''}${written(p)}, `); setOpen(false); setGone(null) }
  const press = (e: KeyboardEvent) => {
    if (!shown || e.nativeEvent.isComposing) return
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); setGone(e.key === 'ArrowDown' ? (at + 1) % fits.length : at > 0 ? at - 1 : fits.length - 1) }
    // Shift+Tab goes back to the box before, and takes nobody along.
    else if ((e.key === 'Enter' && !e.ctrlKey && !e.metaKey) || (e.key === 'Tab' && !e.shiftKey)) { const p = fits[at]; if (p) { e.preventDefault(); take(p) } else setOpen(false) }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); setOpen(false) }
  }
  return (
    <span className="mail__people">
      <input className="mail__line" type="text" role="combobox" aria-label={label} aria-expanded={shown} aria-controls={shown ? id : undefined} aria-activedescendant={shown && at >= 0 ? `${id}-${at}` : undefined} aria-autocomplete="list" autoComplete="off" spellCheck={false}
        autoFocus={autoFocus} placeholder={placeholder} value={value} onChange={(e) => { onChange(e.target.value); setOpen(true); setGone(null) }} onKeyDown={press} onBlur={() => setOpen(false)} />
      {shown && (
        <ul id={id} className="d-menu mail__fits" role="listbox" aria-label="People you have mail with">
          {fits.map((p, i) => (
            // Taken as the button goes down: the box would lose the keyboard, and this list with it, before it comes up.
            <li key={p.address} id={`${id}-${i}`} role="option" aria-selected={i === at} className="d-menu__item" data-highlighted={i === at ? '' : undefined} onPointerDown={(e) => { e.preventDefault(); take(p) }} onPointerMove={() => { if (!whole) setGone(i) }}>
              <Face name={p.name || p.address} seed={p.address} size="sm" /><span className="mail__fit"><b dir="auto">{p.name || p.address}</b>{p.name && <small>{p.address}</small>}</span>
            </li>
          ))}
        </ul>
      )}
    </span>
  )
}
