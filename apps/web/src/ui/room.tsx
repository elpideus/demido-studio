/* Room, in rem, so that larger letters keep theirs: how much of it an element has, and the edge between two parts that the
   person drags. */
import { useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react'
import { setSetting, useSetting } from '@/data/settings'

export const remOf = (el: Element) => parseFloat(getComputedStyle(el.ownerDocument.documentElement).fontSize) || 16

/** Whether something in a row has no room there: it sticks out of itself, or of the row or a row around that one, or it went
    to a line of its own. */
export function tooWide(el: Element): boolean {
  const out = (e: Element) => e.scrollWidth > e.clientWidth + 1
  if (out(el)) return true
  return rowsAround(el).some(([row, at]) => {
    const first = [...row.children].find((c) => c.getClientRects().length)
    return out(row) || Boolean(first && first !== at && at.getBoundingClientRect().top >= first.getBoundingClientRect().bottom)
  })
}
/** The rows an element is in, from the nearest out, each with what of it holds the element. */
export function rowsAround(el: Element): [row: Element, at: Element][] {
  const rows: [Element, Element][] = []
  for (let at = el, row = at.parentElement; row; at = row, row = at.parentElement) {
    const { display, flexDirection } = row.ownerDocument.defaultView!.getComputedStyle(row)
    if (!display.includes('flex') || flexDirection.startsWith('column')) break
    rows.push([row, at])
  }
  return rows
}

/** How much room an element has: what does not fit is folded away by it, not by the window's width. Without a size yet (and
    in tests) there is all the room there can be: everything is shown. */
export function useRoom<T extends HTMLElement>() {
  const ref = useRef<T>(null)
  const [room, setRoom] = useState({ w: Infinity, h: Infinity })
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const look = () => { if (el.clientWidth) { const rem = remOf(el); setRoom({ w: el.clientWidth / rem, h: el.clientHeight / rem }) } }
    look()
    const seen = new ResizeObserver(look)
    seen.observe(el)
    return () => seen.disconnect()
  }, [])
  return [ref, room] as const
}

/** The edge between two parts, beside or above one another: dragged, or moved with the arrows, it makes one larger. A double
    press puts it back. It is drawn inside the part that grows, on the `side` where the other is. The size is kept as
    `saved`, and given to the nearest `on` around it as the CSS variable `sets`. */
export function Edge({ side, saved, sets, on, least, most, usual, label }: {
  side: 'start' | 'end' | 'top' | 'bottom'
  saved: string
  sets: string
  on: string
  least: number
  most: number
  usual: number
  label: string
}) {
  const hold = (rem: number) => Math.min(most, Math.max(least, rem))
  const size = hold(Number(useSetting<number>(saved, usual)) || usual)
  const edge = useRef<HTMLDivElement>(null)
  const high = side === 'top' || side === 'bottom'
  const put = (rem: number) => edge.current?.closest<HTMLElement>(on)?.style.setProperty(sets, `${rem}rem`)
  useLayoutEffect(() => { put(size) }, [size, sets])
  const keep = (rem: number) => { const to = Math.round(hold(rem) * 4) / 4; put(to); setSetting(saved, to === usual ? undefined : to) }
  // As large as it is drawn: a small window may give it less than was asked for.
  const drawn = (el: HTMLElement) => ((high ? el.parentElement?.offsetHeight : el.parentElement?.offsetWidth) ?? 0) / remOf(el) || size
  /** 1 where going right, or down, makes it larger. */
  const way = (el: Element) => (side === 'end' || side === 'bottom' ? 1 : -1) * (!high && getComputedStyle(el).direction === 'rtl' ? -1 : 1)

  const grab = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return
    e.preventDefault()
    e.stopPropagation()
    const el = e.currentTarget, rem = remOf(el), from = high ? e.clientY : e.clientX, was = drawn(el), to = way(el)
    let now = was
    el.setPointerCapture(e.pointerId)
    el.setAttribute('data-held', '')
    const move = (ev: globalThis.PointerEvent) => { now = hold(was + (((high ? ev.clientY : ev.clientX) - from) / rem) * to); put(now) }
    const end = () => {
      el.removeEventListener('pointermove', move)
      el.removeEventListener('lostpointercapture', end)
      el.removeAttribute('data-held')
      if (now !== was) keep(now)
    }
    el.addEventListener('pointermove', move)
    // However the pointer goes, the drag ends with it.
    el.addEventListener('lostpointercapture', end)
  }
  const press = (e: KeyboardEvent<HTMLDivElement>) => {
    const by = e.key === (high ? 'ArrowDown' : 'ArrowRight') ? 1 : e.key === (high ? 'ArrowUp' : 'ArrowLeft') ? -1 : 0
    const to = by ? drawn(e.currentTarget) + by * way(e.currentTarget) : e.key === 'Home' ? least : e.key === 'End' ? most : null
    if (to === null) return
    e.preventDefault()
    keep(to)
  }
  return (
    <div ref={edge} className="d-edge" data-side={side} role="separator" aria-orientation={high ? 'horizontal' : 'vertical'} aria-label={label} tabIndex={0}
      aria-valuenow={Math.round(size)} aria-valuemin={least} aria-valuemax={most} onPointerDown={grab} onKeyDown={press} onDoubleClick={() => keep(usual)} />
  )
}
