/* What is said of a schedule in few words: when it comes, how it stands, what came of a run, and what to do about one that
   went wrong. Nothing here draws, so it is tested as it is. */
import type { MonthDay, Run, Schedule, When, Why } from '@/data/schedules'
import { clock, dayMonth, daysAgo, namedDay, plural, shortMonth, shortTime, weekday } from '@/ui/format'

/** What it does, in the person's own words, or what it watches for. */
export const nameOf = (s: Schedule) => s.watch_said || s.what
/** The same, for the middle of a sentence. */
export const inShort = (s: Schedule) => { const name = nameOf(s); return name.length > 60 ? `${name.slice(0, 58).trimEnd()}…` : name }

const dayIn = (at: number, now: number) => {
  const days = -daysAgo(at, now)
  return days === 0 ? 'today' : days === 1 ? 'tomorrow' : days < 7 ? `on ${namedDay(at).split(' ')[0]}` : `on ${dayMonth(at, now)}`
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
  return days <= 0 ? clock(at) : days === 1 ? 'Tomorrow' : days < 7 ? weekday(at) : shortTime(at, now)
}
/** A moment near now, before or after it, for a list of them: "Wed 30 Dec, 07:00". */
export const shortIn = (at: number) => `${weekday(at)} ${new Date(at).getDate()} ${shortMonth(at)}, ${clock(at)}`

export const DAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday']
const lastOf = (d: Date) => new Date(d.getFullYear(), d.getMonth() + 1, 0).getDate()
/** Whether a day of a month is the one a rule means: in a month too short for its number, the last. */
function isThe(on: MonthDay, d: Date): boolean {
  if (on.kind === 'last') return d.getDate() === lastOf(d)
  if (on.kind === 'day') return d.getDate() === Math.min(on.day, lastOf(d))
  return (d.getDay() || 7) === on.weekday && (on.nth < 0 ? d.getDate() + 7 > lastOf(d) : Math.ceil(d.getDate() / 7) === on.nth)
}
/** Whether a rule by days has a run on this one. */
function falls(when: When, d: Date): boolean {
  if (when.kind === 'monthly') return isThe(when.on, d)
  return when.kind === 'weekly' || (when.kind === 'times' && when.days.length > 0) ? when.days.includes(d.getDay() || 7) : true
}
/** The runs after the next one. The days of a rule are those of the core's computer: where that is in another part of the world,
    so that the next run falls on none of them here, nothing is said of the ones after it. */
export function after(when: When, next: number, many = 3): number[] {
  if (when.kind === 'once') return []
  if (when.kind === 'every') return Array.from({ length: many }, (_, i) => next + (i + 1) * when.minutes * 60_000)
  const times = when.kind === 'times' ? [...when.at].sort() : [clock(next)]
  if (!falls(when, new Date(next)) || !times.includes(clock(next))) return []
  const all: number[] = [], day = new Date(new Date(next).setHours(0, 0, 0, 0))
  for (let i = 0; i < 366 && all.length < many; i++, day.setDate(day.getDate() + 1)) {
    if (!falls(when, day)) continue
    for (const time of times) {
      const [h, m] = time.split(':').map(Number), at = new Date(day).setHours(h!, m!)
      if (at > next && all.length < many) all.push(at)
    }
  }
  return all
}
/** The same for a schedule, as far as its end. */
export function toCome(s: Schedule): number[] {
  if (s.state !== 'on' || !s.next_at || s.waits_since) return []
  const left = s.most_runs === null ? Infinity : s.most_runs - s.runs_done - 1
  return after(s.when, s.next_at).filter((at, i) => i < left && (s.ends_at === null || at <= s.ends_at))
}

