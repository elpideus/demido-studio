/* An app carried to the dock, from another place on it or from the launcher (DECISIONS I29). The dock shows it where it
   would be put, while it is carried; let go anywhere else, nothing changes. For a mouse or a pen: a finger scrolls, and has
   "Move earlier" and "Move later" in the app's menu. */
import type { PointerEvent as ReactPointerEvent } from 'react'
import { create } from 'zustand'
import type { LucideIcon } from 'lucide-react'
import { Icon } from '@/ui'

/** `at`: the entry it is over and the side of it, or the end of the dock; null while it is not over the dock. */
export const useCarried = create<{ key: string | null; icon: LucideIcon | null; x: number; y: number; at: { key: string; after: boolean } | 'end' | null }>(() => ({ key: null, icon: null, x: 0, y: 0, at: null }))

export function carry(e: ReactPointerEvent<HTMLElement>, key: string, icon: LucideIcon, onDrop: (at: { key: string; after: boolean } | 'end') => void, onLeave?: () => void) {
  if (e.button !== 0 || e.pointerType === 'touch') return
  const x0 = e.clientX, y0 = e.clientY
  let on = false, turn: ReturnType<typeof setTimeout> | null = null
  const stopTurn = () => { if (turn) clearTimeout(turn); turn = null }
  const move = (ev: PointerEvent) => {
    if (!on) {
      if (Math.hypot(ev.clientX - x0, ev.clientY - y0) < 6) return
      on = true
      document.documentElement.dataset.carrying = ''
      onLeave?.()
    }
    const under = document.elementFromPoint(ev.clientX, ev.clientY)
    const entry = under?.closest<HTMLElement>('.dock [data-key]'), dock = under?.closest('.dock')
    // Held over an arrow, the pages turn.
    const arrow = under?.closest<HTMLButtonElement>('.dock__pager button')
    if (arrow && !turn) turn = setTimeout(() => { turn = null; arrow.click() }, 450)
    if (!arrow) stopTurn()
    let at: { key: string; after: boolean } | 'end' | null = dock ? (arrow ? null : 'end') : null
    if (entry) {
      const r = entry.getBoundingClientRect(), across = getComputedStyle(entry.closest('.dock__items')!).flexDirection === 'row'
      at = entry.dataset.key === key ? useCarried.getState().at : { key: entry.dataset.key!, after: across ? ev.clientX > r.left + r.width / 2 : ev.clientY > r.top + r.height / 2 }
    }
    useCarried.setState({ key, icon, x: ev.clientX, y: ev.clientY, at })
  }
  const done = (drop: boolean) => {
    window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up); window.removeEventListener('pointercancel', cancel); window.removeEventListener('keydown', esc, true)
    stopTurn()
    if (!on) return
    delete document.documentElement.dataset.carrying
    // The press that ends it is not a press on what is under it.
    const quiet = (c: MouseEvent) => { c.preventDefault(); c.stopPropagation() }
    window.addEventListener('click', quiet, true)
    setTimeout(() => window.removeEventListener('click', quiet, true), 0)
    const at = useCarried.getState().at
    useCarried.setState({ key: null, icon: null, at: null })
    if (drop && at) onDrop(at)
  }
  const up = () => done(true), cancel = () => done(false)
  const esc = (k: KeyboardEvent) => { if (k.key === 'Escape' && on) { k.preventDefault(); k.stopPropagation(); done(false) } }
  window.addEventListener('pointermove', move); window.addEventListener('pointerup', up); window.addEventListener('pointercancel', cancel); window.addEventListener('keydown', esc, true)
}

export function Carried() {
  const { key, icon, x, y } = useCarried()
  return key && icon ? <span className="carried" style={{ left: x, top: y }} aria-hidden="true"><Icon icon={icon} size="lg" /></span> : null
}
