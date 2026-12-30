/* The models on this computer: what the core lists, and loading and unloading them.

   Read once when a core is found, and again only when the core says something changed (a model was loaded
   or unloaded, the runtime started or stopped) or the window gets the focus back. Nothing is asked on a
   timer: the countdown to "unloaded for being idle" is worked out here from the last answer. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'
import { toast } from './toasts'
import { count } from '@/ui/format'

/** `context`: what it is loaded with room for; `own_context`: whether that is its own, or the one for every model. */
/** `deletable`: Demido may delete it, as it put it where it is. Not so what it only found in a folder of the person's. */
export interface LocalModel { id: string; folder?: string | null; deletable?: boolean; file: string; size: number; state: 'unloaded' | 'loading' | 'loaded'; context_length: number | null; needs_mb: number | null; context: number; own_context: boolean; idle_for_s: number | null; unloads_in_s: number | null; loads_in_ms: number | null; tokens_per_second: number | null; thinking: string[] | null; takes: string[] | null; tried: Tried | null; chooses?: { listed: number; moved: number; of: number; tried_at: number } | null; copies?: [number, number] | null; setup: Setup; sight?: [number, number] | null; vision_part?: string | null }
/** How a model is run (DECISIONS K37). `experts`: how many it is made of, `null` for a model that is not (it runs one
    way). `cache_mib`: the card's memory for the experts used most, as the runtime has it or the person set it; `null`
    while it is fitted as the model loads. */
export interface Setup { chosen: Way; experts_in_memory: boolean; why: string; experts: number | null; cache_mib: number | null; own_cache: boolean; experts_mb: number | null; memory_mb: number; ffn_layers: number | null; ffn_in_memory: boolean; layers: number | null }
/** `ffn`: a dense model with every layer on the card and the feed-forward weights of its first layers in the computer's
    memory (DECISIONS K41); `ffn_layers` says how many, `layers` how many it has. */
export type Way = 'auto' | 'card' | 'experts' | 'ffn'
/** How a model uses tools, tried on it (DECISIONS L30): the words chosen for its two questions, and how each wording did. */
export interface Tried { ask: string; ask_next: string; asks: Record<string, [number, number]>; asks_next: Record<string, [number, number]>; tried_at: number; took_ms: number; runtime: string }
/** `context`: for every model; with `automatic`, each model's is worked out for it, and `context` is the one for a model not measured yet. */
export interface EngineStatus { running: boolean; runtime: string | null; context: number; automatic: boolean; margin_mb: number; idle_unload_min: number | null }
export interface ModelList { folder: string; models: LocalModel[]; engine: EngineStatus }

interface Local {
  /** `null` until the core has answered. */
  list: ModelList | null
  /** When `list` was read, in milliseconds. The countdowns in it are counted from here. */
  readAt: number
  error: string | null
  /** Models this window asked to load or unload and is waiting for. */
  waiting: Record<string, 'loading' | 'unloading'>
  /** How far a load has come, 0 to 1, as the runtime tells it. */
  progress: Record<string, number>
  /** Models being tried on their use of tools, and how far each has come (L30). */
  trying: Record<string, { done: number; of: number }>
}

export const useLocal = create<Local>(() => ({ list: null, readAt: 0, error: null, waiting: {}, progress: {}, trying: {} }))
const set = useLocal.setState
const get = useLocal.getState

let reading: Promise<void> | null = null
let again = false
/** Asks the core for the list. Several askers in the same moment share one answer; one who asks while an
    answer is on its way gets one more, read after theirs, so that news that came meanwhile is not missed. */
/** Where models are (DECISIONS K38): Demido's own folder, the person's others, and where downloads go. */
export interface ModelFolders { own: string; folders: { path: string; there: boolean; models: number }[]; download_to: string | null }
export const readFolders = () => coreGet<ModelFolders>('/models/folders')
/** Sets the person's other folders of models and where downloads go; the list of models is read again. */
export async function setFolders(folders: string[], download_to: string | null): Promise<ModelFolders | null> {
  try {
    const kept = await coreSend<ModelFolders>('PUT', '/models/folders', { folders, download_to })
    void readLocal()
    return kept
  } catch (e) {
    toast(`Not kept. ${(e as Error).message}`, undefined, 'task-failed')
    return null
  }
}

