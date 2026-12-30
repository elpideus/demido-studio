/* The keyboard's rules, in one place: which press sends, and which window a press is for. */
import { useEffect, useRef, type MouseEvent, type RefObject } from 'react'

/** Whether this key press sends what is typed: Enter, without Shift, and not the Enter that ends a word being composed
    (Japanese, Chinese and Korean are typed so, and that Enter belongs to the word). Safari says the word has ended just
    before that Enter, and gives it the key code 229. */
export function isSend(e: { key: string; shiftKey: boolean; nativeEvent?: { isComposing?: boolean }; isComposing?: boolean; keyCode?: number }): boolean {
  return e.key === 'Enter' && !e.shiftKey && !(e.nativeEvent?.isComposing ?? e.isComposing) && e.keyCode !== 229
}

/** Whether a press or a right click was made with the keyboard: Enter or Space on a button, the menu key, Shift+F10. A
    browser gives such a right click a place too, so its place does not tell. */
export const byKey = (e: MouseEvent) => (e.type === 'contextmenu' ? e.button !== 2 && !(e.nativeEvent as PointerEvent).pointerType : e.detail === 0)

/** The window of the desktop this is drawn in; `null` in the classic layout, and in a window taken out of Demido. */
const windowOf = (el: Element | null) => el?.closest('.win') ?? null

/** Whether the window this is drawn in is the one in front, so that it may take the keyboard. */
export function inFront(el: Element | null): boolean {
  const win = windowOf(el)
  return Boolean(el) && (!win || win.hasAttribute('data-front'))
}

/** Keys for a whole screen (Escape leaves the voice, the arrows turn a story): heard wherever the keyboard is in that
    screen's own window, and nowhere else. Another window of the desktop has its own Escape, and a window taken out of
    Demido is another document. `press` is not called for a key something inside has used already. */
export function useKeysHere(here: RefObject<Element | null>, on: boolean, press: (e: KeyboardEvent) => void) {
  const now = useRef(press)
  now.current = press
  useEffect(() => {
    const el = here.current
    if (!on || !el) return
    const doc = el.ownerDocument
    const heard = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing) return
      const at = e.target as Element | null
      // With the keyboard nowhere, a press is for the window in front.
      const nowhere = !at || at === doc.body || at === doc.documentElement
      const win = windowOf(el)
      if (nowhere ? inFront(el) : win ? win.contains(at) : doc.contains(at) && !windowOf(at)) now.current(e)
    }
    doc.addEventListener('keydown', heard)
    return () => doc.removeEventListener('keydown', heard)
  }, [here, on])
}

/** The keys that are Demido's own, with Ctrl (or Cmd): alone, with Shift, with Alt. */
export const DESKTOPS = { alone: ['j', 'k', ','], shift: ['j', 'e', 'o'], alt: ['arrowleft', 'arrowright', 'arrowup', 'arrowdown', 'd', 'p', 'w', '`', 'tab'] }
/** Whether a key is Demido's own wherever the keyboard is: the search, asking, Settings, what is pointed at, the windows
    (`Desktop.tsx` has what each does). What takes every key for itself, as a web page does, leaves these. */
export function isDesktops(e: { key: string; ctrlKey: boolean; metaKey: boolean; altKey: boolean; shiftKey: boolean; getModifierState?: (key: 'AltGraph') => boolean }): boolean {
  // AltGr is said as Ctrl and Alt, and writes a letter.
  if (!(e.ctrlKey || e.metaKey) || e.getModifierState?.('AltGraph')) return false
  return DESKTOPS[e.altKey ? 'alt' : e.shiftKey ? 'shift' : 'alone'].includes(e.key.toLowerCase())
}

/** One of Demido's own keys, pressed in a frame that runs what somebody else wrote, as the frame tells it: pressed here. Only
    those keys, only where the keyboard is in that frame, and only just after the person pressed something: what runs in it
    cannot press them itself. */
export function pressedIn(frame: HTMLIFrameElement, said: unknown): void {
  const k = (said ?? {}) as Record<string, unknown>
  const pressed = { key: String(k.key ?? ''), ctrlKey: Boolean(k.ctrlKey), metaKey: Boolean(k.metaKey), altKey: Boolean(k.altKey), shiftKey: Boolean(k.shiftKey) }
  const doc = frame.ownerDocument
  if (isDesktops(pressed) && doc.activeElement === frame && doc.defaultView?.navigator.userActivation?.isActive !== false) frame.dispatchEvent(new KeyboardEvent('keydown', { ...pressed, bubbles: true, cancelable: true }))
}

/** Whether a key press was made in a field: a letter typed, not a command. (Not by `instanceof`: a window taken out of
    Demido has elements of its own kind.) */
export const inField = (e: { target: EventTarget | null }) => Boolean((e.target as Element | null)?.closest?.('input, textarea, select, [contenteditable="true"], .lb__view'))