const A_TIME = /^\d\d:\d\d$/
/** Why a rule cannot be kept, as the core would say it, before it is asked. */
export function wrongIn(when: When, now = Date.now()): string | null {
  switch (when.kind) {
    case 'every': return when.minutes < 15 ? 'Not more often than every 15 minutes.' : when.minutes > 31 * 24 * 60 ? 'At most a month apart. For longer, choose a day of the month.' : null
    case 'once': return Number.isFinite(when.at_ms) ? (when.at_ms <= now ? 'That moment has passed.' : null) : 'Give a day and a time, such as 07:30.'
    case 'times': {
      if (!when.at.length || !when.at.every((at) => A_TIME.test(at))) return 'Give each time of day, such as 07:30.'
      const all = when.at.map((at) => Number(at.slice(0, 2)) * 60 + Number(at.slice(3))).sort((x, y) => x - y)
      // Midnight stands between the last of a day and the first of the next.
      return all.length > 1 && all.some((at, i) => (all[i + 1] ?? all[0]! + 1440) - at < 15) ? 'Two of its times are closer than 15 minutes.' : null
    }
    default: return when.kind === 'weekly' && !when.days.length ? 'Choose at least one day.' : A_TIME.test(when.at) ? null : 'Give a time of day, such as 07:30.'
  }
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
    const why = s.paused_kind === 'you' ? undefined : s.paused_why ?? undefined
    return why ? { glyph: 'task-needs-input', said: 'Paused itself', tone: 'caution', wrong: why } : { glyph: 'task-skipped', said: 'Paused' }
  }
  // It runs only once, its time has come, and something is in the way: another answer passes by itself, a server may not.
  if (s.state === 'on' && s.waits_since) return { glyph: 'task-needs-input', said: 'Due, and waiting', tone: 'caution', wrong: s.waits_kind === 'server' ? s.waits_for ?? undefined : undefined }
  // One the person left out is no run of its own.
  const last = s.last_run?.why === 'you' ? null : s.last_run
  if (last?.state === 'failed') return { glyph: 'task-failed', said: 'Its last run failed', tone: 'danger', wrong: last.note || 'It gave no reason.' }
  if (last?.state === 'skipped') return { glyph: 'task-needs-input', said: 'Its last run was left out', tone: 'caution', wrong: last.note || 'It gave no reason.' }
  return s.state === 'done' ? { glyph: 'task-done', said: 'Finished' } : { glyph: 'task-pending', said: 'Waiting for its time' }
}

/** Where the way out of a trouble leads: the schedule's own dialog, its page, or another screen. */
type Way = 'change' | 'page' | '/providers/spending' | '/settings/tools'
/** What to do about each kind of trouble. */
const ADVICE: Record<Exclude<Why, 'you' | 'limit'>, { text: string; act?: Way }> = {
  server: { text: 'Start that server, or give it another model.', act: 'change' },
  model: { text: 'Give it another model.', act: 'change' },
  time: { text: 'Ask for less in one run, or give it a quicker model.', act: 'change' },
  busy: { text: 'Nothing is wrong with it: its model was busy. It runs again at its time.' },
  stopped: { text: 'It was cut off, and nothing is wrong with it. It runs again at its time.' },
  page: { text: 'Look at the page yourself: it may have moved, or let no program in.', act: 'page' },
  news: { text: 'See whether what it reads is still there: the mail account, the chat, the folder or the page.', act: 'change' },
  tools: { text: 'Turn tools on, or let it be given nothing.', act: '/settings/tools' },
  rule: { text: 'Choose its time again.', act: 'change' },
  answer: { text: 'Run it once more to see whether it was only this time.' },
  fault: { text: 'This is a fault of Demido’s own, not of the schedule. It runs again at its time.' },
}
/** What to do about what went wrong, by the kind the core gives it (J19), never by its words. */
export function advice(s: Schedule): { text: string; act?: Way } {
  const why = s.state === 'paused' ? s.paused_kind : s.waits_since ? s.waits_kind : s.last_run?.why
  // Its own limit for the month, or the one for everything at that provider.
  if (why === 'limit') return s.limit_month_usd === null ? { text: 'Raise the provider’s limit, or leave it: it goes on by itself next month.', act: '/providers/spending' } : { text: 'Raise its limit, or leave it: it goes on by itself next month.', act: 'change' }
  return why && why !== 'you' ? ADVICE[why] : ADVICE.answer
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
