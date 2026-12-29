/* Times, sizes and counts in few letters, the same in every list. */

const startOf = (at: number) => new Date(at).setHours(0, 0, 0, 0)
/** How many days ago a moment was: 0 for today. By the calendar, so last night is yesterday. */
export const daysAgo = (at: number, now = Date.now()) => Math.round((startOf(now) - startOf(at)) / 86_400_000)

const clock = (d: Date) => d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
/** When, for the end of a row: "11:04" today, "Fri" within a week, "3 Dec" before, "3 Dec 2025" in another year. */
export function shortTime(at: number, now = Date.now()): string {
  const d = new Date(at), days = daysAgo(at, now)
  if (days === 0) return clock(d)
  if (days > 0 && days < 7) return d.toLocaleDateString('en-GB', { weekday: 'short' })
  return d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: d.getFullYear() === new Date(now).getFullYear() ? undefined : 'numeric' })
}
/** The whole of it, for what is under the pointer: "Friday 26 December 2026 at 11:04". */
export const longTime = (at: number) => { const d = new Date(at); return `${d.toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' })} at ${clock(d)}` }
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
/** "812", "9.4k", "33k", "1.2M". */
export const shortCount = (n: number) => (n < 1000 ? String(n) : n < 10_000 ? `${(n / 1000).toFixed(1)}k` : n < 1_000_000 ? `${Math.round(n / 1000)}k` : `${(n / 1_000_000).toFixed(1)}M`)
export const plural = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString('en-GB')} ${n === 1 ? one : many}`
