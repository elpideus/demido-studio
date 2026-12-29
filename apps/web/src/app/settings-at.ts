/* Settings, opened at one of its sections from another screen. */
import type { NavigateFunction } from 'react-router'
import { byId } from '@/ui/pages'

/** Goes to Settings and brings a section into view, once it is drawn: on the desktop, Settings opens as a window of
    its own a moment later, or is out of Demido already and comes to the front there. */
export function showSettings(navigate: NavigateFunction, section: string) {
  navigate('/settings')
  const until = Date.now() + 2000
  const look = () => {
    const el = byId(`set-${section}`)
    if (el) {
      el.scrollIntoView({ block: 'start' })
      if (el.ownerDocument !== document) el.ownerDocument.defaultView?.focus()
    } else if (Date.now() < until) setTimeout(look, 50)
  }
  setTimeout(look, 50)
}
