/* When a schedule runs, set by hand: every so often, every day, some days of the week, or once. */
import { useState, type InputHTMLAttributes } from 'react'
import type { When } from '@/data/schedules'
import { Button, Segmented } from '@/ui'
import { clock, timeOf, wrongIn } from './words'

const DAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday']
const pad = (n: number) => String(n).padStart(2, '0')
/** A day as the date field writes it, in this computer's time. */
const dateOf = (at: number) => { const d = new Date(at); return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}` }

/** A field that counts once what is in it makes sense. It stays as it is typed until the keyboard leaves it. */
export function Typed({ value, read, onChange, ...rest }: { value: string; read: (typed: string) => string | null; onChange: (value: string) => void } & Omit<InputHTMLAttributes<HTMLInputElement>, 'value' | 'onChange'>) {
  const [typed, setTyped] = useState<string | null>(null)
  return (
    <input className="d-input" spellCheck={false} autoComplete="off" {...rest} value={typed ?? value} aria-invalid={typed !== null && read(typed) === null ? true : undefined} onBlur={() => setTyped(null)}
      onChange={(e) => { setTyped(e.target.value); const now = read(e.target.value); if (now !== null) onChange(now) }} />
  )
}
/** A time of day, always of 24 hours: the browser's own field follows its language, and may ask for AM and PM. */
const Time = ({ value, onChange }: { value: string; onChange: (at: string) => void }) => <Typed className="d-input sch-when__time" aria-label="At what time" placeholder="07:30" maxLength={5} value={value} read={timeOf} onChange={onChange} />
const whole = (typed: string) => (/^\d{1,5}$/.test(typed.trim()) && Number(typed) > 0 ? String(Number(typed)) : null)

export function WhenEditor({ value, onChange }: { value: When; onChange: (when: When) => void }) {
  // What is set for one way of saying when is there again when the person comes back to it.
  const [at, setAt] = useState('at' in value ? value.at : '08:00')
  const [unit, setUnit] = useState<'minutes' | 'hours'>(value.kind === 'every' && value.minutes % 60 !== 0 ? 'minutes' : 'hours')
  const timed = (time: string) => { setAt(time); if ('at' in value) onChange({ ...value, at: time }) }
  const kinds: Record<When['kind'], () => When> = {
    every: () => ({ kind: 'every', minutes: unit === 'hours' ? 60 : 30 }), daily: () => ({ kind: 'daily', at }), weekly: () => ({ kind: 'weekly', days: [1, 2, 3, 4, 5], at }), once: () => ({ kind: 'once', at_ms: Math.ceil(Date.now() / 3_600_000 + 1) * 3_600_000 }),
  }
  const wrong = wrongIn(value)
  return (
    <div className="sch-when">
      <Segmented small label="How often" value={value.kind} onChange={(k) => { if (k !== value.kind) onChange(kinds[k]()) }}
        options={[{ value: 'daily', label: 'Every day' }, { value: 'weekly', label: 'Some days' }, { value: 'every', label: 'Every so often' }, { value: 'once', label: 'Once' }]} />
      {value.kind === 'every' && (
        <div className="sch-when__row">
          <span>Every</span>
          <Typed className="d-input sch-when__number" inputMode="numeric" aria-label="How many" value={String(unit === 'hours' ? value.minutes / 60 : value.minutes)} read={whole} onChange={(n) => onChange({ kind: 'every', minutes: Number(n) * (unit === 'hours' ? 60 : 1) })} />
          <Segmented small label="Minutes or hours" value={unit} onChange={(u) => { setUnit(u); onChange({ kind: 'every', minutes: u === 'hours' ? Math.max(1, Math.round(value.minutes / 60)) * 60 : value.minutes }) }}
            options={[{ value: 'minutes', label: 'minutes' }, { value: 'hours', label: 'hours' }]} />
        </div>
      )}
      {value.kind === 'weekly' && (
        <div className="sch-when__row" role="group" aria-label="On which days">
          {DAYS.map((day, i) => {
            const on = value.days.includes(i + 1)
            return <Button key={day} size="sm" pressed={on} aria-label={day} onClick={() => onChange({ ...value, days: on ? value.days.filter((d) => d !== i + 1) : [...value.days, i + 1].sort() })}>{day.slice(0, 3)}</Button>
          })}
        </div>
      )}
      {(value.kind === 'daily' || value.kind === 'weekly') && <div className="sch-when__row"><span>At</span><Time value={value.at} onChange={timed} /></div>}
      {value.kind === 'once' && (
        <div className="sch-when__row">
          <span>On</span>
          <input className="d-input sch-when__date" type="date" aria-label="On which day" min={dateOf(Date.now())} value={dateOf(value.at_ms)} onChange={(e) => { const t = new Date(`${e.target.value}T${clock(value.at_ms)}`).getTime(); if (!Number.isNaN(t)) onChange({ kind: 'once', at_ms: t }) }} />
          <span>at</span>
          <Time value={clock(value.at_ms)} onChange={(time) => onChange({ kind: 'once', at_ms: new Date(`${dateOf(value.at_ms)}T${time}`).getTime() })} />
        </div>
      )}
      {wrong && <p className="d-field__error" role="alert">{wrong}</p>}
    </div>
  )
}
