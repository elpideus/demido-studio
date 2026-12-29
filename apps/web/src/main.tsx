import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { HashRouter } from 'react-router'
import '@brand/css/demido.css'
import './styles/app.css'
import './styles/screen.css'
import { App } from './app/App'
import { Desktop } from './desktop/Desktop'
import { whenFull } from './data/drafts'
import { setting, useSettings } from './data/settings'
import { toast } from './data/toasts'
import { watchLook } from './desktop/themes'
import { begin } from './app/swap'
import { partMissing } from './app/reload'

window.addEventListener('vite:preloadError', () => void partMissing())

whenFull((text) => toast(text, undefined, 'task-failed'))

// The desktop of windows (research note 44), or the screens beside the rail. Read once, before anything is drawn: the
// two are laid out differently from the top, so changing it starts the window again.
const desktop = setting<boolean>('appearance.desktop', true)
useSettings.subscribe((s, before) => {
  const now = (s.own['appearance.desktop'] as boolean | undefined) ?? true
  if (s.own['appearance.desktop'] !== before.own['appearance.desktop'] && now !== desktop) window.location.reload()
})

// The person's changes to the window (DECISIONS I21), before it is first drawn: what they changed is there from the
// start. Not at /demido/, Demido's own window.
await begin()

// The theme (DECISIONS I7), in both: its tokens are Demido's look, and its layout the desktop's shape.
watchLook()

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    {desktop ? (
      <Desktop />
    ) : (
      <HashRouter>
        <App />
      </HashRouter>
    )}
  </StrictMode>,
)
