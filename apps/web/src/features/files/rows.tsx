/* A list whose things may hold others: a folder's files, a vault's notes. One place for what every such list does: the
   arrows go through it, right and left open and shut what holds others, letters find a name, a press chooses (with Ctrl one
   more, with Shift all between), a drag carries what is chosen, and only the rows in view are drawn, so that ten thousand
   notes open as fast as ten. The keyboard stays on the list itself, which says which row it is at: a row that is scrolled
   away takes nothing with it. */
import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type DragEvent, type KeyboardEvent, type MouseEvent, type ReactNode } from 'react'
import { ChevronRight, Ellipsis } from 'lucide-react'
import { Button, cx, Icon, MenuAt, type MenuEntry, type MenuPlace } from '@/ui'
import { byKey, inField } from '@/ui/keys'
import { remOf } from '@/ui/room'

/** `open`: given only for a row that holds others, a folder or a file that was found with lines of it. */
export interface TreeRow { key: string; name: string; depth: number; folder: boolean; open?: boolean }
const holdsOthers = (r: TreeRow) => r.open !== undefined

/** What scrolls the list: the nearest thing around it that does. */
export function scrollerOf(el: Element): HTMLElement | null {
  for (let at = el.parentElement; at; at = at.parentElement) {
    if (/auto|scroll/.test(at.ownerDocument.defaultView!.getComputedStyle(at).overflowY)) return at
  }
  return null
}

/* ───────── what is chosen ───────── */

export interface Chosen {
  /** The row the keyboard is at. */
  at: string | null
  keys: ReadonlySet<string>
  only: (key: string | null) => void
  set: (keys: string[]) => void
  go: (key: string, e: { shiftKey: boolean; ctrlKey: boolean; metaKey: boolean }, pressed: boolean) => void
}
/** Which rows are chosen, as in every file manager. `order` is what is shown now, for what lies between two. */
export function useChosen(order: string[]): Chosen {
  const [s, setS] = useState<{ at: string | null; from: string | null; keys: ReadonlySet<string> }>({ at: null, from: null, keys: new Set() })
  const now = useRef(order)
  now.current = order
  const only = useCallback((key: string | null) => setS({ at: key, from: key, keys: new Set(key === null ? [] : [key]) }), [])
  const set = useCallback((keys: string[]) => setS((was) => ({ at: was.at && keys.includes(was.at) ? was.at : (keys[0] ?? was.at), from: keys[0] ?? null, keys: new Set(keys) })), [])
  const go = useCallback<Chosen['go']>((key, e, pressed) => setS((was) => {
    const more = e.ctrlKey || e.metaKey
    if (e.shiftKey && was.from !== null) {
      const a = now.current.indexOf(was.from), b = now.current.indexOf(key)
      if (a >= 0 && b >= 0) return { at: key, from: was.from, keys: new Set([...(more ? was.keys : []), ...now.current.slice(Math.min(a, b), Math.max(a, b) + 1)]) }
    }
    if (more) {
      // With the arrows, Ctrl moves without choosing; a press adds one, or takes it out.
      if (!pressed) return { ...was, at: key }
      const keys = new Set(was.keys)
      if (keys.has(key)) keys.delete(key)
      else keys.add(key)
      return { at: key, from: key, keys }
    }
    return { at: key, from: key, keys: new Set([key]) }
  }), [])
  return { at: s.at, keys: s.keys, only, set, go }
}

/* ───────── the rows in view ───────── */

