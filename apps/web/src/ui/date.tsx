/* A day and a time to choose, the same in every browser and language: the day before the month, 24 hours, Monday first. They
   are typed, or the day is picked from a small month. Look: brand/css/components/date.css. */
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react'
import { Popover } from '@base-ui/react/popover'
import { CalendarDays, ChevronLeft, ChevronRight, ChevronsLeft, ChevronsRight } from 'lucide-react'
import { Button, Icon, useLayer } from '@/ui'
import { clock, daysAgo, dayOf, fullDay, month, weekday } from '@/ui/format'

const MONTHS = ['january', 'february', 'march', 'april', 'may', 'june', 'july', 'august', 'september', 'october', 'november', 'december']
/** The start of a day as it is typed: "26 Dec 2026", "26.12.2026", "26/12", "2026-12-26". `null` where it is none. */
export function dayFrom(text: string, now = Date.now()): number | null {
  const iso = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(text.trim())
  const said = iso ? [iso[3]!, iso[2]!, iso[1]!] : /^(\d{1,2})[\s./-]*(\p{L}{3,}|(?<=\D)\d{1,2})[\s.,/-]*(\d{4}|\d{2})?$/u.exec(text.trim())?.slice(1)
  if (!said) return null
  const [d, m, y] = said as [string, string, string | undefined], here = new Date(now).getFullYear()
  const at = /\d/.test(m) ? Number(m) - 1 : MONTHS.findIndex((name) => name.startsWith(m.toLowerCase()))
  // Of two figures: of this century, but for those that lie far ahead.
  const year = !y ? here : y.length === 4 ? Number(y) : 2000 + Number(y) - (2000 + Number(y) > here + 20 ? 100 : 0)
  const day = new Date(year, at, Number(d))
  return day.getMonth() === at && day.getDate() === Number(d) ? day.getTime() : null
}
/** A time as it is typed, "09:30" for "9:30", "9.30" and "930"; "09:00" for "9". Empty where it is none. */
export function timeFrom(text: string): string {
  const [, h, m = '00'] = /^(\d{1,2})[:.h]?(\d{2})?$/.exec(text.trim()) ?? []
  return h && Number(h) < 24 && Number(m) < 60 ? `${h.padStart(2, '0')}:${m}` : ''
}

const startOf = (at: number) => new Date(at).setHours(0, 0, 0, 0)
/** The start of the day so many days on. */
const later = (at: number, days: number) => { const d = new Date(at); return new Date(d.getFullYear(), d.getMonth(), d.getDate() + days).getTime() }
/** The same day of another month, or that month's last. */
const monthsLater = (at: number, months: number) => {
  const d = new Date(at), last = new Date(d.getFullYear(), d.getMonth() + months + 1, 0)
  return new Date(last.getFullYear(), last.getMonth(), Math.min(d.getDate(), last.getDate())).getTime()
}
const withTime = (day: number, time: string) => { const [h, m] = time.split(':').map(Number); return new Date(day).setHours(h!, m!, 0, 0) }

interface Box { id?: string; label?: string; disabled?: boolean; autoFocus?: boolean; /** In place of the usual look of a box. */ className?: string }

/** A box whose words mean something. While they are typed they stay as they are; once it is left they are written our way, and
    what means nothing stays there, marked. `value`: what it stands for, empty for nothing. */
function Typed({ value, onType, onStep, hint, label, className = 'd-input', ...box }: Box & { value: string; onType: (text: string) => void; onStep?: (way: 1 | -1, caret: number) => void; hint: string }) {
  const [typed, setTyped] = useState<string | null>(null)
  const [left, setLeft] = useState(true)
  const el = useRef<HTMLInputElement>(null), caret = useRef<number | null>(null)
  // Changed from elsewhere, by a day picked in the month or a button beside it.
  useEffect(() => { if (el.current !== el.current?.ownerDocument.activeElement) setTyped(null) }, [value])
  useLayoutEffect(() => { if (caret.current !== null) el.current?.setSelectionRange(caret.current, caret.current); caret.current = null })
  return (
    <input ref={el} {...box} className={className} aria-label={label} placeholder={hint} autoComplete="off" spellCheck={false} value={typed ?? value}
      aria-invalid={(left && !value && Boolean(typed?.trim())) || undefined}
      onChange={(e) => { setTyped(e.target.value); setLeft(false); onType(e.target.value) }}
      onBlur={() => { setLeft(true); if (value) setTyped(null) }}
      onKeyDown={onStep && ((e) => {
        if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown' || !value) return
        e.preventDefault()
        caret.current = e.currentTarget.selectionStart ?? 0
        setTyped(null)
        onStep(e.key === 'ArrowUp' ? 1 : -1, caret.current)
      })} />
  )
}

