/* What stands in a list, the same in every screen: places of an app (its tabs, at the left), things (a chat, a session, a
   model), what they are grouped under, and the box that searches them. Look: brand/css/components/list.css. */
import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode, type RefObject } from 'react'
import { Link } from 'react-router'
import type { LucideIcon } from 'lucide-react'
import { ChevronDown, Ellipsis, ListFilter, Search, User, X } from 'lucide-react'
import { setSetting, useSetting } from '@/data/settings'
import { Button, ContextMenu, cx, Icon, Menu, type MenuEntry, Tip } from '@/ui'
import { useKeysHere } from '@/ui/keys'
import { useScreen } from '@/ui/screen'

/* ───────── the keyboard ───────── */

const ITEM = '[data-item]'
/** The arrows go through a list, Home and End to its ends; a letter to the next thing that begins with it. */
function throughList(e: KeyboardEvent<HTMLElement>) {
  if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey) return
  const at = (e.target as Element).closest<HTMLElement>(ITEM)
  if (!at) return
  const all = [...e.currentTarget.querySelectorAll<HTMLElement>(ITEM)].filter((i) => i.getClientRects().length || !i.offsetParent)
  const here = all.indexOf(at)
  let to = -1
  if (e.key === 'ArrowDown') to = Math.min(all.length - 1, here + 1)
  else if (e.key === 'ArrowUp') to = here - 1
  else if (e.key === 'Home') to = 0
  else if (e.key === 'End') to = all.length - 1
  else if (e.key.length === 1 && e.key !== ' ') {
    const letter = e.key.toLocaleLowerCase()
    const after = [...all.slice(here + 1), ...all.slice(0, here)]
    to = all.indexOf(after.find((i) => (i.dataset.item || i.textContent || '').trim().toLocaleLowerCase().startsWith(letter))!)
    if (to < 0) return
  } else return
  e.preventDefault()
  // Up from the first: back to the search box it is under.
  if (to < 0) { e.currentTarget.closest('.scr__col')?.querySelector<HTMLElement>('.d-find input')?.focus(); return }
  all[to]?.focus()
  all[to]?.scrollIntoView?.({ block: 'nearest' })
}

/** A list the arrows go through. `label` says what it is a list of. */
export function List({ children, label, className }: { children: ReactNode; label?: string; className?: string }) {
  return <div className={cx('d-items', className)} role={label ? 'group' : undefined} aria-label={label} onKeyDown={throughList}>{children}</div>
}

/* ───────── a place of the app: its tabs ───────── */

/** `opens`: in a narrow window, pressing it shows the page instead of the list; false for one that only changes the list. */
export function Place({ icon, name, to, onSelect, current, count, tone, sub, menu, opens = true, end }: {
  icon: LucideIcon | ReactNode
  name: string
  to?: string
  onSelect?: () => void
  current?: boolean
  count?: ReactNode
  tone?: 'accent' | 'caution' | 'danger'
  /** Under the one before it. */
  sub?: boolean
  menu?: MenuEntry[]
  opens?: boolean
  end?: ReactNode
}) {
  const { showList } = useScreen()
  const inside = <>
    <span className="d-place__icon">{isIcon(icon) ? <Icon icon={icon} /> : icon}</span>
    <span className="d-place__name">{name}</span>
    {end}
    {count !== undefined && count !== null && count !== 0 && <span className="d-count" data-tone={tone}>{count}</span>}
  </>
  const how = { className: 'd-place', 'data-item': name, 'data-sub': sub ? '' : undefined, 'aria-current': current ? ('page' as const) : undefined, title: name, onClick: () => { onSelect?.(); if (opens) showList(false) } }
  const it = to !== undefined ? <Link to={to} {...how}>{inside}</Link> : <button type="button" {...how}>{inside}</button>
  return menu ? <ContextMenu items={menu}>{it}</ContextMenu> : it
}
const isIcon = (i: LucideIcon | ReactNode): i is LucideIcon => typeof i === 'function' || (typeof i === 'object' && i !== null && 'render' in i)

/* ───────── a thing ───────── */

/** One thing in a list: what it is, a line about it, when. What can be done with it is behind "…", which comes when the
    pointer or the keyboard is on it, and behind a right click.
    `onSelect` is given the press: one it calls `preventDefault` on opened nothing, and a narrow window stays at its list.
    `onChoose`, where several can be chosen at once: a press with Ctrl, Space, or the box in the place of its picture chooses
    this one or leaves it out; with Shift (`far`), all from the last one to this. A plain press still opens it. */
