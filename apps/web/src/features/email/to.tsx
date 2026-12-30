/* A line of addresses. Whoever is in it stands there by their name; as another is typed, the people the person knows are
   offered, those in their own list and those they write with most first, as the core has them (DECISIONS Y30). */
import { useEffect, useId, useRef, useState, type ClipboardEvent, type KeyboardEvent } from 'react'
import { X } from 'lucide-react'
import { useRead } from '@/data/read'
import { cx, Icon } from '@/ui'
import { Face } from '@/ui/list'
import { isAddress, joined, people as read, written, type Person } from './words'

export interface Known extends Person { note?: string; mine?: boolean; written?: number; last_at?: number | null; pictures?: boolean; blocked?: boolean }
export const peoplePath = (q: string, mine = false, most = 8) => `/email/people?q=${encodeURIComponent(q)}${mine ? '&mine=true' : ''}&most=${most}`

/** Where the last address that is whole ends: after the last comma that is not within a name's quotes. */
function endOfWhole(line: string): number {
  let cut = 0, quoted = false
  for (let i = 0; i < line.length; i++) {
    if (line[i] === '"') quoted = !quoted
    else if ((line[i] === ',' || line[i] === ';') && !quoted) cut = i + 1
  }
  return cut
}

export function To({ value, onChange, label, placeholder, autoFocus }: { value: string; onChange: (v: string) => void; label: string; placeholder?: string; autoFocus?: boolean }) {
  const id = useId(), box = useRef<HTMLInputElement>(null)
  const [open, setOpen] = useState(false)
  /** The one gone to with the arrows, or under the pointer. */
  const [gone, setGone] = useState<number | null>(null)
  const cut = endOfWhole(value), there = read(value.slice(0, cut)), text = value.slice(cut).trimStart(), typed = text.trim()
  // Asked for once the typing rests a moment; what was asked for before is known already.
  const [ask, setAsk] = useState('')
  useEffect(() => { const t = setTimeout(() => setAsk(typed), 90); return () => clearTimeout(t) }, [typed])
  const { data } = useRead<Known[]>(open && ask ? peoplePath(ask) : null)
  const has = new Set(there.map((p) => p.address.toLowerCase()))
  const fits = (typed && data ? data : []).filter((p) => !p.blocked && !has.has(p.address.toLowerCase()) && p.address.toLowerCase() !== typed.toLowerCase()).slice(0, 6)
  const shown = open && fits.length > 0
  // An address that is whole is what the person means, though a longer one begins with it: no other is taken for it unless
  // they went to one.
  const whole = isAddress(typed)
  const at = gone ?? (whole ? -1 : 0)
  const put = (all: Person[], rest = '') => { onChange(joined(all) + rest); setGone(null) }
  const take = (p: Person) => { put([...there, p]); setOpen(false) }
  /** What is typed becomes somebody in the line, once it is an address. */
  const settle = () => { const p = read(text)[0]; if (p && isAddress(p.address)) put([...there, ...read(text)]) }
  const press = (e: KeyboardEvent) => {
    if (e.nativeEvent.isComposing) return
    if (shown) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); setGone(e.key === 'ArrowDown' ? (at + 1) % fits.length : at > 0 ? at - 1 : fits.length - 1); return }
      if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); setOpen(false); return }
      // Shift+Tab goes back to the box before, and takes nobody along.
      if ((e.key === 'Enter' && !e.ctrlKey && !e.metaKey) || (e.key === 'Tab' && !e.shiftKey)) { const p = fits[at]; if (p) { e.preventDefault(); take(p); return } }
    }
    if (e.key === 'Enter' && !e.ctrlKey && !e.metaKey) { e.preventDefault(); settle(); setOpen(false) }
    // At the start of the box, the last one goes.
    else if (e.key === 'Backspace' && !text && there.length) { e.preventDefault(); put(there.slice(0, -1)) }
  }
  /** Several at once, one under the other or set off by commas, as they come out of a list. */
  const paste = (e: ClipboardEvent) => {
    const all = e.clipboardData.getData('text/plain').replace(/[\r\n\t]+/g, ', ').replace(/^mailto:/i, '')
    if (!/[,;]/.test(all.trim().replace(/[,;]+$/, ''))) return
    e.preventDefault()
    put([...there, ...read(`${text}${all}`)])
  }
  return (
    <span className="mail__people" onPointerDown={(e) => { if (e.target === e.currentTarget) { e.preventDefault(); box.current?.focus() } }}>
      {there.map((p, i) => (
        <span key={`${p.address}-${i}`} className={cx('d-chip mail__to-one')} data-odd={isAddress(p.address) ? undefined : ''} title={isAddress(p.address) ? p.address : `“${p.address}” is not an address. Press twice to change it.`} onDoubleClick={() => { put(there.filter((_, n) => n !== i), written(p)); box.current?.focus() }}>
          <span dir="auto">{p.name || p.address}</span>
          <button type="button" className="mail__off" tabIndex={-1} aria-label={`Take ${p.name || p.address} out of ${label}`} onClick={() => { put(there.filter((_, n) => n !== i), text); box.current?.focus() }}><Icon icon={X} size="sm" /></button>
        </span>
      ))}
      <input ref={box} className="mail__line" type="text" role="combobox" aria-label={there.length ? `${label}: ${there.map((p) => p.name || p.address).join(', ')}` : label} aria-expanded={shown} aria-controls={shown ? id : undefined} aria-activedescendant={shown && at >= 0 ? `${id}-${at}` : undefined} aria-autocomplete="list" autoComplete="off" spellCheck={false}
        autoFocus={autoFocus} placeholder={there.length ? undefined : placeholder} value={text} onChange={(e) => { onChange(value.slice(0, cut) + (cut ? ' ' : '') + e.target.value); setOpen(true); setGone(null) }} onKeyDown={press} onPaste={paste} onBlur={() => { setOpen(false); settle() }} />
      {shown && (
        <ul id={id} className="d-menu mail__fits" role="listbox" aria-label="People you know">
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
