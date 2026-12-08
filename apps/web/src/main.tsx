import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { HashRouter } from 'react-router'
import '@brand/css/demido.css'
import './styles/app.css'
import { App } from './app/App'
import { Desktop } from './desktop/Desktop'
import { setting, useStore } from './data/store'
import { watchLook } from './desktop/themes'
import { begin } from './app/swap'

// A part of the window that is loaded when first needed (the editor, a chart) can be gone: the core was updated
// while this window stayed open, and its files have new names. The window then loads the new build once,
// instead of showing nothing. Not twice within a minute, so a part that is truly missing does not loop.
window.addEventListener('vite:preloadError', (event) => {
  let last = 0
  try { last = Number(sessionStorage.getItem('demido.reloadedForParts') ?? 0) } catch { /* no storage: reload anyway */ }
  if (Date.now() - last < 60_000) return
  try { sessionStorage.setItem('demido.reloadedForParts', String(Date.now())) } catch { /* as above */ }
  event.preventDefault()
  window.location.reload()
})

// The desktop of windows (research note 44), or the screens beside the rail. Read once, before anything is drawn: the
// two are laid out differently from the top, so changing it starts the window again.
const desktop = setting<boolean>('appearance.desktop', true)
useStore.subscribe((s, before) => {
  const now = (s.settings['appearance.desktop'] as boolean | undefined) ?? true
  if (s.settings['appearance.desktop'] !== before.settings['appearance.desktop'] && now !== desktop) window.location.reload()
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
