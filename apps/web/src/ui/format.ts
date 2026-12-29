/* Dates, times, sizes and counts, the same on every screen: the day before the month, a clock of 24 hours. A screen
   writes none of its own. */

/** One way to write a moment. The browser's formatter is slow to make and quick to use, and a chart or a long chat asks for
    thousands: each is made once. Some browsers put a comma after the day's name. */
const written = (how: Intl.DateTimeFormatOptions) => {
  const kept = new Intl.DateTimeFormat('en-GB', how)
  return (at: number) => (Math.abs(at) <= 8.64e15 ? kept.format(at).replace(',', '') : '')
}
/** "11:04". */
export const clock = written({ hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
/** "Fri". */
export const weekday = written({ weekday: 'short' })
/** "Dec". */
export const shortMonth = written({ month: 'short' })
/** "December 2026". */
export const month = written({ month: 'long', year: 'numeric' })
/** "3 Dec 2026": always with its year, for a table. */
export const fullDay = written({ day: 'numeric', month: 'short', year: 'numeric' })
const shortDay = written({ day: 'numeric', month: 'short' })
const longDay = written({ day: 'numeric', month: 'long' }), longDayYear = written({ day: 'numeric', month: 'long', year: 'numeric' })
/** "Tuesday 29 December": a day by its name, also when it is today. */
export const namedDay = written({ weekday: 'long', day: 'numeric', month: 'long' })
const namedDayYear = written({ weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' })

const startOf = (at: number) => new Date(at).setHours(0, 0, 0, 0)
const sameYear = (at: number, now: number) => new Date(at).getFullYear() === new Date(now).getFullYear()
/** How many days ago a moment was: 0 for today. By the calendar, so last night is yesterday. */
export const daysAgo = (at: number, now = Date.now()) => Math.round((startOf(now) - startOf(at)) / 86_400_000)

/** When, for the end of a row: "11:04" today, "Fri" within a week, "3 Dec" before, "3 Dec 2025" in another year. */
export function shortTime(at: number, now = Date.now()): string {
  const days = daysAgo(at, now)
  return days === 0 ? clock(at) : days > 0 && days < 7 ? weekday(at) : sameYear(at, now) ? shortDay(at) : fullDay(at)
}
/** The same with its time of day: "11:04" today, "Fri, 11:04", "3 Dec, 11:04". */
export const stamp = (at: number, now = Date.now()) => (daysAgo(at, now) === 0 ? clock(at) : `${shortTime(at, now)}, ${clock(at)}`)
/** The whole of it, for what is under the pointer: "Friday 26 December 2026 at 11:04". */
export const longTime = (at: number) => `${namedDayYear(at)} at ${clock(at)}`
/** A day in words: "3 December", "3 December 2025" in another year. */
export const dayMonth = (at: number, now = Date.now()) => (sameYear(at, now) ? longDay(at) : longDayYear(at))
/** A day by its name: "Today", "Yesterday", "Tomorrow", "Saturday 26 December", and the year where it is another one. */
export function dayOf(at: number, now = Date.now()): string {
  const days = daysAgo(at, now)
  return days === 0 ? 'Today' : days === 1 ? 'Yesterday' : days === -1 ? 'Tomorrow' : sameYear(at, now) ? namedDay(at) : namedDayYear(at)
}
/** A day and its time: "Tomorrow at 09:30". `within` a sentence, "tomorrow at 09:30". */
export const moment = (at: number, within = false) => `${within ? dayOf(at).replace(/^(Today|Tomorrow|Yesterday)/, (s) => s.toLowerCase()) : dayOf(at)} at ${clock(at)}`
/** How long ago: "just now", "12 minutes ago", "3 hours ago", "2 days ago"; the day itself once it is a week. */
export function ago(at: number, now = Date.now()): string {
  const minutes = Math.floor((now - at) / 60_000)
  if (minutes < 1) return 'just now'
  if (minutes < 60) return `${plural(minutes, 'minute')} ago`
  if (minutes < 1440) return `${plural(Math.floor(minutes / 60), 'hour')} ago`
  return minutes < 10_080 ? `${plural(Math.floor(minutes / 1440), 'day')} ago` : shortTime(at, now)
}
/** When a candle of a chart began: its time of day only where candles are shorter than a day. */
export const candleTime = (at: number, minutes: number) => (minutes >= 1440 ? fullDay(at) : `${fullDay(at)}, ${clock(at)}`)
/** How long a recording or a call is: "0:07", "12:30", "1:02:30". */
export function length(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds)) return ''
  const s = Math.max(0, Math.floor(seconds)), two = (n: number) => String(n).padStart(2, '0'), m = Math.floor(s / 60)
  return m < 60 ? `${m}:${two(s % 60)}` : `${Math.floor(m / 60)}:${two(m % 60)}:${two(s % 60)}`
}
/** Which part of a list something sits in, by when it was last used. */
export function dayGroup(at: number, now = Date.now()): string {
  const days = daysAgo(at, now)
  return days <= 0 ? 'Today' : days === 1 ? 'Yesterday' : days < 7 ? 'This week' : days < 31 ? 'This month' : 'Earlier'
}

/** "812 B", "1.2 KB", "340 MB", "2.5 GB": one digit after the point below ten, none above. */
export function shortSize(bytes: number): string {
  let n = bytes, unit = 0
  while (n >= 1000 && unit < 4) { n /= 1024; unit++ }
  return `${unit === 0 || n >= 10 ? Math.round(n) : n.toFixed(1)} ${['B', 'KB', 'MB', 'GB', 'TB'][unit]}`
}
/** Memory, in GB: "5.2 GB". Always one digit, so that its parts can be added up. */
export const memory = (gb: number) => `${gb.toFixed(1)} GB`
/** "812", "9.4k", "33k", "1.2M". */
export const shortCount = (n: number) => (n < 1000 ? String(n) : n < 10_000 ? `${(n / 1000).toFixed(1)}k` : n < 1_000_000 ? `${Math.round(n / 1000)}k` : `${(n / 1_000_000).toFixed(1)}M`)
const numbers = new Map<string, Intl.NumberFormat>()
/** "12,340". `least` and `most`: how many figures after the point. */
export function count(n: number, least = 0, most = Math.max(least, 3)): string {
  const key = `${least} ${most}`
  let kept = numbers.get(key)
  if (!kept) numbers.set(key, (kept = new Intl.NumberFormat('en-GB', { minimumFractionDigits: least, maximumFractionDigits: most })))
  return kept.format(n)
}
export const plural = (n: number, one: string, many = `${one}s`) => `${count(n)} ${n === 1 ? one : many}`
