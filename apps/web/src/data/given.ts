/* Models given to other programs on this computer: the keys they ask with, and who asked for what. The core answers them
   and keeps the log, which has none of their texts. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'
import { toast } from './toasts'

/** `start`: its first characters, to know it by. `asked`: how often, in the last thirty days. */
export interface GivenKey { id: string; name: string; start: string; created_at: number; last_used_at: number | null; asked: number }
export interface GivenState { on: boolean; beyond: boolean; loads: boolean; origins: string; address: string | null; remote_address: string | null; keys: GivenKey[]; going: number }
/** `source`: empty for this computer, else the address it asked from. */
export interface GivenLine { id: number; at: number; key_id: string | null; key_name: string; program: string; source: string; model: string; what: string; state: 'going' | 'done' | 'stopped' | 'failed' | 'refused'; why: string | null; read: number | null; written: number | null; took_ms: number | null }
export interface GivenLog { lines: GivenLine[]; more: boolean }

/** `changed` counts up when a program asked, or a key changed: the log is read again. */
interface Given { state: GivenState | null; error: string | null; changed: number }
export const useGiven = create<Given>(() => ({ state: null, error: null, changed: 0 }))
const set = useGiven.setState

export const readGiven = () => coreGet<GivenState>('/given').then((state) => set({ state, error: null }), (e: Error) => set({ error: e.message }))
export function readGivenLog(q: string, key: string | null, before?: number): Promise<GivenLog> {
  const p = new URLSearchParams({ limit: '50' })
  if (q.trim()) p.set('q', q.trim())
  if (key) p.set('key', key)
  if (before) p.set('before', String(before))
  return coreGet<GivenLog>(`/given/log?${p}`)
}

async function asked<T>(what: string, ask: Promise<T>): Promise<T | null> {
  try {
    const got = await ask
    await readGiven()
    return got
  } catch (e) {
    toast(`${what} ${(e as Error).message}`, undefined, 'task-failed')
    return null
  }
}
/** Makes a key. `secret` is in this answer and nowhere else. */
export const makeKey = (name: string) => asked('No key was made.', coreSend<{ key: GivenKey; secret: string }>('POST', '/given/keys', { name }))
export const renameKey = (id: string, name: string) => asked('Not changed.', coreSend<GivenKey>('PATCH', `/given/keys/${encodeURIComponent(id)}`, { name }))
export const takeBack = (id: string) => asked('It could not be taken back.', coreSend<GivenKey>('DELETE', `/given/keys/${encodeURIComponent(id)}`))
export async function clearGivenLog() {
  await asked('The log was not deleted.', coreSend('DELETE', '/given/log'))
  set({ changed: useGiven.getState().changed + 1 })
}

let started = false
let soon: ReturnType<typeof setTimeout> | undefined
/** Called when the page is opened: from then on it follows the core's news. */
export function watchGiven() {
  void readGiven()
  if (started) return
  started = true
  // Many questions in a moment are one look.
  const again = () => { clearTimeout(soon); soon = setTimeout(() => { void readGiven(); set({ changed: useGiven.getState().changed + 1 }) }, 400) }
  onMissed(again)
  for (const kind of ['given.changed', 'given.key.added', 'given.key.removed']) onCoreEvent(kind, again)
  onCoreEvent('setting.changed', (e) => { if (e.subject?.startsWith('models.give')) again() })
}
