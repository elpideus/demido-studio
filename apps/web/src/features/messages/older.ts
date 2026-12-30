/* The older messages of a chat that are shown above the core's list of the newest. That list says nothing of them, so what
   changed in one (an edit, a deletion, a star of the person's own) is read again by its id. */
import { known, shownKeys } from '@/data/read'
import type { Line } from './chat'
import { joined } from './gaps'

/** What changed in each list shown and was not read yet: messages by their ids, or any of them. */
const stale = new Map<string, Set<string> | 'all'>()
/** As many as the core takes at once. */
const AT_ONCE = 200

function mark(key: string, ids: string[] | 'all') {
  const was = stale.get(key)
  if (ids === 'all' || was === 'all') stale.set(key, 'all')
  else if (ids.length) stale.set(key, new Set([...(was ?? []), ...ids]))
}

/** Something happened to messages of a chat: `lists` is what its lists' keys start with. A receipt names none: it is of
    those the person sent that were not read yet. */
export function changedHere(lists: string, what: { changed?: unknown; receipt?: unknown }) {
  for (const key of shownKeys(lists)) {
    if (typeof what.changed === 'string') mark(key, what.changed === 'all' ? 'all' : [what.changed])
    else if (what.receipt) mark(key, (known<Line[]>(key) ?? []).filter((l) => l.mine && l.state !== 'read' && l.state !== 'played').map((l) => l.id))
  }
}

/** A list as it is now: the newest, under the older ones shown already, with what changed in those. */
export async function linesNow(key: string, ask: (more?: Record<string, string>) => Promise<Line[]>): Promise<Line[]> {
  const what = stale.get(key)
  stale.delete(key)
  try {
    const now = await ask()
    const fresh = new Map<string, Line>()
    const asked = new Set<string>()
    if (what) {
      const older = joined(known<Line[]>(key), now).slice(0, now.length ? -now.length : undefined)
      for (const l of older) if (what === 'all' || what.has(l.id)) asked.add(l.id)
      const ids = [...asked]
      const parts = Array.from({ length: Math.ceil(ids.length / AT_ONCE) }, (_, i) => ids.slice(i * AT_ONCE, (i + 1) * AT_ONCE))
      for (const got of await Promise.all(parts.map((p) => ask({ ids: p.join(',') })))) for (const l of got) fresh.set(l.id, l)
    }
    const all = joined(known<Line[]>(key), now)
    if (!asked.size) return all
    // Where messages are missing after one is known here only. One the core does not have any more is gone.
    return all.flatMap((l) => (asked.has(l.id) ? (fresh.has(l.id) ? [{ ...fresh.get(l.id)!, ...(l.gap ? { gap: true } : {}) }] : []) : [l]))
  } catch (e) {
    if (what) mark(key, what === 'all' ? 'all' : [...what])
    throw e
  }
}
