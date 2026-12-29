/* The keyboard goes where the front window is.

   A window comes to the front by a key, by the dock, or because the one before it was closed; the element with the
   keyboard would stay in the window behind, and what is typed would go there unseen. So a window that comes to the
   front takes the keyboard: the element last used in it, or else the window itself, whose name a screen reader says. */
import { useEffect, useRef, type FocusEvent, type PointerEvent, type RefObject } from 'react'

/** What keeps the keyboard while it is open, over every window; and the box to ask Demido in, which is beside them. */
const OVER = '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], [data-ct], [data-askbox], .desk__notice'
/** A menu that brought the window forward gives the keyboard back to where it was opened, a moment after. */
const SETTLED_MS = 800

export function useKeyboardInFront(box: RefObject<HTMLElement | null>, front: boolean) {
  const last = useRef<HTMLElement | null>(null)
  /** Brought forward by a press inside it: the browser has put the keyboard where the press was. */
  const pressed = useRef(false)
  useEffect(() => {
    const inside = pressed.current
    pressed.current = false
    const el = box.current
    if (!front || !el) return
    const doc = el.ownerDocument
    const settle = (): boolean => {
      const at = doc.activeElement
      if (el.contains(at)) return true
      if (at?.closest(OVER) && !at.closest('.win')) return false
      if (!inside && last.current?.isConnected) last.current.focus({ preventScroll: true })
      if (!el.contains(doc.activeElement)) el.focus({ preventScroll: true })
      return true
    }
    // After the press that did it has had its own effect.
    const timers = [setTimeout(() => { if (!settle()) { doc.addEventListener('focusin', later); timers.push(setTimeout(stop, SETTLED_MS)) } })]
    const later = () => { timers.push(setTimeout(() => { if (settle()) doc.removeEventListener('focusin', later) })) }
    const stop = () => { doc.removeEventListener('focusin', later); if (doc.activeElement === doc.body) settle() }
    return () => { timers.forEach(clearTimeout); doc.removeEventListener('focusin', later) }
  }, [front, box])
  return {
    onFocus: (e: FocusEvent<HTMLElement>) => {
      // Not a button of the title bar, and not a dialog of this window's, which is drawn elsewhere.
      if (e.target !== e.currentTarget && e.currentTarget.contains(e.target) && !e.target.closest('.win__bar')) last.current = e.target
    },
    /** A press on the title bar brings back what was used last, as any desktop does; with a finger that would open the
        keyboard of a phone, which nobody asked for. */
    onPress: (e: PointerEvent<HTMLElement>) => { if (!front) pressed.current = e.pointerType === 'touch' || !(e.target as Element).closest('.win__bar') },
  }
}
