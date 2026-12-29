/* What is on the dock, and in what order (DECISIONS I29; the owner, 2026-12-29: "a way to pin apps to the 'taskbar'", and
   "a way to scroll the apps in the taskbar to a new 'page'"). Every app is in the launcher; the dock has those pinned, and
   those with a window open. Where there is no room for all of them, they are in pages. */
import { setSetting } from '@/data/settings'
import { changeApp, readApps } from '@/data/apps'

export const DOCK = 'appearance.dock'
export interface DockEntry { key: string; app: string; dock?: boolean }

/** Not on the dock until a person pins them: what is set up once, or opened from where it is used. */
const NOT_AT_FIRST = new Set(['providers', 'setup', 'changes', 'updates', 'signin', 'tools', 'characters'])
/** An app a model made or a person added has its own word on being in the dock (DECISIONS I14). */
const ofItsOwn = (key: string) => key.startsWith('apps/')

/** The keys pinned, in order. `said`: the setting, empty until the person changed something. */
export function pinned(all: DockEntry[], said: string | undefined): string[] {
  const own = all.filter((e) => ofItsOwn(e.key) && e.dock !== false).map((e) => e.key)
  if (!said?.trim()) return all.filter((e) => (ofItsOwn(e.key) ? e.dock !== false : e.dock !== false && !NOT_AT_FIRST.has(e.app))).map((e) => e.key)
  const there = new Set(all.map((e) => e.key))
  const list = [...new Set(said.split(',').map((k) => k.trim()))].filter((k) => there.has(k) && (!ofItsOwn(k) || own.includes(k)))
  return [...list, ...own.filter((k) => !list.includes(k))]
}
/** The list with this one at this place in it, whether it was there before or not. */
export function placed(list: string[], key: string, at: number): string[] {
  const rest = list.filter((k) => k !== key)
  return [...rest.slice(0, Math.max(0, at)), key, ...rest.slice(Math.max(0, at))]
}
const inDock = (key: string, on: boolean) => { if (ofItsOwn(key)) void changeApp(key.slice(5), { in_dock: on }).then(() => readApps()) }
export function pin(all: DockEntry[], said: string | undefined, key: string, at = Infinity) {
  const now = pinned(all, said)
  if (!now.includes(key)) inDock(key, true)
  setSetting(DOCK, placed(now, key, Math.min(at, now.length)).join(','))
}
export function unpin(all: DockEntry[], said: string | undefined, key: string) {
  inDock(key, false)
  // With nothing pinned the setting would be empty, which means "as Demido has it".
  setSetting(DOCK, pinned(all, said).filter((k) => k !== key).join(',') || 'none')
}

/* ───────── pages ───────── */

/** The space between two entries, and what a line between two groups adds to it (`dock__items` in desktop.css). */
const BETWEEN = 4, LINE = 13
const length = (groups: (string | undefined)[], item: number) =>
  groups.length * item + Math.max(0, groups.length - 1) * BETWEEN + groups.filter((g, i) => i > 0 && g !== groups[i - 1]).length * LINE

/** The entries in pages, each page in the boxes the dock has (one; two in the bar, one at each side of its middle).
    `boxes`: how long each is; `pager`: what the arrows take from the last one when there is more than one page. */
export function pagesOf<T>(list: T[], groupOf: (e: T) => string | undefined, size: { item: number; boxes: number[]; pager: number }): T[][][] {
  const fits = (part: T[], room: number) => length(part.map(groupOf), size.item) <= room + 0.5
  if (size.boxes.length === 1 && fits(list, size.boxes[0])) return [[list]]
  if (size.boxes.length === 2) {
    // As many at one side as at the other.
    const half = Math.ceil(list.length / 2)
    for (const at of [half, half - 1, half + 1]) if (at >= 0 && fits(list.slice(0, at), size.boxes[0]) && fits(list.slice(at), size.boxes[1])) return [[list.slice(0, at), list.slice(at)]]
  }
  const room = size.boxes.map((b, i) => (i === size.boxes.length - 1 ? b - size.pager : b))
  const pages: T[][][] = []
  let from = 0
  while (from < list.length) {
    const page = room.map((r) => {
      let to = from
      while (to < list.length && fits(list.slice(from, to + 1), r)) to++
      const part = list.slice(from, to)
      from = to
      return part
    })
    // A dock too short for a single entry still shows one at a time.
    if (!page.some((p) => p.length)) page[0] = [list[from++]]
    pages.push(page)
  }
  return pages.length ? pages : [room.map(() => [])]
}
