/* Version and updates (DECISIONS F10 to F13, F21 to F23). The version is always on screen, at the foot of the navigation,
   with a dot when a newer one is offered; the screen (page.tsx) holds the rest. */
import { useContext, useEffect } from 'react'
import { NavLink, useNavigate } from 'react-router'
import { RefreshCw } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { Button, RailSide, Tip } from '@/ui'
import { UpdatesPage } from './page'
import { useUpdates, watchUpdates } from './store'
import { versionName } from './words'

/** This build's version, when the core has not said yet. */
export const VERSION = '0.1.0'

/** The version, at the foot of the navigation. One press from the Updates screen. */
function RailVersion() {
  useEffect(watchUpdates, [])
  const now = useUpdates((s) => s.now)
  const version = versionName(now?.version ?? VERSION)
  const next = now?.offered && versionName(now.offered.version)
  return (
    <Tip side={useContext(RailSide)} label={next ? `Version ${next} is there` : `Demido Studio ${version}`}>
      <NavLink to="/updates" className="app-rail__version" aria-label={`Demido Studio ${version}${next ? `, version ${next} is there` : ''}`}>
        {/* A pre-release's name (0.1.0-rehearsal.9) is wider than the dock: the dock shows its version, the tip all of it. */}
        <span className="d-mono">{version.split('-')[0]}</span>
        {next && <span className="app-rail__dot" />}
      </NavLink>
    </Tip>
  )
}

function OpenUpdates() {
  const navigate = useNavigate()
  return <Button onClick={() => navigate('/updates')}>Open Updates</Button>
}

export const feature: Feature = {
  id: 'updates', title: 'Updates', icon: RefreshCw, group: 'system', order: 6, path: 'updates', Page: UpdatesPage,
  // No entry of its own among the screens: the version at the foot of the navigation leads here.
  nav: [],
  rail: RailVersion,
  settings: [
    {
      id: 'updates', title: 'Updates', order: 9,
      settings: [
        'updates.check', 'updates.auto', 'updates.channel',
        { id: 'updates.open', type: 'custom', label: 'This version', desc: 'What is newer, what is new in it, and the other parts are on the Updates screen.', Control: OpenUpdates },
      ],
    },
  ],
}