/** A time of the day, "09:30", by 24 hours. The arrows change it: by an hour, or by five minutes after the colon. */
export function TimeField({ value, onChange, label = 'Time', ...box }: Box & { value: string; onChange: (time: string) => void }) {
  return <Typed {...box} label={label} value={value} hint="09:30" onType={(text) => onChange(timeFrom(text))}
    onStep={(way, caret) => { const [h, m] = value.split(':').map(Number), to = (h! * 60 + m! + way * (caret < 3 ? 60 : 5) + 1440) % 1440; onChange(`${String(Math.floor(to / 60)).padStart(2, '0')}:${String(to % 60).padStart(2, '0')}`) }} />
}

/** A day, or with `time` a day and a time, as a moment; `null` while what is typed is none. `min` and `max` hold for the days
    of the month: what is typed is the caller's to judge. */
export function DateField({ at, onChange, time = false, min = -Infinity, max = Infinity, id, label, className, disabled, autoFocus }: Box & { at: number | null; onChange: (at: number | null) => void; time?: boolean; min?: number; max?: number }) {
  const layer = useLayer()
  const [open, setOpen] = useState(false)
  // While one of the two is no day or no time, the other is kept.
  const [parts, setParts] = useState<{ day: number | null; time: string }>({ day: null, time: '09:00' })
  const now = at === null || Number.isNaN(at) ? parts : { day: startOf(at), time: clock(at) }
  const tell = (next: Partial<typeof parts>) => {
    const p = { ...now, ...next }
    setParts(p)
    onChange(p.day === null || !p.time ? null : time ? withTime(p.day, p.time) : p.day)
  }
  const pick = (to: number) => { setOpen(false); setParts({ day: startOf(to), time: clock(to) }); onChange(to) }
  const from = Number.isFinite(min) ? startOf(min) : min
  const popup = useRef<HTMLDivElement>(null), field = useRef<HTMLSpanElement>(null)
  const quick = (time ? [{ label: 'Now', at: new Date().setSeconds(0, 0) }, { label: 'Tomorrow morning', at: withTime(later(Date.now(), 1), '09:00') }] : [{ label: 'Today', at: startOf(Date.now()) }])
    .filter((q) => q.at >= (time ? min : from) && q.at <= max)
  return (
    <span ref={field} className="d-date" role={time ? 'group' : undefined} aria-label={time ? label ?? 'Day and time' : undefined}>
      <span className="d-input-wrap d-date__day">
        <Typed id={id} disabled={disabled} autoFocus={autoFocus} className={className} label={id && !label ? undefined : time ? 'Day' : label ?? 'Day'} value={now.day === null ? '' : fullDay(now.day)} hint={fullDay(Date.now())} onType={(text) => tell({ day: dayFrom(text) })} />
        <Popover.Root open={open} onOpenChange={setOpen}>
          <Popover.Trigger disabled={disabled} render={<Button size="sm" variant="ghost" iconOnly aria-label={`Choose the day${now.day === null ? '' : `, now ${dayOf(now.day)}`}`} />}><Icon icon={CalendarDays} size="sm" /></Popover.Trigger>
          <Popover.Portal container={layer}>
            <Popover.Positioner anchor={field} align="start" sideOffset={6} className="app-layer">
              <Popover.Popup ref={popup} className="d-menu app-pop d-month" aria-label="Choose the day" initialFocus={() => popup.current?.querySelector<HTMLElement>('td > [tabindex="0"]')}>
                <Month day={now.day} min={from} max={max} onPick={(day) => (time ? pick(withTime(day, now.time || '09:00')) : pick(day))} />
                {quick.length > 0 && <div className="d-month__quick">{quick.map((q) => <Button key={q.label} size="sm" variant="ghost" onClick={() => pick(q.at)}>{q.label}</Button>)}</div>}
              </Popover.Popup>
            </Popover.Positioner>
          </Popover.Portal>
        </Popover.Root>
      </span>
      {time && <span className="d-date__time"><TimeField disabled={disabled} className={className} value={now.time} onChange={(t) => tell({ time: t })} /></span>}
    </span>
  )
}

