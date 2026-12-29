/* A picture, whole at first: larger with the bar, the wheel with Ctrl, "+" and "−", or a double press; then dragged about. */
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react'
import { RotateCw } from 'lucide-react'
import { Button, Icon, Signal, Tip } from '@/ui'
import { STEPS, Zoom } from './zoom'

export function PictureView({ url, name, onSize, onStep }: { url: string; name: string; onSize?: (width: number, height: number) => void; /** The picture before or after it in its folder. */ onStep?: (way: 1 | -1) => void }) {
  const box = useRef<HTMLDivElement>(null)
  const [real, setReal] = useState<{ w: number; h: number } | null>(null)
  const [room, setRoom] = useState({ w: 0, h: 0 })
  /** `null`: whole, in the room there is. */
  const [zoom, setZoom] = useState<number | null>(null)
  const [turn, setTurn] = useState(0)
  const [bad, setBad] = useState(false)
  useEffect(() => {
    const el = box.current
    if (!el) return
    const look = () => setRoom({ w: el.clientWidth, h: el.clientHeight })
    look()
    const seen = new ResizeObserver(look)
    seen.observe(el)
    return () => seen.disconnect()
  }, [])
  const side = turn % 180 !== 0
  const across = real ? (side ? real.h : real.w) : 0, up = real ? (side ? real.w : real.h) : 0
  // A small picture is not blown up to fill the window.
  const fit = real && room.w ? Math.min(1, (room.w - 32) / across, (room.h - 32) / up) : 1
  const at = zoom ?? fit
  /** What stays where it is while the picture grows: the point under the pointer, or the middle. */
  const hold = useRef<{ x: number; y: number; px: number; py: number } | null>(null)
  const to = useCallback((next: number | null, e?: { clientX: number; clientY: number }) => {
    const el = box.current
    if (el) {
      const r = el.getBoundingClientRect(), px = e ? e.clientX - r.left : r.width / 2, py = e ? e.clientY - r.top : r.height / 2
      hold.current = { px, py, x: (el.scrollLeft + px) / Math.max(1, el.scrollWidth), y: (el.scrollTop + py) / Math.max(1, el.scrollHeight) }
    }
    setZoom(next)
  }, [])
  useLayoutEffect(() => {
    const el = box.current, h = hold.current
    if (!el || !h) return
    hold.current = null
    el.scrollLeft = h.x * el.scrollWidth - h.px
    el.scrollTop = h.y * el.scrollHeight - h.py
  }, [at])
  const step = useCallback((way: 1 | -1, e?: { clientX: number; clientY: number }) => {
    const next = way > 0 ? STEPS.find((s) => s > at + 0.01) : STEPS.findLast((s) => s < at - 0.01)
    if (next) to(next, e)
  }, [at, to])
  useEffect(() => {
    const el = box.current
    if (!el) return
    // Not by React: only a listener that is not passive may keep the page from growing as well.
    const wheel = (e: WheelEvent) => { if (e.ctrlKey || e.metaKey) { e.preventDefault(); step(e.deltaY < 0 ? 1 : -1, e) } }
    el.addEventListener('wheel', wheel, { passive: false })
    return () => el.removeEventListener('wheel', wheel)
  }, [step])
  const keys = (e: KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return
    if (e.key === '+' || e.key === '=') step(1)
    else if (e.key === '-') step(-1)
    else if (e.key === '0') to(null)
    else if (e.key === '1') to(1)
    else if (e.key === 'r') setTurn((t) => (t + 90) % 360)
    // Larger than the window, the arrows move it; whole, they go to the next picture.
    else if (onStep && at <= fit + 0.001 && (e.key === 'ArrowRight' || e.key === 'ArrowLeft')) onStep(e.key === 'ArrowRight' ? 1 : -1)
    else return
    e.preventDefault()
  }
  const grab = (e: PointerEvent<HTMLDivElement>) => {
    const el = e.currentTarget
    if (e.button !== 0 || (el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight)) return
    const from = { x: e.clientX + el.scrollLeft, y: e.clientY + el.scrollTop }
    el.setPointerCapture(e.pointerId)
    el.setAttribute('data-held', '')
    const move = (ev: globalThis.PointerEvent) => { el.scrollLeft = from.x - ev.clientX; el.scrollTop = from.y - ev.clientY }
    const end = () => { el.removeEventListener('pointermove', move); el.removeEventListener('lostpointercapture', end); el.removeAttribute('data-held') }
    el.addEventListener('pointermove', move)
    el.addEventListener('lostpointercapture', end)
  }
  if (bad) return <div className="files__preview"><Signal level="caution">{name} could not be shown: it is damaged, or not the kind of picture its name says.</Signal></div>
  return (
    <div className="files__stage">
      <div ref={box} className="files__picture" tabIndex={0} role="group" aria-label={`${name}. Plus and minus change its size.`} data-large={at > fit + 0.001 ? '' : undefined} onKeyDown={keys} onPointerDown={grab} onDoubleClick={(e) => to(zoom === null && fit < 1 ? 1 : zoom === null ? 2 : null, e)}>
        <span className="files__canvas" style={real ? { width: Math.round(across * at), height: Math.round(up * at) } : undefined}>
          <img src={url} alt={name} draggable={false} style={real ? { width: Math.round(real.w * at), height: Math.round(real.h * at), rotate: turn ? `${turn}deg` : undefined } : { visibility: 'hidden' }}
            onLoad={(e) => { const i = e.currentTarget, w = i.naturalWidth || 480, h = i.naturalHeight || 320; setReal({ w, h }); onSize?.(w, h) }} onError={() => setBad(true)} />
        </span>
      </div>
      {real && <Zoom at={at} onStep={step} onWhole={() => to(null)} whole="All of it">
        <Tip label="Turn it"><Button variant="ghost" size="sm" iconOnly aria-label="Turn it" onClick={() => setTurn((t) => (t + 90) % 360)}><Icon icon={RotateCw} size="sm" /></Button></Tip>
      </Zoom>}
    </div>
  )
}
