/* What the window follows of the core from the moment one has answered: its settings, and the models, the sessions and
   the schedules with their news. */
import { look } from './core'
import { startHub } from './hub'
import { startLocal } from './local-models'
import { startOwnServers } from './own-servers'
import { startProviders } from './providers'
import { startSessions } from './real-sessions'
import { startAlerts, startSchedules } from './schedules'
import { followSettings, forgetSettings } from './settings'
import { startSight } from './sight'

let started: Promise<void> | null = null
/** Waits for the core, once per visit, then follows it. */
export function startCore(): Promise<void> {
  started ??= (async () => {
    const core = await look()
    if (core.state !== 'ready') return forgetSettings()
    await followSettings()
    startLocal()
    startSight()
    startHub()
    startProviders()
    startOwnServers()
    startSessions()
    startSchedules()
    startAlerts()
  })()
  return started
}
