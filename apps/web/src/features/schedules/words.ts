/* What is said of a schedule in few words: when it comes, how it stands, what came of a run, and what to do about one that
   went wrong. Nothing here draws, so it is tested as it is. */
import type { Run, Schedule, When } from '@/data/schedules'
import { daysAgo, plural, shortTime } from '@/ui/format'

/** What it does, in the person's own words, or what it watches for. */
export const nameOf = (s: Schedule) => s.watch_said || s.what
/** The same, for the middle of a sentence. */
export const inShort = (s: Schedule) => { const name = nameOf(s); return name.length > 60 ? `${name.slice(0, 58).trimEnd()}…` : name }

/** The time of day of a moment: "07:00". */
export const clock = (at: number) => shortTime(at, at)
const dayIn = (at: number, now: number) => {
  const d = new Date(at), days = -daysAgo(at, now)
  if (days === 0) return 'today'
  if (days === 1) return 'tomorrow'
  if (days < 7) return `on ${d.toLocaleDateString('en-GB', { weekday: 'long' })}`
  return `on ${d.toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: d.getFullYear() === new Date(now).getFullYear() ? undefined : 'numeric' })}`
}
/** A time to come, in a sentence: "in 20 minutes", "tomorrow at 07:00", "on Friday at 07:00", "on 12 January 2027 at 09:00". */
export function comes(at: number, now = Date.now()): string {
  const minutes = Math.round((at - now) / 60_000)
  if (minutes <= 0) return 'at any moment'
  return minutes < 60 ? `in ${plural(minutes, 'minute')}` : `${dayIn(at, now)} at ${clock(at)}`
}
/** The same for the end of a row: "19:00", "Tomorrow", "Fri", "12 Jan". */
export function comesShort(at: number, now = Date.now()): string {
  const days = -daysAgo(at, now)
  return days <= 0 ? clock(at) : days === 1 ? 'Tomorrow' : days < 7 ? new Date(at).toLocaleDateString('en-GB', { weekday: 'short' }) : shortTime(at, now)
}

const weekday = (d: Date) => d.getDay() || 7
/** The runs after the next one. The days of a rule are those of the core's computer: where that is in another part of the world,
    so that the next run falls on none of them here, nothing is said of the ones after it. */
export function after(when: When, next: number, many = 3): number[] {
  if (when.kind === 'once') return []
  if (when.kind === 'every') return Array.from({ length: many }, (_, i) => next + (i + 1) * when.minutes * 60_000)
  const days = when.kind === 'weekly' ? when.days : [1, 2, 3, 4, 5, 6, 7]
  const at = new Date(next)
  if (!days.includes(weekday(at))) return []
  const all: number[] = []
  while (all.length < many) {
    at.setDate(at.getDate() + 1)
    if (days.includes(weekday(at))) all.push(at.getTime())
  }
  return all
}

/** Why a rule cannot be kept, as the core would say it, before it is asked. */
export function wrongIn(when: When, now = Date.now()): string | null {
  if (when.kind === 'every') return when.minutes < 15 ? 'Not more often than every 15 minutes.' : when.minutes > 31 * 24 * 60 ? 'At most a month apart. For longer, choose days of the week.' : null
  if (when.kind === 'weekly') return when.days.length ? null : 'Choose at least one day.'
  return when.kind === 'once' && when.at_ms <= now ? 'That moment has passed.' : null
}
/** A time of day as it is typed: "7", "7:30", "19.30" and "730" are all times. `null`: it is none. */
export function timeOf(typed: string): string | null {
  const at = /^(\d{1,2})(?:[:.h ]?(\d{2}))?$/.exec(typed.trim())
  if (!at || Number(at[1]) > 23 || Number(at[2] ?? 0) > 59) return null
  return `${at[1]!.padStart(2, '0')}:${at[2] ?? '00'}`
}

/** What a run came to: its sign, and the word for it. */
export const CAME: Record<Run['state'], { glyph: string; said: string; tone?: 'caution' | 'danger' }> = {
  running: { glyph: 'task-running', said: 'Running' }, done: { glyph: 'task-done', said: 'Done' }, failed: { glyph: 'task-failed', said: 'Failed', tone: 'danger' },
  told: { glyph: 'task-needs-input', said: 'Told you', tone: 'caution' }, quiet: { glyph: 'task-skipped', said: 'Nothing new' }, skipped: { glyph: 'task-skipped', said: 'Left out' },
}

export interface Standing { glyph: string; said: string; tone?: 'caution' | 'danger'; busy?: boolean; /** Something went wrong that the person may have to put right. */ wrong?: string }
/** How a schedule stands. A failure is told until a later run is well, and not of one the person has paused. */
export function standing(s: Schedule, running: boolean): Standing {
  if (running) return { glyph: 'task-running', said: 'Running now', busy: true }
  if (s.state === 'paused') {
    const why = s.paused_why && s.paused_why !== 'Paused by you.' ? s.paused_why : undefined
    return why ? { glyph: 'task-needs-input', said: 'Paused itself', tone: 'caution', wrong: why } : { glyph: 'task-skipped', said: 'Paused' }
  }
  // It runs only once, its time has come, and something is in the way: another answer passes by itself, a server may not.
  if (s.state === 'on' && s.waits_since) return { glyph: 'task-needs-input', said: 'Due, and waiting', tone: 'caution', wrong: s.waits_for && /server/.test(s.waits_for) ? s.waits_for : undefined }
  const last = s.last_run
  if (last?.state === 'failed') return { glyph: 'task-failed', said: 'Its last run failed', tone: 'danger', wrong: last.note || 'It gave no reason.' }
  if (last?.state === 'skipped') return { glyph: 'task-needs-input', said: 'Its last run was left out', tone: 'caution', wrong: last.note || 'It gave no reason.' }
  return s.state === 'done' ? { glyph: 'task-done', said: 'Finished' } : { glyph: 'task-pending', said: 'Waiting for its time' }
}

/** What to do about something that went wrong, by what the core said of it. `act`: the way there. */
export function advice(s: Schedule, why: string): { text: string; act?: 'change' | 'page' } {
  if (/limit for this month is spent/i.test(why)) return { text: 'Raise its limit, or leave it: it goes on by itself next month.', act: 'change' }
  if (/server its model is on (did|does) not answer/i.test(why)) return { text: 'Start that server, or give it another model.', act: 'change' }
  if (/cannot run a schedule/i.test(why)) return { text: 'Give it another model.', act: 'change' }
  if (/took longer than/i.test(why)) return { text: 'Ask for less in one run, or give it a quicker model.', act: 'change' }
  if (/still being answered after/i.test(why)) return { text: 'Nothing is wrong with it: its model was busy. It runs again at its time.' }
  if (s.watch && /page|price/i.test(why)) return { text: 'Look at the page yourself: it may have moved, or let no program in.', act: 'page' }
  return { text: 'Run it once more to see whether it was only this time.' }
}

/** Runs as a list shows them: three or more with nothing new, one after another, are one line. */
export function gathered(runs: Run[]): (Run | Run[])[] {
  const all: (Run | Run[])[] = []
  for (let i = 0; i < runs.length;) {
    let end = i
    while (runs[end]?.state === 'quiet') end++
    if (end - i >= 3) { all.push(runs.slice(i, end)); i = end } else all.push(runs[i++]!)
  }
  return all
}
