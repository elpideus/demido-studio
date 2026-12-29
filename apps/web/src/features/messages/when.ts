/* When something was said, in the words the whole window uses (ui/format.ts). */
import { daysAgo, longTime, shortTime } from '@/ui/format'

/* A long chat asks for the time and the day of each of its messages, and a browser is slow at writing one: every minute of
   the day and every day is written once. */
const minutes = new Map<number, string>(), dates = new Map<number, string>()
function once(kept: Map<number, string>, key: number, write: () => string) {
  let words = kept.get(key)
  if (words === undefined) kept.set(key, (words = write()))
  return words
}

/** "03:29". */
export const clock = (at: number) => { const d = new Date(at); return once(minutes, d.getHours() * 60 + d.getMinutes(), () => longTime(at).split(' at ')[1]!) }
/** "Saturday 26 December 2026". Some browsers write a comma after the day's name. */
const wordsFor = (at: number) => { const d = new Date(at); return once(dates, d.getFullYear() * 1000 + d.getMonth() * 40 + d.getDate(), () => longTime(at).split(' at ')[0]!.replace(',', '')) }
/** The whole of it, for what is under the pointer. */
export const whole = (at: number) => `${wordsFor(at)} at ${clock(at)}`
/** "Today", "Yesterday", "Saturday 26 December", and the year where it is another one. */
export function dayOf(at: number, now = Date.now()): string {
  const days = daysAgo(at, now)
  if (days === 0) return 'Today'
  if (days === 1) return 'Yesterday'
  if (days === -1) return 'Tomorrow'
  const year = new Date(at).getFullYear()
  return year === new Date(now).getFullYear() ? wordsFor(at).replace(` ${year}`, '') : wordsFor(at)
}
/** A day and its time, for what is still to come: "Tomorrow at 09:30". */
export const moment = (at: number) => `${dayOf(at)} at ${clock(at)}`
/** In few letters: "03:29" today, "Fri, 03:29", "3 Dec, 03:29". */
export const stamp = (at: number) => (daysAgo(at) === 0 ? clock(at) : `${shortTime(at)}, ${clock(at)}`)
/** When somebody was last there. */
export function lastSeen(at: number): string {
  const days = daysAgo(at)
  return `last seen ${days === 0 ? 'today' : days === 1 ? 'yesterday' : shortTime(at)} at ${clock(at)}`
}
