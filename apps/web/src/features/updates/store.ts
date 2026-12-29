/* What the core knows of its own updates, followed while the window is open, and what can be asked of it. */
import { create } from 'zustand'
import { awaitVersion } from '@/app/absence'
import { coreGet, coreSend, onCoreEvent, onMissed } from '@/data/core'
import { toast } from '@/data/toasts'
import { versionName } from './words'

export interface Offer { version: string; notes: string; date: string | null; prerelease: boolean; page: string; installable: boolean }
export interface Installing { version: string; step: 'downloading' | 'checking' | 'unpacking' | 'trying' | 'waiting' | 'replacing' | 'restarting'; done: number; total: number }
export interface UpdatesNow {
  version: string; channel: 'stable' | 'beta'; check: boolean; auto: boolean
  /** Who updates this Demido. */
  how: 'itself' | 'desktop' | 'development' | 'unsigned' | 'elsewhere'
  why_not: string | null
  checking: boolean; checked_at: number | null; offered: Offer | null; installing: Installing | null; problem: string | null
  /** The version before the last update, to go back to. `loses_since`: it gets the database as it was then. */
  before: { version: string; loses_since: number | null } | null
  /** A session is being answered: an update waits for that. */
  answering: boolean
}

export const useUpdates = create<{ now: UpdatesNow | null; error: string | null }>(() => ({ now: null, error: null }))
export async function readUpdates() {
  try { useUpdates.setState({ now: await coreGet<UpdatesNow>('/updates'), error: null }) } catch (e) { useUpdates.setState({ error: (e as Error).message }) }
}
let watching = false
/** Reads the core's state once, and again whenever it changes. */
export function watchUpdates() {
  if (watching) return
  watching = true
  void readUpdates()
  for (const kind of ['updates.changed', 'updates.checked', 'updates.installed', 'updates.install_failed', 'updates.went_back', 'setting.changed']) onCoreEvent(kind, () => void readUpdates())
  // It ended while this window was away, or with the person elsewhere in it.
  onCoreEvent('updates.went_back', (e) => {
    const version = versionName(String(e.data.version ?? ''))
    if (e.data.problem) toast(`Version ${version} did not come up, and the version before is back. Updates says why.`, undefined, 'task-failed')
    else toast(`Demido went back from version ${version}.`, undefined, 'task-done')
  })
  onMissed(() => void readUpdates())
}
export async function checkNow() {
  try { useUpdates.setState({ now: await coreSend<UpdatesNow>('POST', '/updates/check') }) } catch (e) { toast(`Could not look for updates. ${(e as Error).message}`, undefined, 'task-failed') }
}
/** Starts it. Demido goes away for a moment then, which is said wherever one is, and this window loads itself again as
    the new version (app/absence.ts). `now`: what is being answered is not waited for. */
export const install = (version: string, now = false) => change('/updates/install', version, now, 'Not installed.')
/** Starts the version before again, in the same way. */
export const goBack = (version: string, now = false) => change('/updates/back', version, now, 'Demido did not go back.')

async function change(path: string, version: string, now: boolean, not: string) {
  awaitVersion(version)
  try {
    useUpdates.setState({ now: await coreSend<UpdatesNow>('POST', path, { now }) })
  } catch (e) {
    toast(`${not} ${(e as Error).message}`, undefined, 'task-failed')
    void readUpdates()
  }
}
