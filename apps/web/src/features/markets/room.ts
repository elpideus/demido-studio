/* How much room a bar has, in rem: what does not fit is folded away by it, not by the window's width. */
import { useLayoutEffect, useRef, useState } from 'react'

/** Without a size yet (and in tests) there is all the room there can be: everything is shown. */
export function useRoom<T extends HTMLElement>() {
  const ref = useRef<T>(null)
  const [room, setRoom] = useState({ w: Infinity, h: Infinity })
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const look = () => {
      const rem = parseFloat(getComputedStyle(el.ownerDocument.documentElement).fontSize) || 16
      if (el.clientWidth) setRoom({ w: el.clientWidth / rem, h: el.clientHeight / rem })
    }
    look()
    const seen = new ResizeObserver(look)
    seen.observe(el)
    return () => seen.disconnect()
  }, [])
  return [ref, room] as const
}
