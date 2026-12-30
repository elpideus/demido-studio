/* The short notices at the edge of the window: what was done, what failed, what wants the person. */
import type { LucideIcon } from 'lucide-react'
import { create } from 'zustand'
import { announce } from './announce'

export interface Toast {
  id: string
  /** What it is about, on a line of its own over the words. */
  title?: string
  text: string
  /** On its way out: shown leaving for a moment, then gone. */
  leaving?: boolean
  action?: { label: string; run: () => void }
  glyph?: string
  /** A sign of its own, in place of the glyph. */
  icon?: LucideIcon
}

export const useToasts = create<{ toasts: Toast[] }>(() => ({ toasts: [] }))
const get = useToasts.getState
const set = useToasts.setState
let made = 0

/* A notice goes by itself after a few seconds, unless the pointer or the keyboard is on it. One that says something
   failed stays until it is closed: whoever looked away would never know. The same failure again takes the place of the
   first one rather than piling up. */
export const isFailure = (t: Toast) => t.glyph === 'task-failed' || t.glyph === 'model-error'
const going = new Map<string, { timer: ReturnType<typeof setTimeout> | null; left: number; since: number }>()
let held = false

/** Gives its id, for `dismissToast` once what it says is no longer so. `lasts`: for how long it is there, in milliseconds, where
    that is not simply long enough to read it. */
export function toast(text: string, action?: Toast['action'], glyph?: string, icon?: LucideIcon, title?: string, lasts?: number): string {
  const t: Toast = { id: `toast-${made++}`, title, text, action, glyph, icon }
  if (isFailure(t)) {
    set({ toasts: [...get().toasts.filter((x) => !(isFailure(x) && x.text === text && x.title === title)), t] })
    return t.id
  }
  const others = get().toasts
  // Of those that go by themselves, the newest three are enough at once.
  const old = others.filter((x) => !isFailure(x)).slice(0, -2)
  for (const x of old) letGo(x.id)
  set({ toasts: [...others.filter((x) => !old.includes(x)), t] })
  announce(title ? `${title}: ${text}` : text)
  going.set(t.id, { timer: null, left: lasts ?? (action ? 9000 : 4200), since: 0 })
  if (!held) run(t.id)
  return t.id
}
function run(toastId: string) {
  const g = going.get(toastId)
  if (!g || g.timer) return
  g.since = Date.now()
  g.timer = setTimeout(() => dismissToast(toastId), g.left)
}
function letGo(toastId: string) {
  const g = going.get(toastId)
  if (g?.timer) clearTimeout(g.timer)
  going.delete(toastId)
}
/** While someone is on the notices, none of them goes. */
export function holdToasts(on: boolean) {
  if (held === on) return
  held = on
  for (const [toastId, g] of going) {
    if (!on) { run(toastId); continue }
    if (!g.timer) continue
    clearTimeout(g.timer)
    g.timer = null
    // Time enough to read on after leaving it, too.
    g.left = Math.max(1500, g.left - (Date.now() - g.since))
  }
}
export function dismissToast(toastId: string) {
  letGo(toastId)
  if (!get().toasts.some((t) => t.id === toastId && !t.leaving)) return
  set({ toasts: get().toasts.map((t) => (t.id === toastId ? { ...t, leaving: true } : t)) })
  setTimeout(() => set({ toasts: get().toasts.filter((t) => t.id !== toastId) }), 180)
}
