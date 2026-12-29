/* What is open fills its own part of the details at the right: the panel stands beside it in the screen, and what is in it is
   known only by what is open (the lines of a text, the size of a picture). So the panel gives a place, and what is open draws
   into it. Shut, there is no place, and nothing is drawn. */
import { createContext, useContext, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { useScreen } from '@/ui/screen'

export const DetailsSlot = createContext<HTMLElement | null>(null)

export function InDetails({ children }: { children: ReactNode }) {
  const el = useContext(DetailsSlot)
  const { details, size } = useScreen()
  if (!el) return null
  // Keys pressed in here are heard by what draws it, not by the panel around it: Escape shuts the panel from here too.
  return createPortal(
    <div className="in-details" onKeyDown={(e) => { if (e.key === 'Escape' && size !== 'wide' && details?.open && !e.defaultPrevented) { e.preventDefault(); details.toggle() } }}>{children}</div>,
    el,
  )
}
