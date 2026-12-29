/* What the core knows of its own updates, followed while the window is open, and what can be asked of it. */
import { create } from 'zustand'
import { awaitVersion } from '@/app/absence'
import { coreGet, coreSend, onCoreEvent, onMissed } from '@/data/core'
import { toast } from '@/data/toasts'

export interface Offer { version: string; notes: string; date: string | null; prerelease: boolean; page: string; installable: boolean }
export interface Installing { version: string; step: 'downloading' | 'checking' | 'unpacking' | 'replacing' | 'restarting'; done: number; total: number }
export interface UpdatesNow {
  version: string; channel: 'stable' | 'beta'; check: boolean; auto: boolean
  /** Who updates this Demido. */
  how: 'itself' | 'desktop' | 'development' | 'unsigned' | 'elsewhere'
  why_not: string | null
  checking: boolean; checked_at: number | null; offered: Offer | null; installing: Installing | null; problem: string | null
  /** The version before the last update, whose files are kept. */
  before: string | null
  /** A session is being answered: nothing is installed meanwhile. */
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
  for (const kind of ['updates.changed', 'updates.checked', 'updates.installed', 'setting.changed']) onCoreEvent(kind, () => void readUpdates())
  onMissed(() => void readUpdates())
}
export async function checkNow() {
  try { useUpdates.setState({ now: await coreSend<UpdatesNow>('POST', '/updates/check') }) } catch (e) { toast(`Could not look for updates. ${(e as Error).message}`, undefined, 'task-failed') }
}
/** Starts it. Demido goes away for a moment then, which is said wherever one is, and this window loads itself again as
    the new version (app/absence.ts). */
export async function install(version: string) {
  awaitVersion(version)
  try {
    useUpdates.setState({ now: await coreSend<UpdatesNow>('POST', '/updates/install') })
  } catch (e) {
    toast(`Not installed. ${(e as Error).message}`, undefined, 'task-failed')
    void readUpdates()
  }
}
