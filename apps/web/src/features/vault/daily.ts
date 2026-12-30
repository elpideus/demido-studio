/* Today's note, where Obsidian's own settings put it (`.obsidian/daily-notes.json`); without them, beside the last note that has
   a day for its name, or at the top. */
import { readText, saveText } from '@/data/session-files'
import { make } from '@/features/files/ops'
import type { NoteSummary, Place } from '@/data/places'
import { filled, templateSet } from './templates'

const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December']
const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday']
const two = (n: number) => String(n).padStart(2, '0')
const nth = (n: number) => `${n}${n % 100 > 10 && n % 100 < 14 ? 'th' : (['th', 'st', 'nd', 'rd'][n % 10] ?? 'th')}`
const dayOfYear = (d: Date) => Math.round((Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) - Date.UTC(d.getFullYear(), 0, 1)) / 86_400_000) + 1
/** The week by ISO 8601, which begins on Monday and belongs to the year its Thursday is in. */
export function isoWeek(d: Date): { week: number; year: number } {
  const thursday = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 4 - (d.getDay() || 7))
  return { week: Math.ceil(dayOfYear(thursday) / 7), year: thursday.getFullYear() }
}
/** The week as Moment has it in English: it begins on Sunday, and the first is the one January 1 is in. */
function weekOf(d: Date): { week: number; year: number } {
  const saturday = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 6 - d.getDay())
  return { week: Math.ceil(dayOfYear(saturday) / 7), year: saturday.getFullYear() }
}
const away = (d: Date, colon: string) => { const m = -d.getTimezoneOffset(), a = Math.abs(m); return `${m < 0 ? '-' : '+'}${two(Math.floor(a / 60))}${colon}${two(a % 60)}` }

/** A day written as Obsidian's format says it (Moment's letters; what is in square brackets stays as it is). */
export function dayWritten(format: string, d: Date): string {
  const parts: Record<string, () => string> = {
    YYYY: () => String(d.getFullYear()), YY: () => two(d.getFullYear() % 100), MMMM: () => MONTHS[d.getMonth()]!, MMM: () => MONTHS[d.getMonth()]!.slice(0, 3), MM: () => two(d.getMonth() + 1), M: () => String(d.getMonth() + 1),
    dddd: () => DAYS[d.getDay()]!, ddd: () => DAYS[d.getDay()]!.slice(0, 3), DD: () => two(d.getDate()), D: () => String(d.getDate()), HH: () => two(d.getHours()), mm: () => two(d.getMinutes()),
    Mo: () => nth(d.getMonth() + 1), Do: () => nth(d.getDate()), DDDD: () => String(dayOfYear(d)).padStart(3, '0'), DDD: () => String(dayOfYear(d)), dd: () => DAYS[d.getDay()]!.slice(0, 2), d: () => String(d.getDay()), E: () => String(d.getDay() || 7), Q: () => String(Math.floor(d.getMonth() / 3) + 1),
    H: () => String(d.getHours()), hh: () => two(d.getHours() % 12 || 12), h: () => String(d.getHours() % 12 || 12), m: () => String(d.getMinutes()), ss: () => two(d.getSeconds()), s: () => String(d.getSeconds()), A: () => (d.getHours() < 12 ? 'AM' : 'PM'), a: () => (d.getHours() < 12 ? 'am' : 'pm'),
    GGGG: () => String(isoWeek(d).year), WW: () => two(isoWeek(d).week), W: () => String(isoWeek(d).week), gggg: () => String(weekOf(d).year), ww: () => two(weekOf(d).week), w: () => String(weekOf(d).week), X: () => String(Math.floor(d.getTime() / 1000)), x: () => String(d.getTime()), ZZ: () => away(d, ''), Z: () => away(d, ':'),
  }
  return format.replace(/\[([^\]]*)\]|YYYY|YY|MMMM|MMM|MM|Mo|M|dddd|ddd|dd|d|DDDD|DDD|DD|Do|D|E|Q|HH|H|hh|h|mm|m|ss|s|A|a|GGGG|gggg|WW|W|ww|w|X|x|ZZ|Z/g, (m, kept: string | undefined) => (kept !== undefined ? kept : parts[m]!()))
}

/** Where today's note is, or would be. */
export async function todaysNote(place: Place, notes: NoteSummary[], now = new Date()): Promise<{ path: string; template: string | null }> {
  type Set = { folder?: string; format?: string; template?: string }
  const own = await readText(`place:${place.id}`, '.obsidian/daily-notes.json', 0).then((o) => (JSON.parse(o.text) ?? {}) as Set).catch((): Set => ({}))
  const last = notes.filter((n) => /(^|\/)\d{4}-\d{2}-\d{2}\.md$/.test(n.path)).sort((a, b) => b.title.localeCompare(a.title))[0]
  const folder = (own.folder ?? (last?.path.includes('/') ? last.path.slice(0, last.path.lastIndexOf('/')) : '')).replace(/^\/+|\/+$/g, '')
  return { path: `${folder ? `${folder}/` : ''}${dayWritten(own.format || 'YYYY-MM-DD', now)}.md`, template: own.template ? `${own.template.replace(/^\/+/, '').replace(/\.md$/i, '')}.md` : null }
}

/** Today's note, made (from its template, where there is one) when it is not there yet. */
export async function openToday(place: Place, notes: NoteSummary[]): Promise<string> {
  const now = new Date(), { path, template } = await todaysNote(place, notes, now)
  if (notes.some((n) => n.path.toLowerCase() === path.toLowerCase())) return notes.find((n) => n.path.toLowerCase() === path.toLowerCase())!.path
  const where = `place:${place.id}`
  const made = await make(where, path, 'file')
  const from = template && await readText(where, template, 0).then((o) => o.text, () => null)
  if (from) {
    const title = path.slice(path.lastIndexOf('/') + 1).replace(/\.md$/i, '')
    const text = filled(from, title, await templateSet(where), now)
    const empty = await readText(where, made.path, 0)
    await saveText(where, made.path, text, empty.version ?? '*')
  }
  return made.path
}