export function Row({ lead, title, sub, end, badge, to, onSelect, onChoose, chosen, current, strong, quiet, menu, menuLabel, opens = true, name, id, children, onDoubleClick, onAuxClick }: {
  lead?: ReactNode
  title: ReactNode
  sub?: ReactNode
  /** When, how much: at the right. */
  end?: ReactNode
  badge?: ReactNode
  to?: string
  onSelect?: (e: MouseEvent<HTMLElement>) => void
  onChoose?: (far: boolean) => void
  chosen?: boolean
  current?: boolean
  /** Not read yet. */
  strong?: boolean
  /** Muted, off, or gone. */
  quiet?: boolean
  menu?: MenuEntry[]
  menuLabel?: string
  opens?: boolean
  /** Its name in letters, where `title` is more than letters. */
  name?: string
  /** Its `data-id`, for a list that looks for the row of a thing. */
  id?: string
  children?: ReactNode
  onDoubleClick?: () => void
  /** The middle button. */
  onAuxClick?: (e: MouseEvent<HTMLElement>) => void
}) {
  const { showList } = useScreen()
  const word = name ?? (typeof title === 'string' ? title : undefined)
  const two = sub !== undefined && sub !== null && sub !== ''
  // The one that is open is in view: a new one may stand far down.
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => { if (current) box.current?.scrollIntoView?.({ block: 'nearest' }) }, [current])
  const inside = <>
    {lead !== undefined && <span className="d-row__lead">{lead}</span>}
    <span className="d-row__text">
      {two
        // Two lines: when stands after the name, what is with it after what is under the name, and each has the whole width.
        ? <><span className="d-row__line"><span className="d-row__title" dir="auto">{title}</span>{end !== undefined && <span className="d-row__meta">{end}</span>}</span>
            <span className="d-row__line"><span className="d-row__sub" dir="auto">{sub}</span>{badge}</span></>
        : <span className="d-row__title" dir="auto">{title}</span>}
      {children}
    </span>
    {!two && (end !== undefined || badge) && <span className="d-row__end">{end !== undefined && <span className="d-row__meta">{end}</span>}{badge}</span>}
  </>
  const press = (e: MouseEvent<HTMLElement>) => {
    if (onChoose && (e.shiftKey || e.ctrlKey || e.metaKey)) { e.preventDefault(); onChoose(e.shiftKey); return }
    onSelect?.(e)
    // A link pressed with one of these opens in another tab, and nothing here.
    if (opens && !e.defaultPrevented && !(to !== undefined && (e.shiftKey || e.ctrlKey || e.metaKey))) showList(false)
  }
  const how = {
    className: 'd-row', 'data-item': word ?? '', 'aria-current': current ? ('true' as const) : undefined, onClick: press, onDoubleClick, onAuxClick,
    onKeyDown: onChoose && ((e: KeyboardEvent) => { if (e.key === ' ' && !e.ctrlKey && !e.altKey) { e.preventDefault(); onChoose(e.shiftKey) } }),
  }
  const row = (
    <div ref={box} className="d-item" data-id={id} data-chosen={chosen ? '' : undefined} data-strong={strong ? '' : undefined} data-quiet={quiet ? '' : undefined} data-acts={menu?.length ? '' : undefined}>
      {to !== undefined ? <Link to={to} {...how}>{inside}</Link> : <button type="button" {...how}>{inside}</button>}
      {onChoose && <input type="checkbox" className="d-checkbox d-item__pick" tabIndex={-1} aria-label={`Choose ${word ?? 'this'}${typeof sub === 'string' ? `, ${sub}` : ''}`} checked={Boolean(chosen)} onChange={() => {}} onClick={(e) => onChoose(e.shiftKey)} />}
      {menu && menu.length > 0 && (
        <span className="d-item__more">
          <Menu align="end" items={menu} trigger={<Button variant="ghost" size="sm" iconOnly aria-label={menuLabel ?? `More for ${word ?? 'this'}`}><Icon icon={Ellipsis} size="sm" /></Button>} />
        </span>
      )}
    </div>
  )
  return menu && menu.length > 0 ? <ContextMenu items={menu}>{row}</ContextMenu> : row
}

/** What the things under it have in common. With `fold` it opens and shuts, and stays so; with `open` and `onToggle` somebody
    else keeps whether it is open. */