/** `over`: how many rows are drawn beyond those in view, each way. */
export function useInView(box: React.RefObject<HTMLElement | null>, count: number, rem: number, over = 12, step = 8) {
  const [span, setSpan] = useState({ from: 0, to: 80 })
  const look = useCallback(() => {
    const el = box.current
    if (!el) return
    const around = scrollerOf(el), high = around?.clientHeight ?? 0
    // Not laid out (or nothing scrolls it): enough of it to be a list.
    if (!around || !high) { setSpan((s) => (s.from === 0 && s.to === 200 ? s : { from: 0, to: 200 })); return }
    const row = rem * remOf(el), gone = around.getBoundingClientRect().top - el.getBoundingClientRect().top
    // In steps, so that a small scroll draws nothing again.
    const from = Math.max(0, Math.floor((gone / row - over) / step) * step), to = Math.ceil(((gone + high) / row + over) / step) * step
    setSpan((s) => (s.from === from && s.to === to ? s : { from, to }))
  }, [box, rem, over, step])
  useLayoutEffect(look, [look, count])
  useEffect(() => {
    const el = box.current, around = el && scrollerOf(el)
    if (!el || !around) return
    around.addEventListener('scroll', look, { passive: true })
    const seen = new ResizeObserver(look)
    seen.observe(around)
    return () => { around.removeEventListener('scroll', look); seen.disconnect() }
  }, [box, look])
  return { from: Math.min(span.from, Math.max(0, count - 1)), to: Math.min(count, Math.max(span.to, 1)) }
}

/** The part of a text that was searched for, marked. */
export function Marked({ text, words }: { text: string; words?: string[] }) {
  const parts = useMemo(() => {
    const wanted = (words ?? []).filter(Boolean).map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
    return wanted.length ? text.split(new RegExp(`(${wanted.join('|')})`, 'giu')) : [text]
  }, [text, words])
  return <>{parts.map((p, i) => (i % 2 ? <mark key={i} className="rows__mark">{p}</mark> : p))}</>
}

/* ───────── the list ───────── */

export interface RowsProps<R extends TreeRow> {
  rows: R[]
  /** What it is a list of, for who hears it. */
  label: string
  chosen: Chosen
  /** More than one can be chosen. */
  several?: boolean
  /** The one that is open beside the list. */
  current?: string | null
  /** What stands in a row, after its arrow. */
  draw: (row: R) => ReactNode
  /** A press on a row, after it was chosen. */
  onPress?: (row: R, e: MouseEvent) => void
  /** Enter, or a double press. */
  onOpen: (row: R) => void
  onFold?: (row: R, open: boolean) => void
  /** Any other key, at a row (or at none). */
  onKey?: (e: KeyboardEvent, row: R | undefined) => void
  menu?: (row: R) => MenuEntry[]
  onDrag?: (e: DragEvent, row: R) => void
  /** Whether what is dragged can be let go on this row, and what happens then. */
  takes?: (e: DragEvent, row: R) => boolean
  onDrop?: (e: DragEvent, row: R) => void
  /** A press opens: then a double press is two of them, and opens nothing more. */
  quick?: boolean
  /** Rows without folders among them need no room for an arrow. */
  flat?: boolean
  className?: string
  /** The height of a row, in `rem`. */
  high?: number
  empty?: ReactNode
}

