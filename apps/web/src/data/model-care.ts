/* What is done with the models on this computer beside running them: moving them to another folder or disk, their newer
   versions, and their saved sets of settings. The core does it and keeps it; this keeps the window right from its news. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'
import type { Download, HubPlace } from './hub'
import { readDownloads } from './hub'
import { readLocal, type Sampling } from './local-models'
import { called } from './model-names'
import { toast } from './toasts'

/** What moving some models would mean, before it is done. `leaves`: folders of the person's that lose them. */
export interface MovePlan { models: string[]; to: string; new_folder: boolean; size: number; room: number | null; same_disk: boolean; unloads: string[]; leaves: string[]; problem: string | null }
export interface Moving { models: string[]; to: string; state: 'moving' | 'done' | 'stopped' | 'failed'; now: string | null; step: 'copying' | 'checking' | null; total: number; done: number; moved: string[]; unloaded: string[]; problem: string | null; started_at: number }
export interface NewerModel { model: string; place: HubPlace; from: string; files: string[]; size: number; changed: string | null; looked_at: number }
/** `of`: how many models can be asked about, those Demido downloaded. */
export interface NewerModels { models: NewerModel[]; looked_at: number | null; of: number }
/** A saved set of a model's settings. */
export interface ModelSet { id: string; model: string; name: string; thinking: Sampling; plain: Sampling; created_at: number; changed_at: number }
/** `chosen`: the set the model uses, `null` for its usual settings. */
export interface ModelSets { model: string; chosen: string | null; sets: ModelSet[] }
/** Which of its model's sets a session uses. `chosen`: what it chose itself, `usual` for the usual settings, `null` where it
    follows the model. */
export interface SessionSet { model: string; chosen: string | null; in_use: string | null; of_model: string | null; sets: ModelSet[] }

interface Care {
  moving: Moving | null
  newer: NewerModels | null
  /** Whether the person's own look for newer versions goes now. */
  looking: boolean
  /** Somebody looks at the dialog that shows the move: how it ends is seen there, and said nowhere else. */
  shown: boolean
  /** Counts up when sets of a model changed, or a session chose another: whoever shows them reads them again. */
  sets: number
}
export const useCare = create<Care>(() => ({ moving: null, newer: null, looking: false, shown: false, sets: 0 }))
const set = useCare.setState

const at = (id: string) => `/models/${encodeURIComponent(id)}`
const failed = (what: string, e: unknown) => toast(`${what} ${(e as Error).message}`, undefined, 'task-failed')

/* ───────── moving ───────── */

export const planMove = (models: string[], to: string) => coreSend<MovePlan>('POST', '/models/move/plan', { models, to })
export async function moveModels(models: string[], to: string): Promise<boolean> {
  // Whoever asked for it looks at it, from before its first news.
  set({ shown: true })
  try {
    const begun = await coreSend<Moving>('POST', '/models/move', { models, to })
    // On one disk it is over at once, and the news of that can be here before this answer.
    set((s) => (s.moving && s.moving.started_at === begun.started_at && s.moving.state !== 'moving' ? {} : { moving: begun }))
    return true
  } catch (e) {
    set({ shown: false })
    failed('Nothing was moved.', e)
    return false
  }
}
export async function stopMoving() {
  try { set({ moving: await coreSend<Moving | null>('DELETE', '/models/move') }) } catch (e) { failed('It could not be stopped.', e) }
}
const readMoving = () => coreGet<Moving | null>('/models/move').then((moving) => set({ moving }), () => {})
/** How a move stands now. One that ended while nobody looked at it is told. */
function moved(moving: Moving) {
  const { moving: was, shown } = useCare.getState()
  set({ moving })
  if (shown || was?.state !== 'moving' || moving.state === 'moving' || moving.state === 'stopped') return
  if (moving.state === 'done') toast(`${moving.moved.map(called).join(', ')} ${moving.moved.length === 1 ? 'is' : 'are'} in ${moving.to} now.`, undefined, 'task-done')
  else toast(moving.problem ?? 'Not all of it was moved.', undefined, 'task-failed')
}
/** How far a move is, in hundredths. Reading a model again counts as much as copying it. */
export const farOf = (m: Moving) => Math.min(100, (m.done * 100) / Math.max(1, m.total))

/* ───────── newer versions ───────── */

const readNewer = () => coreGet<NewerModels>('/models/newer').then((newer) => set({ newer }), () => {})
/** Asks where the models came from, now. Says what came of it. */
export async function lookForNewer() {
  set({ looking: true })
  try {
    const newer = await coreSend<NewerModels>('POST', '/models/newer')
    set({ newer })
    toast(newer.models.length ? `${newer.models.length === 1 ? 'There is a newer version' : 'There are newer versions'} of ${newer.models.map((m) => called(m.model)).join(', ')}.` : newer.of ? 'No newer versions of your models.' : 'None of the models here was downloaded through Demido, so there is nowhere to look.', undefined, 'task-done')
  } catch (e) {
    failed('Demido could not look for newer versions.', e)
  }
  set({ looking: false })
}
/** Downloads the newer version of a model; the one here stays until it is complete. */
export async function takeNewer(id: string) {
  try {
    await coreSend<Download>('POST', `${at(id)}/newer`)
    await readDownloads()
  } catch (e) {
    failed('It was not begun.', e)
  }
}
export async function passOver(id: string) {
  try { set({ newer: await coreSend<NewerModels>('DELETE', `${at(id)}/newer`) }) } catch (e) { failed('Not kept.', e) }
}

/* ───────── saved sets of settings ───────── */

export const readSets = (id: string) => coreGet<ModelSets>(`${at(id)}/sets`)
export const readSessionSet = (session: string) => coreGet<SessionSet>(`/sessions/${encodeURIComponent(session)}/model-set`)
async function asked<T>(what: string, ask: Promise<T>): Promise<T | null> {
  try { return await ask } catch (e) { failed(what, e); return null }
}
/** A new set, as another is (`like`) or as the model's usual settings are. */
export const addSet = (id: string, name: string, like: string | null) => asked('Not saved.', coreSend<ModelSet>('POST', `${at(id)}/sets`, { name, like }))
export const renameSet = (id: string, which: string, name: string) => asked('Not changed.', coreSend<ModelSet>('PATCH', `${at(id)}/sets/${encodeURIComponent(which)}`, { name }))
export const deleteSet = (id: string, which: string) => asked('Not deleted.', coreSend<ModelSets>('DELETE', `${at(id)}/sets/${encodeURIComponent(which)}`))
export const useSet = (id: string, which: string | null) => asked('Not changed.', coreSend<ModelSets>('PUT', `${at(id)}/set`, { set: which }))
export const chooseSessionSet = (session: string, which: string | null) => asked('Not changed.', coreSend<SessionSet>('PUT', `/sessions/${encodeURIComponent(session)}/model-set`, { set: which }))

let started = false
/** Called when somebody looks at models: reads what is known, and keeps it right from the core's news. */
export function watchCare() {
  if (started) return
  started = true
  const all = () => { void readMoving(); void readNewer() }
  all()
  onMissed(all)
  onCoreEvent('model.move', (e) => moved(e.data as unknown as Moving))
  onCoreEvent('model.moved', () => { void readMoving(); void readLocal(); void readNewer() })
  onCoreEvent('model.move.failed', () => { void readMoving(); void readLocal() })
  for (const kind of ['model.newer', 'model.downloaded', 'model.deleted']) onCoreEvent(kind, () => void readNewer())
  for (const kind of ['model.sets', 'session.model_set']) onCoreEvent(kind, () => set({ sets: useCare.getState().sets + 1 }))
}
