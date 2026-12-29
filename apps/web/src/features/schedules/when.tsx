/* When a schedule runs, set by hand: every day or on some days of the week, once or several times a day; every month; every so
   often; or once. */
import { useState, type InputHTMLAttributes } from 'react'
import { Plus, X } from 'lucide-react'
import type { MonthDay, When } from '@/data/schedules'
import { Button, Icon, Segmented, Select } from '@/ui'
import { DateField, TimeField } from '@/ui/date'
import { DAYS, wrongIn } from './words'

/** A field that counts once what is in it makes sense. It stays as it is typed until the keyboard leaves it. */
export function Typed({ value, read, onChange, ...rest }: { value: string; read: (typed: string) => string | null; onChange: (value: string) => void } & Omit<InputHTMLAttributes<HTMLInputElement>, 'value' | 'onChange'>) {
  const [typed, setTyped] = useState<string | null>(null)
  return (
    <input className="d-input" spellCheck={false} autoComplete="off" {...rest} value={typed ?? value} aria-invalid={typed !== null && read(typed) === null ? true : undefined} onBlur={() => setTyped(null)}
      onChange={(e) => { setTyped(e.target.value); const now = read(e.target.value); if (now !== null) onChange(now) }} />
  )
}
/** A whole number from 1 on, for `Typed`. */
export const whole = (typed: string) => (/^\d{1,5}$/.test(typed.trim()) && Number(typed) > 0 ? String(Number(typed)) : null)
const dayNumber = (typed: string) => (Number(typed) <= 31 ? whole(typed) : null)

/** The start of the hour after the next one: a moment to come, to begin with. */
export const soon = () => Math.ceil(Date.now() / 3_600_000 + 1) * 3_600_000
/** The most times a day, as the core has it. */
const MOST_TIMES = 12

type Mode = 'daily' | 'weekly' | 'monthly' | 'every' | 'once'
const modeOf = (when: When): Mode => (when.kind === 'times' ? (when.days.length ? 'weekly' : 'daily') : when.kind)
const PLACES: { value: string; label: string }[] = [
  { value: 'day', label: 'the day' }, { value: 'last', label: 'the last day' }, { value: '1', label: 'the first' }, { value: '2', label: 'the second' }, { value: '3', label: 'the third' }, { value: '4', label: 'the fourth' }, { value: '-1', label: 'the last' },
]