export function Rows<R extends TreeRow>({ rows, label, chosen, several, current, draw, onPress, onOpen, onFold, onKey, menu, onDrag, takes, onDrop, quick, flat, className, high = 1.875, empty }: RowsProps<R>) {
  const id = useId()
  const box = useRef<HTMLDivElement>(null)
  const { from, to } = useInView(box, rows.length, high)
  const place = useMemo(() => new Map(rows.map((r, i) => [r.key, i])), [rows])
  const at = chosen.at === null ? -1 : (place.get(chosen.at) ?? -1)
  const [over, setOver] = useState<string | null>(null)
  const [asked, setAsked] = useState<(MenuPlace & { key: string }) | null>(null)
  const typed = useRef({ text: '', when: 0 })
  const holds = useRef<{ key: string; timer: number } | null>(null)

  /** Brings a row into view without moving more than it must. */
  const reveal = useCallback((i: number, middle = false) => {
    const el = box.current, around = el && scrollerOf(el)
    if (!el || !around || i < 0) return
    const row = high * remOf(el), top = el.getBoundingClientRect().top - around.getBoundingClientRect().top + i * row
    if (top < 0) around.scrollTop += top - (middle ? around.clientHeight / 3 : 4)
    else if (top + row > around.clientHeight) around.scrollTop += top + row - around.clientHeight + (middle ? around.clientHeight / 3 : 4)
  }, [high])
  // What is open beside it is in view, also when it was opened from somewhere else.
  const shown = current ? (place.get(current) ?? -1) : -1
  const seen = useRef<string | null>(null)
  useEffect(() => { if (shown >= 0 && seen.current !== current) { seen.current = current ?? null; reveal(shown, true) } }, [shown, current, reveal])

  const move = (i: number, e: KeyboardEvent) => {
    const row = rows[Math.max(0, Math.min(rows.length - 1, i))]
    if (!row) return
    e.preventDefault()
    chosen.go(row.key, several ? e : { shiftKey: false, ctrlKey: false, metaKey: false }, false)
    reveal(place.get(row.key)!)
  }
  const askAt = (i: number) => {
    const el = box.current?.querySelector<HTMLElement>(`[data-row="${i}"]`), r = el?.getBoundingClientRect()
    if (r) setAsked({ x: r.left + 24, y: r.bottom, keyed: true, key: rows[i]!.key })
  }
  const keys = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.defaultPrevented || inField(e) || (e.target as Element).closest('button')) return
    const row = rows[at], plain = !e.ctrlKey && !e.metaKey && !e.altKey
    const page = Math.max(1, Math.floor((scrollerOf(e.currentTarget)?.clientHeight ?? 0) / (high * remOf(e.currentTarget))) - 1)
    if (e.altKey && e.key.startsWith('Arrow')) { onKey?.(e, row); return }
    if (e.key === 'ArrowDown') move(at < 0 ? 0 : at + 1, e)
    // Up from the first: to what stands above the list, where there is something.
    else if (e.key === 'ArrowUp') { if (at > 0) move(at - 1, e); else if (at < 0) move(0, e) }
    else if (e.key === 'Home') move(0, e)
    else if (e.key === 'End') move(rows.length - 1, e)
    else if (e.key === 'PageDown') move(at + page, e)
    else if (e.key === 'PageUp') move(at - page, e)
    else if (e.key === 'ArrowRight' && row && holdsOthers(row) && onFold && plain) { e.preventDefault(); if (!row.open) onFold(row, true); else if (rows[at + 1] && rows[at + 1]!.depth > row.depth) move(at + 1, e) }
    else if (e.key === 'ArrowLeft' && row && onFold && plain) {
      e.preventDefault()
      if (row.open) onFold(row, false)
      else { let up = at; while (up >= 0 && rows[up]!.depth >= row.depth) up--; if (up >= 0) move(up, e) }
    } else if (e.key === 'Enter' && row && plain) { e.preventDefault(); onOpen(row) }
    else if (e.key === ' ' && row && several && Date.now() - typed.current.when >= 700) { e.preventDefault(); chosen.go(row.key, { shiftKey: false, ctrlKey: true, metaKey: false }, true) }
    else if ((e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) && row && menu) { e.preventDefault(); askAt(at) }
    else if (e.key.length === 1 && plain && (e.key !== ' ' || Date.now() - typed.current.when < 700)) {
      e.preventDefault()
      // Letters typed one after another are the beginning of a name (a space too, between them); one letter again goes to the next that begins with it.
      const now = Date.now(), again = now - typed.current.when < 700
      const text = (again ? typed.current.text : '') + e.key.toLocaleLowerCase()
      typed.current = { text, when: now }
      const same = [...text].every((c) => c === text[0]), look = same ? text[0]! : text
      const start = same ? at + 1 : Math.max(0, at)
      const found = [...rows.slice(start), ...rows.slice(0, start)].find((r) => r.name.toLocaleLowerCase().startsWith(look))
      if (found) move(place.get(found.key)!, e)
    } else onKey?.(e, row)
  }

  const letGo = () => { if (holds.current) { window.clearTimeout(holds.current.timer); holds.current = null } }
  useEffect(() => letGo, [])
  const drag = (e: DragEvent, row: R) => {
    if (!takes?.(e, row)) { if (over) setOver(null); letGo(); return }
    e.preventDefault()
    e.stopPropagation()
    if (over !== row.key) setOver(row.key)
    // Held over a shut folder for a moment, it opens, so that a thing can be carried further in.
    if (row.folder && row.open === false && onFold && holds.current?.key !== row.key) {
      letGo()
      holds.current = { key: row.key, timer: window.setTimeout(() => onFold(row, true), 800) }
    }
  }
  const askedRow = asked && rows[place.get(asked.key) ?? -1]
  if (!rows.length) return <>{empty}</>
  return (
    <div ref={box} className={cx('rows', className)} role="tree" aria-label={label} aria-multiselectable={several || undefined} tabIndex={0} data-item="" data-flat={flat ? '' : undefined}
      aria-activedescendant={at >= from && at < to ? `${id}-${at}` : undefined} style={{ '--rows-high': `${high}rem` } as CSSProperties}
      onKeyDown={keys} onFocus={(e) => { if ((e.target as Element).matches('.rows__row')) box.current?.focus({ preventScroll: true }); else if (e.target === e.currentTarget && chosen.at === null) chosen.go(rows[Math.max(0, shown)]!.key, { shiftKey: false, ctrlKey: true, metaKey: false }, false) }}
      onDragLeave={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) { setOver(null); letGo() } }} onDragEnd={() => { setOver(null); letGo() }}>
      {from > 0 && <div style={{ height: `calc(var(--rows-high) * ${from})` }} />}
      {rows.slice(from, to).map((row, n) => {
        const i = from + n, on = chosen.keys.has(row.key)
        // The one that is open can be asked for by F6, and hands the keyboard on to the list.
        return (
          <div key={row.key} id={`${id}-${i}`} data-row={i} data-name={row.name} className="rows__row" role="treeitem" aria-label={row.name} aria-level={row.depth + 1} aria-setsize={rows.length} aria-posinset={i + 1}
            aria-expanded={onFold ? row.open : undefined} aria-selected={on} aria-current={row.key === current ? 'true' : undefined} tabIndex={row.key === current ? -1 : undefined} data-at={i === at ? '' : undefined} data-over={over === row.key ? '' : undefined}
            style={{ '--rows-depth': row.depth } as CSSProperties} draggable={onDrag ? true : undefined}
            onDragStart={onDrag && ((e) => { if (!on) chosen.only(row.key); onDrag(e, row) })}
            onDragEnter={takes && ((e) => drag(e, row))} onDragOver={takes && ((e) => drag(e, row))}
            onDrop={onDrop && ((e) => { if (!takes?.(e, row)) return; e.preventDefault(); e.stopPropagation(); setOver(null); letGo(); onDrop(e, row) })}
            onClick={(e) => { if (inField(e)) return; chosen.go(row.key, several ? e : { shiftKey: false, ctrlKey: false, metaKey: false }, true); onPress?.(row, e) }}
            onDoubleClick={(e) => { if (!quick && !inField(e) && !e.ctrlKey && !e.metaKey && !e.shiftKey) onOpen(row) }}
            onContextMenu={menu && ((e) => { if (inField(e)) return; e.preventDefault(); if (!on) chosen.only(row.key); setAsked({ x: e.clientX, y: e.clientY, key: row.key }) })}>
            {!flat && (holdsOthers(row) && onFold
              ? <span className="rows__arrow" aria-hidden="true" onClick={(e) => { e.stopPropagation(); onFold(row, !row.open) }} onDoubleClick={(e) => e.stopPropagation()}><Icon icon={ChevronRight} size="sm" /></span>
              : <span className="rows__arrow" aria-hidden="true" />)}
            {draw(row)}
            {menu && (
              <span className="rows__more">
                <Button variant="ghost" size="sm" iconOnly tabIndex={-1} aria-label={`More for ${row.name}`} data-popup-open={asked?.key === row.key ? '' : undefined}
                  onClick={(e) => { e.stopPropagation(); if (!on) chosen.only(row.key); const r = e.currentTarget.getBoundingClientRect(); setAsked({ x: r.left, y: r.bottom, keyed: byKey(e), key: row.key }) }} onDoubleClick={(e) => e.stopPropagation()}><Icon icon={Ellipsis} size="sm" /></Button>
              </span>
            )}
          </div>
        )
      })}
      {to < rows.length && <div style={{ height: `calc(var(--rows-high) * ${rows.length - to})` }} />}
      {menu && <MenuAt at={asked && askedRow ? asked : null} items={askedRow ? menu(askedRow) : []} onClose={() => { setAsked(null); box.current?.focus({ preventScroll: true }) }} />}
    </div>
  )
}