/** One month to pick a day from. Its keys are those of the ARIA date picker: the arrows by a day and a week, Home and End
    within the week, Page Up and Page Down by a month, with Shift by a year. */
function Month({ day, min, max, onPick }: { day: number | null; min: number; max: number; onPick: (day: number) => void }) {
  const today = startOf(Date.now())
  // The day that has the keyboard, or would have it: its month is the one shown.
  const [on, setOn] = useState(day ?? startOf(Math.min(Math.max(today, min), max)))
  const table = useRef<HTMLTableElement>(null), moved = useRef(false)
  useEffect(() => { if (moved.current) table.current?.querySelector<HTMLElement>('[tabindex="0"]')?.focus(); moved.current = false }, [on])
  const first = new Date(new Date(on).setDate(1)), shown = first.getMonth()
  const start = later(first.getTime(), -((first.getDay() + 6) % 7))
  const keys = (e: KeyboardEvent) => {
    const inWeek = (new Date(on).getDay() + 6) % 7
    const to = e.key === 'ArrowLeft' ? later(on, -1) : e.key === 'ArrowRight' ? later(on, 1) : e.key === 'ArrowUp' ? later(on, -7) : e.key === 'ArrowDown' ? later(on, 7)
      : e.key === 'Home' ? later(on, -inWeek) : e.key === 'End' ? later(on, 6 - inWeek)
      : e.key === 'PageUp' ? monthsLater(on, e.shiftKey ? -12 : -1) : e.key === 'PageDown' ? monthsLater(on, e.shiftKey ? 12 : 1) : null
    if (to === null) return
    e.preventDefault()
    moved.current = to !== on
    setOn(to)
  }
  const go = (label: string, months: number, icon: typeof ChevronLeft) => <Button size="sm" variant="ghost" iconOnly aria-label={label} onClick={() => setOn(monthsLater(on, months))}><Icon icon={icon} size="sm" /></Button>
  return (
    <>
      <div className="d-month__head">
        {go('The year before', -12, ChevronsLeft)}{go('The month before', -1, ChevronLeft)}
        <span className="d-month__name" aria-live="polite">{month(on)}</span>
        {go('The month after', 1, ChevronRight)}{go('The year after', 12, ChevronsRight)}
      </div>
      <table ref={table} role="grid" aria-label={month(on)} onKeyDown={keys}>
        <thead><tr>{Array.from({ length: 7 }, (_, i) => <th key={i} scope="col">{weekday(later(start, i))}</th>)}</tr></thead>
        <tbody>
          {Array.from({ length: 6 }, (_, week) => (
            <tr key={week}>
              {Array.from({ length: 7 }, (_, i) => {
                const d = later(start, week * 7 + i), out = d < min || d > max
                return (
                  <td key={i} role="gridcell" aria-selected={d === day}>
                    <button type="button" tabIndex={d === on ? 0 : -1} data-beside={new Date(d).getMonth() === shown ? undefined : ''} aria-current={d === today ? 'date' : undefined} aria-disabled={out || undefined}
                      aria-label={`${dayOf(d)}${Math.abs(daysAgo(d)) < 2 ? `, ${fullDay(d)}` : ''}${d === day ? ', chosen' : ''}`} onClick={() => { if (!out) onPick(d) }}>{new Date(d).getDate()}</button>
                  </td>
                )
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </>
  )
}
