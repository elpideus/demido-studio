/* Today's note, where Obsidian's own settings put it (`.obsidian/daily-notes.json`); without them, beside the last note that has
   a day for its name, or at the top. */
import { newFile, readText, saveText } from '@/data/session-files'
import type { NoteSummary, Place } from '@/data/places'

const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December']
const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday']
const two = (n: number) => String(n).padStart(2, '0')

/** A day written as Obsidian's format says it (Moment's letters; what is in square brackets stays as it is). */
export function dayWritten(format: string, d: Date): string {
  const parts: Record<string, () => string> = {
    YYYY: () => String(d.getFullYear()), YY: () => two(d.getFullYear() % 100), MMMM: () => MONTHS[d.getMonth()]!, MMM: () => MONTHS[d.getMonth()]!.slice(0, 3), MM: () => two(d.getMonth() + 1), M: () => String(d.getMonth() + 1),
    dddd: () => DAYS[d.getDay()]!, ddd: () => DAYS[d.getDay()]!.slice(0, 3), DD: () => two(d.getDate()), D: () => String(d.getDate()), HH: () => two(d.getHours()), mm: () => two(d.getMinutes()),
  }
  return format.replace(/\[([^\]]*)\]|YYYY|YY|MMMM|MMM|MM|M|dddd|ddd|DD|D|HH|mm/g, (m, kept: string | undefined) => (kept !== undefined ? kept : parts[m]!()))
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
  const made = await newFile(where, path)
  const from = template && await readText(where, template, 0).then((o) => o.text, () => null)
  if (from) {
    const title = path.slice(path.lastIndexOf('/') + 1).replace(/\.md$/i, '')
    const text = from.replace(/\{\{\s*(date|time|title)\s*(?::([^}]*))?\}\}/gi, (_, what: string, format?: string) => (what.toLowerCase() === 'title' ? title : dayWritten(format?.trim() || (what.toLowerCase() === 'time' ? 'HH:mm' : 'YYYY-MM-DD'), now)))
    const empty = await readText(where, made.path, 0)
    await saveText(where, made.path, text, empty.version ?? '*')
  }
  return made.path
}