export function Group({ label, end, fold, open, onToggle, menu, children }: { label: string; end?: ReactNode; fold?: string; open?: boolean; onToggle?: () => void; menu?: MenuEntry[]; children?: ReactNode }) {
  const kept = useSetting<boolean>(fold ? `ui.shut.${fold}` : 'ui.shut.', false) && Boolean(fold)
  const shut = onToggle ? !open : kept
  const toggle = onToggle ?? (() => setSetting(`ui.shut.${fold}`, shut ? undefined : true))
  const head = (
    <div className="d-group" data-acts={menu?.length ? '' : undefined}>
      {fold || onToggle ? (
        <button type="button" className="d-group__fold" data-item={label} aria-expanded={!shut} onClick={toggle}>
          <Icon icon={ChevronDown} size="sm" /><span>{label}</span>
        </button>
      ) : <span className="d-group__name">{label}</span>}
      {end !== undefined && <span className="d-group__end">{end}</span>}
      {menu && menu.length > 0 && <span className="d-group__more"><Menu align="end" items={menu} trigger={<Button variant="ghost" size="sm" iconOnly aria-label={`More for ${label}`}><Icon icon={Ellipsis} size="sm" /></Button>} /></span>}
    </div>
  )
  return (
    <>
      {menu && menu.length > 0 ? <ContextMenu items={menu}>{head}</ContextMenu> : head}
      {!shut && children}
    </>
  )
}

/** A long list, drawn as far as it has been scrolled: the first `first`, then as many again each time its end comes near.
    `open`: whether this one is open. It is drawn wherever it stands, so that its row can come into view. */
export function Some<T>({ of, first = 100, open, children }: { of: readonly T[]; first?: number; open?: (item: T) => boolean; children: (item: T, i: number) => ReactNode }) {
  const [n, setN] = useState(first)
  const end = useRef<HTMLSpanElement>(null)
  const at = open && of.length > n ? of.findIndex(open) : -1
  if (at >= n) setN(at + first)
  const more = of.length > n
  useEffect(() => {
    if (!more || !end.current || typeof IntersectionObserver === 'undefined') return
    const seen = new IntersectionObserver((all) => { if (all.some((e) => e.isIntersecting)) setN((was) => was + first) }, { root: end.current.closest('.scr__scroll'), rootMargin: '600px' })
    seen.observe(end.current)
    return () => seen.disconnect()
  }, [more, n, first])
  return <>{of.slice(0, n).map(children)}{more && <span ref={end} className="d-items__more" aria-hidden="true" />}</>
}

/* ───────── the search box ───────── */

export interface Filter { id: string; label: string; icon?: LucideIcon; on: boolean; toggle: () => void }

/** The one search box of a list. Ctrl+F comes to it from anywhere in its window, Escape empties it, the arrow down goes into
    the list. Filters are behind one button, which says how many are on. */
export function Find({ value, onChange, label, placeholder, filters, onClear, onEnter, main = true, box, busy }: {
  value: string
  onChange: (text: string) => void
  /** What it searches: "Search sessions". */
  label: string
  placeholder?: string
  filters?: (Filter | { heading: string })[]
  onClear?: () => void
  onEnter?: () => void
  /** The one Ctrl+F comes to. */
  main?: boolean
  box?: RefObject<HTMLInputElement | null>
  busy?: boolean
}) {
  const own = useRef<HTMLInputElement>(null)
  const input = box ?? own
  const root = useRef<HTMLSpanElement>(null)
  const { showList, size, hasList } = useScreen()
  const [wanted, setWanted] = useState(false)
  useKeysHere(root, main, (e) => {
    if (!(e.ctrlKey || e.metaKey) || e.shiftKey || e.altKey || e.key.toLowerCase() !== 'f') return
    e.preventDefault()
    if (size === 'narrow' && hasList) showList(true)
    setWanted(true)
  })
  // Once the list is back on the screen, if it was not.
  useEffect(() => { if (wanted) { setWanted(false); input.current?.focus(); input.current?.select() } }, [wanted, input])
  const some = filters?.filter((f): f is Filter => 'on' in f && f.on).length ?? 0
  const press = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.nativeEvent.isComposing) return
    if (e.key === 'Escape' && value) { e.preventDefault(); e.stopPropagation(); onChange('') }
    else if (e.key === 'Enter') onEnter?.()
    else if (e.key === 'ArrowDown') {
      const first = root.current?.closest('.scr__col')?.querySelector<HTMLElement>(ITEM)
      if (first) { e.preventDefault(); first.focus() }
    }
  }
  return (
    <span ref={root} className="d-find" role="search" data-busy={busy ? '' : undefined}>
      <Icon icon={Search} size="sm" />
      <input ref={input} type="search" aria-label={label} placeholder={placeholder ?? label} value={value} onChange={(e) => onChange(e.target.value)} onKeyDown={press} spellCheck={false} autoComplete="off" />
      {value && <Button variant="ghost" size="sm" iconOnly aria-label="Empty the search box" onClick={() => { onChange(''); input.current?.focus() }}><Icon icon={X} size="sm" /></Button>}
      {filters && filters.length > 0 && (
        <Menu
          align="end"
          trigger={<Button variant="ghost" size="sm" iconOnly pressed={some > 0} aria-label={some ? `Filters: ${some} on` : 'Filters'}><Icon icon={ListFilter} size="sm" />{some > 0 && <span className="d-find__some" aria-hidden="true">{some}</span>}</Button>}
          items={[
            ...filters.map((f): MenuEntry => ('heading' in f ? { kind: 'label', label: f.heading } : { label: f.label, lead: f.icon ? <Icon icon={f.icon} /> : undefined, checked: f.on, onSelect: f.toggle, stays: true })),
            ...(some > 0 && onClear ? [{ kind: 'sep' } as MenuEntry, { label: 'Show everything', onSelect: onClear } as MenuEntry] : []),
          ]}
        />
      )}
    </span>
  )
}