export function readLocal(): Promise<void> {
  if (reading) {
    again = true
    return reading
  }
  reading = (async () => {
    do {
      again = false
      try {
        set({ list: await coreGet<ModelList>('/models'), readAt: Date.now(), error: null })
      } catch (e) {
        set({ error: (e as Error).message })
      }
    } while (again)
  })().finally(() => { reading = null })
  return reading
}

function waitFor(id: string, what: 'loading' | 'unloading' | null) {
  const waiting = { ...get().waiting }
  if (what) waiting[id] = what
  else delete waiting[id]
  set({ waiting })
}

export async function loadLocal(id: string) {
  waitFor(id, 'loading')
  try {
    await coreSend('POST', `/models/${encodeURIComponent(id)}/load`)
  } catch (e) {
    toast(`${id} was not loaded. ${(e as Error).message}`, undefined, 'model-error')
  }
  waitFor(id, null)
  set({ progress: { ...get().progress, [id]: 0 } })
  await readLocal()
}

export async function unloadLocal(id: string) {
  waitFor(id, 'unloading')
  try {
    await coreSend('POST', `/models/${encodeURIComponent(id)}/unload`)
  } catch (e) {
    toast(`${id} was not unloaded. ${(e as Error).message}`, undefined, 'model-error')
  }
  waitFor(id, null)
  await readLocal()
}

/** Gives a model its own context, or (`null`) the one for every model again. */
export async function setContext(id: string, context: number | null) {
  try {
    await coreSend('PUT', `/models/${encodeURIComponent(id)}/context`, { context })
    toast(context ? `${id} is loaded with room for ${count(context)} tokens from now on.` : `${id} has the context Settings gives it again.`, undefined, 'task-done')
  } catch (e) {
    toast(`Not changed. ${(e as Error).message}`, undefined, 'task-failed')
  }
  await readLocal()
}

/** Sets how a model made of experts is run, and the card's memory for their cache (`null`: fitted as it loads). */
export async function setSetup(id: string, setup: Way, cacheMib: number | null) {
  try {
    const m = await coreSend<LocalModel>('PUT', `/models/${encodeURIComponent(id)}/setup`, { setup, cache_mib: cacheMib })
    const how = m.setup.experts_in_memory ? 'with its experts in the computer\'s memory' : 'all on the graphics card'
    toast(`${id} runs ${how}${m.state === 'loaded' ? ', as it is loaded now' : ' from its next load'}.`, undefined, 'task-done')
  } catch (e) {
    toast(`Not changed. ${(e as Error).message}`, undefined, 'task-failed')
  }
  await readLocal()
}

/** Deletes a model from the models folder; a loaded one is unloaded first. True when it is gone. */
export async function deleteLocal(id: string): Promise<boolean> {
  try {
    const gone = await coreSend<LocalModel>('DELETE', `/models/${encodeURIComponent(id)}`)
    toast(`${gone.file} is deleted.`, undefined, 'task-done')
    await readLocal()
    return true
  } catch (e) {
    toast(`${id} was not deleted. ${(e as Error).message}`, undefined, 'task-failed')
    return false
  }
}

/** The models being tried now; how far each is stays as it was told. */
const readTrials = () => coreGet<string[]>('/models/trials').then((ids) => set({ trying: Object.fromEntries(ids.map((id) => [id, get().trying[id] ?? { done: 0, of: 1 }])) }), () => {})

