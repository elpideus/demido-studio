import { useNavigate } from 'react-router'
import type { AppSummary } from '@/data/apps'
import { useSetting } from '@/data/settings'
import { open as openWindow } from '@/desktop/store'

/** Opens an app: on the desktop in a window of its own, so that this one stays; else in place of this screen. */
export function useOpenApp() {
  const desktop = useSetting<boolean>('appearance.desktop', true)
  const navigate = useNavigate()
  return { desktop, open: (app: AppSummary, fresh = false) => { const path = `/apps/${encodeURIComponent(app.id)}`; if (desktop) openWindow(path, { fresh }); else navigate(path) } }
}
