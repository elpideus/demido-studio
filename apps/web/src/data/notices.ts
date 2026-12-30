/* What Demido tells the person, and the notices that went by (DECISIONS I48). What is worth telling, and where it leads,
   is said by the core; here it is shown once, and the list is kept as the core has it. */
import { Mail, MailWarning, PhoneCall, PhoneMissed, TrendingUp, type LucideIcon } from 'lucide-react'
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'
import { useTalk } from './desk'
import { desktopNotices } from './schedules'
import { toast } from './toasts'

export interface Notice { /** Its number; 0 for a call that rings, which is not in the list. */ seq: number; at: number; kind: string; title: string; text: string; /** A place in Demido. */ path: string; /** It still waits for the person. */ waits: boolean }
/** `seen`: the newest one the person saw in the list. `quiet_until`: nothing is shown as it comes until then; 0: it is. */
export interface NoticesNow { notices: Notice[]; seen: number; quiet_until: number }
export interface NoticesChange { seen?: number; clear?: number; take_off?: number; quiet_minutes?: number }

export const useNotices = create<{ now: NoticesNow | null; problem: string | null }>(() => ({ now: null, problem: null }))

type Kind = { glyph: string; /** A sign of its own, in place of one of the states of work. */ icon?: LucideIcon; tone?: 'caution' | 'danger'; /** What its button says. */ open: string }
const KINDS: Record<string, Kind> = {
  question: { glyph: 'task-needs-input', tone: 'caution', open: 'Answer' },
  plan: { glyph: 'task-needs-input', tone: 'caution', open: 'Look at it' },
  schedule: { glyph: 'task-done', open: 'Open' },
  failed: { glyph: 'task-failed', tone: 'danger', open: 'Open' },
  mended: { glyph: 'task-done', open: 'Open' },
  price: { glyph: 'task-done', icon: TrendingUp, open: 'Open the chart' },
  call: { glyph: 'task-needs-input', icon: PhoneCall, tone: 'caution', open: 'Open the chat' },
  missed_call: { glyph: 'task-needs-input', icon: PhoneMissed, open: 'Open the chat' },
  mail: { glyph: 'task-needs-input', icon: Mail, open: 'Read it' },
  mail_out: { glyph: 'task-needs-input', icon: MailWarning, tone: 'caution', open: 'Look at it' },
}
/** How a notice is drawn. One of a kind this window does not know yet still says its words and leads somewhere. */
export const kindOf = (n: Notice): Kind => KINDS[n.kind] ?? { glyph: 'task-done', open: 'Open' }

/** Opens the very thing: a window of the desktop, or the one screen of the classic view. Only a place in Demido. */
export function goTo(path: string) {
  if (!path.startsWith('/')) return
  // The address is that place already while a picture or the talk lies over it: it is gone to all the same.
  if (window.location.hash === `#${path}`) window.dispatchEvent(new HashChangeEvent('hashchange'))
  else window.location.hash = `#${path}`
}

/** What is only shown is in front (`desktop/views.tsx`), and has no address: that of what is behind it stays. The talk is
    beside what it is about, not over it. */
const covered = () => document.querySelector('.win[data-front] .view:not([data-kind="demido"]), [role="dialog"] .view') !== null

/** Whether the person is looking at the place itself: there it is shown already. */
function looksAt(path: string): boolean {
  if (document.hidden || !document.hasFocus()) return false
  const talk = useTalk.getState()
  return (window.location.hash === `#${path}` && !covered()) || (talk.open && path === `/sessions/${talk.session}`)
}

/** Shows one as it comes: here, and on the computer's desktop while this window is behind others and the person wants it
    (in the desktop app, the app does that). */
function show(n: Notice) {
  if (looksAt(n.path)) return
  const { glyph, icon, open } = kindOf(n)
  // A call rings in the window already, with its own card.
  if (n.kind !== 'call') toast(n.text || n.title, { label: open, run: () => goTo(n.path) }, glyph, icon, n.text ? n.title : undefined)
  if (desktopNotices() !== 'on' || !document.hidden) return
  try {
    const box = new Notification(n.title || 'Demido', { body: n.text, tag: `demido-${n.kind}-${n.path}` })
    box.onclick = () => { window.focus(); goTo(n.path); box.close() }
  } catch { /* The browser shows none: it is in the list. */ }
}

let quietEnds: ReturnType<typeof setTimeout> | null = null
const put = (now: NoticesNow) => {
  useNotices.setState({ now, problem: null })
  if (quietEnds) clearTimeout(quietEnds)
  // The silence ends by itself, also here. A longer wait than a timer can hold is looked at again on the way.
  quietEnds = now.quiet_until > Date.now() ? setTimeout(() => void read(), Math.min(now.quiet_until - Date.now() + 500, 2_000_000_000)) : null
}
async function read() {
  try { put(await coreGet<NoticesNow>('/notices')) } catch (e) { useNotices.setState({ problem: (e as Error).message }) }
}
let later: ReturnType<typeof setTimeout> | null = null
/** Read again, once for many pieces of news that come together. */
const again = () => { later ??= setTimeout(() => { later = null; void read() }, 250) }

export async function changeNotices(change: NoticesChange): Promise<void> {
  try { put(await coreSend<NoticesNow>('PUT', '/notices', change)) } catch (e) { toast(`The notices were not changed. ${(e as Error).message}`, undefined, 'task-failed') }
}

let listening = false
/** Started once, when the window finds a core. */
export function startNotices() {
  if (listening) return
  listening = true
  void read()
  onCoreEvent('notice.new', (e) => {
    const { quiet, ...n } = e.data as unknown as Notice & { quiet: boolean }
    if (!quiet) show(n)
    again()
  })
  // A question answered waits no longer; what is done with the list in another window is done here too.
  for (const kind of ['permission.answered', 'plan.answered', 'session.deleted', 'notices.cleared', 'notices.taken_off', 'notices.seen', 'notices.quiet']) onCoreEvent(kind, again)
  onMissed(again)
}

/** Minutes from now until eight in the morning, today's or tomorrow's. */
export function untilMorning(now = new Date()): number {
  const eight = new Date(now)
  eight.setHours(8, 0, 0, 0)
  if (eight.getTime() - now.getTime() < 60 * 60_000) eight.setDate(eight.getDate() + 1)
  return Math.ceil((eight.getTime() - now.getTime()) / 60_000)
}