export function WhenEditor({ value, onChange }: { value: When; onChange: (when: When) => void }) {
  // What is set for one way of saying when is there again when the person comes back to it.
  const [mode, setMode] = useState(modeOf(value))
  const [times, setTimes] = useState<string[]>(value.kind === 'times' ? value.at : ['at' in value ? value.at : '08:00'])
  const [days, setDays] = useState<number[]>('days' in value && value.days.length ? value.days : [1, 2, 3, 4, 5])
  const [on, setOn] = useState<MonthDay>(value.kind === 'monthly' ? value.on : { kind: 'day', day: 1 })
  const [unit, setUnit] = useState<'minutes' | 'hours'>(value.kind === 'every' && value.minutes % 60 !== 0 ? 'minutes' : 'hours')
  const minutes = value.kind === 'every' ? value.minutes : unit === 'hours' ? 60 : 30

  /** Says the rule as it is with this part of it changed. */
  const tell = (now: { mode?: Mode; times?: string[]; days?: number[]; on?: MonthDay }) => {
    const m = now.mode ?? mode, all = now.times ?? times, some = now.days ?? days, day = now.on ?? on, at = all[0]!
    setMode(m); setTimes(all); setDays(some); setOn(day)
    onChange(m === 'every' ? { kind: 'every', minutes } : m === 'once' ? { kind: 'once', at_ms: soon() } : m === 'monthly' ? { kind: 'monthly', on: day, at }
      // No day at all is not every day: it is still to be chosen.
      : all.length > 1 && (m === 'daily' || some.length) ? { kind: 'times', at: all, days: m === 'weekly' ? some : [] }
      : m === 'weekly' ? { kind: 'weekly', days: some, at } : { kind: 'daily', at })
  }
  const wrong = wrongIn(value)
  const several = mode === 'daily' || mode === 'weekly'
  return (
    <div className="sch-when">
      <Segmented small label="How often" value={mode} onChange={(to) => { if (to !== mode) tell({ mode: to }) }}
        options={[{ value: 'daily', label: 'Every day' }, { value: 'weekly', label: 'Some days' }, { value: 'monthly', label: 'Every month' }, { value: 'every', label: 'Every so often' }, { value: 'once', label: 'Once' }]} />
      {mode === 'every' && (
        <div className="sch-when__row">
          <span>Every</span>
          <Typed className="d-input sch-when__number" inputMode="numeric" aria-label="How many" value={String(unit === 'hours' ? minutes / 60 : minutes)} read={whole} onChange={(n) => onChange({ kind: 'every', minutes: Number(n) * (unit === 'hours' ? 60 : 1) })} />
          <Segmented small label="Minutes or hours" value={unit} onChange={(u) => { setUnit(u); onChange({ kind: 'every', minutes: u === 'hours' ? Math.max(1, Math.round(minutes / 60)) * 60 : minutes }) }}
            options={[{ value: 'minutes', label: 'minutes' }, { value: 'hours', label: 'hours' }]} />
        </div>
      )}
      {mode === 'weekly' && (
        <div className="sch-when__row" role="group" aria-label="On which days">
          {DAYS.map((day, i) => {
            const chosen = days.includes(i + 1)
            return <Button key={day} size="sm" pressed={chosen} aria-label={day} onClick={() => tell({ days: chosen ? days.filter((d) => d !== i + 1) : [...days, i + 1].sort() })}>{day.slice(0, 3)}</Button>
          })}
        </div>
      )}
      {mode === 'monthly' && (
        <>
          <div className="sch-when__row">
            <span>On</span>
            <Select label="Which day of the month" value={on.kind === 'weekday' ? String(on.nth) : on.kind} options={PLACES}
              onChange={(to) => tell({ on: to === 'last' ? { kind: 'last' } : to === 'day' ? { kind: 'day', day: 1 } : { kind: 'weekday', nth: Number(to), weekday: on.kind === 'weekday' ? on.weekday : 1 } })} />
            {on.kind === 'day' && <Typed className="d-input sch-when__day" inputMode="numeric" aria-label="Its number" value={String(on.day)} read={dayNumber} onChange={(n) => tell({ on: { kind: 'day', day: Number(n) } })} />}
            {on.kind === 'weekday' && <Select label="Which day of the week" value={String(on.weekday)} options={DAYS.map((day, i) => ({ value: String(i + 1), label: day }))} onChange={(day) => tell({ on: { ...on, weekday: Number(day) } })} />}
            <span>at</span>
            <TimeField className="d-input sch-when__time" label="At what time" value={times[0]!} onChange={(at) => tell({ times: [at, ...times.slice(1)] })} />
          </div>
          {on.kind === 'day' && on.day > 28 && <p className="sch-note">In a month that is shorter, on its last day.</p>}
        </>
      )}
      {several && (
        <div className="sch-when__row" role="group" aria-label="At what times">
          <span>At</span>
          {times.map((at, i) => (
            // A time has no name of its own but its place: what is typed must not make a new field.
            <span key={i} className="sch-when__one">
              <TimeField className="d-input sch-when__time" label={i ? `Time ${i + 1}` : 'At what time'} value={at} onChange={(to) => tell({ times: times.map((t, n) => (n === i ? to : t)) })} />
              {times.length > 1 && <Button size="sm" variant="ghost" iconOnly aria-label={`Leave out ${at || `time ${i + 1}`}`} onClick={() => tell({ times: times.filter((_, n) => n !== i) })}><Icon icon={X} size="sm" /></Button>}
            </span>
          ))}
          {times.length < MOST_TIMES && <Button size="sm" variant="ghost" onClick={() => tell({ times: [...times, times.includes('18:00') ? '' : '18:00'] })}><Icon icon={Plus} size="sm" />Another time</Button>}
        </div>
      )}
      {value.kind === 'once' && <div className="sch-when__row"><span>On</span><DateField time label="On which day, and at what time" min={Date.now()} at={value.at_ms} onChange={(at) => onChange({ kind: 'once', at_ms: at ?? NaN })} /></div>}
      {wrong && <p className="d-field__error" role="alert">{wrong}</p>}
    </div>
  )
}