let started = false
/** Called once, when a core is found: reads the list and keeps it right from the core's news. */
export function startLocal() {
  if (started) return
  started = true
  void readLocal()
  onMissed(() => { void readLocal(); void readTrials() })
  for (const kind of ['model.loaded', 'model.unloaded', 'model.deleted', 'model.downloaded', 'engine.started', 'engine.stopped', 'model.measured']) onCoreEvent(kind, () => void readLocal())
  onCoreEvent('model.loading', (e) => {
    const value = Number(e.data.progress)
    if (e.subject && Number.isFinite(value)) set({ progress: { ...get().progress, [e.subject]: value } })
  })
  onCoreEvent('model.unloaded', (e) => {
    if (e.data.crashed) toast(`${e.subject} stopped by itself. Its memory is free again.`, undefined, 'model-error')
  })
  // A model tried on its use of tools (L30): how far, and its result in the list once it is done.
  void readTrials()
  onCoreEvent('model.trying', (e) => {
    if (e.subject) set({ trying: { ...get().trying, [e.subject]: { done: Number(e.data.done ?? 0), of: Number(e.data.of ?? 1) } } })
  })
  for (const kind of ['model.tried', 'model.trial_stopped'])
    onCoreEvent(kind, (e) => {
      if (!e.subject) return
      const trying = { ...get().trying }
      delete trying[e.subject]
      set({ trying })
      if (kind === 'model.tried') void readLocal()
    })
  document.addEventListener('visibilitychange', () => { if (!document.hidden) void readLocal() })
}

/** Seconds until a loaded model is unloaded for being idle, counted down from the last answer. `null`: never, or not loaded. */
export function unloadsIn(m: LocalModel, readAt: number, now: number): number | null {
  // `now` may be a clock that ticks every few seconds and so lags behind `readAt`: never count backwards.
  return m.unloads_in_s === null ? null : Math.max(0, m.unloads_in_s - Math.round(Math.max(0, now - readAt) / 1000))
}

/** How a model picks each word. Each is missing where nothing is said. */
export interface Sampling { temperature?: number; top_p?: number; top_k?: number; min_p?: number; presence_penalty?: number; repeat_penalty?: number }
/** One way of answering: what Demido sends (empty: nothing), what is in effect in the end, and why. */
export interface Chosen { sent: Sampling; in_effect: Sampling; from: 'yours' | 'maker' | 'file' | 'runtime' }
export interface MakerSays { who: string; source: string; read_on: string | null; how: 'card' | 'generation_config'; thinking: Sampling; plain: Sampling; found: string | null }
export interface ModelSettings { model: string; thinking: Chosen; plain: Chosen; maker: MakerSays | null; yours: { thinking: Sampling; plain: Sampling; changed_at: number }; in_file: Sampling; runtime: Sampling }

/** `set`: a saved set of its settings, in place of its usual ones. */
const settingsAt = (id: string, set?: string | null) => `/models/${encodeURIComponent(id)}/settings${set ? `?set=${encodeURIComponent(set)}` : ''}`
/** A model's settings, thinking and not. Throws with the core's words. */
export function readModelSettings(id: string, set?: string | null): Promise<ModelSettings> {
  return coreGet<ModelSettings>(settingsAt(id, set))
}

/** Keeps the person's own settings for a model; both empty, it follows its maker again. The settings now, or null with the reason shown. */
export async function saveModelSettings(id: string, thinking: Sampling, plain: Sampling, set?: string | null): Promise<ModelSettings | null> {
  try {
    const now = await coreSend<ModelSettings>('PUT', settingsAt(id, set), { thinking, plain })
    toast(set ? 'Kept, and used from the next answer with these settings.' : `Kept: ${id} is asked with your settings from its next answer.`, undefined, 'task-done')
    return now
  } catch (e) {
    toast(`Not kept. ${(e as Error).message}`, undefined, 'task-failed')
    return null
  }
}

export async function resetModelSettings(id: string): Promise<ModelSettings | null> {
  try {
    const now = await coreSend<ModelSettings>('DELETE', `/models/${encodeURIComponent(id)}/settings`)
    toast(`${id} follows its maker's settings again.`, undefined, 'task-done')
    return now
  } catch (e) {
    toast(`Not changed. ${(e as Error).message}`, undefined, 'task-failed')
    return null
  }
}

/** Tries a model on its use of tools (L30). Throws with the core's words. */
export async function tryModel(id: string) {
  const r = await coreSend<{ started: boolean }>('POST', `/models/${encodeURIComponent(id)}/trial`)
  if (r.started) set({ trying: { ...get().trying, [id]: { done: 0, of: 1 } } })
}
export const stopTrying = (id: string) => coreSend<void>('DELETE', `/models/${encodeURIComponent(id)}/trial`)
