/* Muting for a time (DECISIONS G63): each service's own times, as its own app offers them. The service is told until when,
   so it ends on all the person's devices together. */
import { createElement } from 'react'
import { BellOff, BellRing } from 'lucide-react'
import { Icon, type MenuEntry } from '@/ui'
import { moment } from '@/ui/format'

const MINUTE = 60_000, HOUR = 60 * MINUTE, DAY = 24 * HOUR
/** Always: until the person says otherwise. */
export const ALWAYS = -1
const TIMES: Record<string, [string, number][]> = {
  whatsapp: [['For 8 hours', 8 * HOUR], ['For a week', 7 * DAY], ['Always', ALWAYS]],
  telegram: [['For an hour', HOUR], ['For 8 hours', 8 * HOUR], ['For a day', DAY], ['For 3 days', 3 * DAY], ['Always', ALWAYS]],
  discord: [['For 15 minutes', 15 * MINUTE], ['For an hour', HOUR], ['For 3 hours', 3 * HOUR], ['For 8 hours', 8 * HOUR], ['For a day', DAY], ['Until I turn it on again', ALWAYS]],
}

/** Whether something is muted now. A time that has passed no longer counts, before its service says so too. */
export const mutedNow = (until: number | null | undefined, now = Date.now()) => until === ALWAYS || (until ?? 0) > now
/** Until when it is muted, for a line of its own. */
export const mutedFor = (until: number) => (until === ALWAYS ? 'Always' : `Until ${moment(until, true)}`)

/** What a menu offers: the times to mute for, or an end to it. `set` is given until when: 0 ends it. */
export function muteEntry(service: string, until: number, set: (until: number) => void, what = 'Mute'): MenuEntry {
  if (mutedNow(until)) return { label: what.replace(/^Mute/, 'Unmute'), hint: mutedFor(until), lead: createElement(Icon, { icon: BellRing, size: 'sm' }), onSelect: () => set(0) }
  return { kind: 'more', label: what, lead: createElement(Icon, { icon: BellOff, size: 'sm' }), items: (TIMES[service] ?? TIMES.whatsapp!).map(([label, ms]) => ({ label, onSelect: () => set(ms === ALWAYS ? ALWAYS : Date.now() + ms) })) }
}