/* ───────── a face, a number not read ───────── */

/** The colour of a name or an id, as a place on the wheel: always the same one, spread evenly over all there are, and far
    apart for those that are all but alike (ids that count up). */
export function hueOf(of: string): number {
  let n = 0x811c9dc5
  for (let i = 0; i < of.length; i++) n = Math.imul(n ^ of.charCodeAt(i), 0x01000193)
  n = Math.imul(n ^ (n >>> 15), 0x2c1b3c6d)
  return ((n ^ (n >>> 13)) >>> 0) % 360
}

/** Who it is: their picture, or their letters on a colour that is always theirs. */
export function Face({ name, picture, icon, size = 'md', seed }: { name: string; picture?: string | null; icon?: LucideIcon; size?: 'sm' | 'md' | 'lg' | 'xl'; seed?: string }) {
  const [bad, setBad] = useState<string | null>(null)
  const words = name.trim().split(/\s+/).filter((w) => /[\p{L}\p{N}]/u.test(w))
  const first = (w?: string) => (w ? ([...w].find((c) => /[\p{L}\p{N}]/u.test(c)) ?? '') : '')
  const letters = words.length > 1 ? first(words[0]) + first(words[words.length - 1]) : [...(words[0] ?? '')].slice(0, 2).join('')
  return (
    <span className="d-face" data-size={size} style={{ '--_hue': hueOf(seed ?? name) } as React.CSSProperties} aria-hidden="true">
      {picture && picture !== bad ? <img src={picture} alt="" loading="lazy" draggable={false} onError={() => setBad(picture)} /> : icon || !letters ? <Icon icon={icon ?? User} /> : letters.toLocaleUpperCase()}
    </span>
  )
}

export function Unread({ n, muted, label }: { n: number; muted?: boolean; label?: string }) {
  if (n <= 0) return null
  return <span className="d-unread" data-muted={muted ? '' : undefined} aria-label={label ?? `${n} not read`}>{n > 999 ? '999+' : n}</span>
}

/* ───────── more about something, at the right ───────── */

/** A part of the details: a heading that opens and shuts it, kept for each. */
export function Fold({ id, title, end, icon, children, shut: first = false }: { id: string; title: string; end?: ReactNode; icon?: LucideIcon; children: ReactNode; shut?: boolean }) {
  const shut = useSetting<boolean>(`ui.shut.${id}`, first)
  return (
    <section className="d-fold" data-shut={shut ? '' : undefined}>
      <h3 className="d-fold__head">
        <button type="button" aria-expanded={!shut} onClick={() => setSetting(`ui.shut.${id}`, !shut === first ? undefined : !shut)}>
          <Icon icon={ChevronDown} size="sm" />{icon && <Icon icon={icon} />}<span>{title}</span>
        </button>
        {end !== undefined && <span className="d-fold__end">{end}</span>}
      </h3>
      {!shut && <div className="d-fold__in">{children}</div>}
    </section>
  )
}

/** Name and value on one line, the value at the right. One too long for its line ends in "…", and is whole under the pointer. */
export function Fact({ name, children, title }: { name: ReactNode; children: ReactNode; title?: string }) {
  const whole = title ?? (typeof children === 'string' || typeof children === 'number' ? String(children) : undefined)
  const value = <dd>{children}</dd>
  return <div className="d-fact"><dt>{name}</dt>{whole && whole.length > 18 ? <Tip label={whole} side="left">{value}</Tip> : value}</div>
}
export const FactList = ({ children }: { children: ReactNode }) => <dl className="d-factlist">{children}</dl>
