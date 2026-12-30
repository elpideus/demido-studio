/* A rectangle drawn with the pointer, from where nothing is: what it touches is chosen, as in every file manager. With Ctrl or
   Shift, what was chosen before stays. The rows and the pictures out of view are touched too: where each stands is known from its
   number, not from what is drawn. */
import { useEffect, useRef, type RefObject } from 'react'
import { remOf } from '@/ui/room'
import type { FileRow } from './listing'
import type { Chosen } from './rows'

/** What a rectangle touches in a list whose things all have one size, by their numbers. All in points, from the list's corner. */
export function touched(r: { left: number; top: number; right: number; bottom: number }, of: { count: number; cols: number; wide: number; high: number }): number[] {
  const out: number[] = []
  if (r.right < 0 || r.left > of.wide * of.cols) return out
  const last = Math.ceil(of.count / of.cols) - 1
  for (let line = Math.max(0, Math.floor(r.top / of.high)); line <= Math.min(last, Math.floor(r.bottom / of.high)); line++) {
    for (let col = Math.max(0, Math.floor(r.left / of.wide)); col <= Math.min(of.cols - 1, Math.floor(r.right / of.wide)); col++) {
      const i = line * of.cols + col
      if (i < of.count) out.push(i)
    }
  }
  return out
}

/** `marker`: something inside what scrolls the list. */
export function useBand(marker: RefObject<HTMLElement | null>, rows: FileRow[], chosen: Chosen, off: boolean) {
  const now = useRef({ rows, chosen })
  now.current = { rows, chosen }
  useEffect(() => {
    const around = marker.current?.closest<HTMLElement>('.files__scroll')
    if (!around || off) return
    let end: (() => void) | null = null
    const begin = (e: PointerEvent) => {
      const on = e.target as Element, list = around.querySelector<HTMLElement>('.rows, .files__tiles')
      if (e.button !== 0 || e.pointerType === 'touch' || !list || on.closest('.rows__row, .files__tile, button, input, [role="menu"]')) return
      const face = around.getBoundingClientRect()
      // The bar it is scrolled by is not an empty spot.
      if (e.clientX - face.left > around.clientWidth) return
      const from = { x: e.clientX - face.left + around.scrollLeft, y: e.clientY - face.top + around.scrollTop }
      const before = e.ctrlKey || e.metaKey || e.shiftKey ? [...now.current.chosen.keys] : []
      const tiles = list.classList.contains('files__tiles'), cols = tiles ? Number(list.dataset.cols) || 1 : 1, rem = remOf(list)
      const high = tiles ? Number(list.dataset.line) * rem : (parseFloat(list.style.getPropertyValue('--rows-high')) || 1.875) * rem
      const corner = list.getBoundingClientRect(), left = corner.left - face.left + around.scrollLeft, top = corner.top - face.top + around.scrollTop
      let band: HTMLElement | null = null, at = { x: e.clientX, y: e.clientY }, said = '', timer: number | undefined
      const draw = () => {
        const x = at.x - face.left + around.scrollLeft, y = Math.min(around.scrollHeight, at.y - face.top + around.scrollTop)
        if (!band && Math.hypot(x - from.x, y - from.y) < 5) return
        if (!band) { band = around.ownerDocument.createElement('div'); band.className = 'files__band'; band.setAttribute('aria-hidden', 'true'); around.append(band); list.focus({ preventScroll: true }) }
        const r = { left: Math.min(x, from.x), top: Math.min(y, from.y), right: Math.max(x, from.x), bottom: Math.max(y, from.y) }
        Object.assign(band.style, { left: `${r.left}px`, top: `${r.top}px`, width: `${r.right - r.left}px`, height: `${r.bottom - r.top}px` })
        const hit = touched({ left: r.left - left, top: r.top - top, right: r.right - left, bottom: r.bottom - top }, { count: now.current.rows.length, cols, wide: list.clientWidth / cols, high })
        const keys = [...new Set([...before, ...hit.map((i) => now.current.rows[i]!.key)])], all = keys.join('\u0001')
        if (all !== said) { said = all; now.current.chosen.set(keys) }
      }
      // Held at an edge, the list goes on under it.
      const roll = () => { const by = at.y < face.top + 24 ? -12 : at.y > face.bottom - 24 ? 12 : 0; if (by && band) { around.scrollTop += by; draw() } }
      const move = (ev: PointerEvent) => { at = { x: ev.clientX, y: ev.clientY }; draw(); timer ??= window.setInterval(roll, 16) }
      end = () => {
        window.clearInterval(timer)
        around.removeEventListener('pointermove', move)
        around.removeEventListener('lostpointercapture', end!)
        // The press that ends it is no press on the empty spot, which would let go of all.
        if (band) { const quiet = (ev: Event) => ev.stopPropagation(); around.addEventListener('click', quiet, { capture: true, once: true }); window.setTimeout(() => around.removeEventListener('click', quiet, { capture: true })); band.remove() }
        end = null
      }
      around.setPointerCapture(e.pointerId)
      around.addEventListener('pointermove', move)
      around.addEventListener('lostpointercapture', end)
    }
    around.addEventListener('pointerdown', begin)
    return () => { around.removeEventListener('pointerdown', begin); end?.() }
  }, [marker, off])
}
