/* Sight for a model made without it (DECISIONS L37): what the core knows and offers about a model's sight, lending it
   the vision part made for the model it came from, and the models that describe a picture for one that cannot see.

   A model's sight is read when its page is open; a lending is followed from the core's `model.sight` news. Nothing
   is asked on a timer. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'
import { readLocal, type LocalModel } from './local-models'
import { chosenModels, useProviders } from './providers'
import { startDownload } from './hub'
import { toast } from './toasts'

/** How a model did at the sight trial: right, of how many, which pictures, in how long. */
export interface SightTrial { right: number; of: number; seen: string[]; took_ms: number }
/** A vision part on Hugging Face, made for `base`. */
export interface FoundPart { repo: string; revision: string; file: { path: string; size: number; sha256: string | null }; base: string }
/** What was found for a model that cannot see. */
export interface Found { base: string | null; base_by: string | null; part: FoundPart | null; looked_at: number; declined: boolean; failed: string | null }
/** A lending as it goes: `downloading`, `trying`, `done` or `failed`. */
export interface Lending { state: 'downloading' | 'trying' | 'done' | 'failed'; download: string | null; problem: string | null; trial: SightTrial | null }
export interface SightState {
  model: string
  sees: boolean
  vision_part: string | null
  /** Where its vision part came from, when Demido lent it. */
  lent: { repo: string; file: string; size: number; base: string; lent_at: number } | null
  sight: [number, number] | null
  found: Found | null
  offer: string | null
  lending: Lending | null
}
export interface Seer { id: string; sight: [number, number] | null; loaded: boolean; size: number }
/** Who would describe a picture; with nobody, the model offered: repository, quantization, vision part, bytes. */
export interface Seers { seers: Seer[]; chosen: string | null; offer: [string, string, string, number] | null }

interface SightStore {
  /** Lendings as the core told them, by model. */
  lending: Record<string, Lending>
  /** Models being tried at seeing from this window. */
  trying: Record<string, boolean>
  /** Bumped when a model's sight changed, so that what shows it reads it again. */
  changed: number
}
export const useSight = create<SightStore>(() => ({ lending: {}, trying: {}, changed: 0 }))
const set = useSight.setState
const get = useSight.getState

const at = (id: string) => `/models/${encodeURIComponent(id)}/sight`

export const readSight = (id: string, fresh = false) => coreGet<SightState>(`${at(id)}${fresh ? '?fresh=true' : ''}`)
export const readSeers = (model = '') => coreGet<Seers>(`/pictures/seers${model ? `?model=${encodeURIComponent(model)}` : ''}`)

/** Downloads the vision part offered, gives it to the model and tries it. */
export async function lendSight(id: string) {
  try {
    const l = await coreSend<Lending>('POST', at(id))
    set({ lending: { ...get().lending, [id]: l } })
  } catch (e) {
    toast(`Not lent. ${(e as Error).message}`, undefined, 'task-failed')
  }
}

/** Says no to the vision part offered: it is not offered again. */
export async function declineSight(id: string) {
  try {
    await coreSend('DELETE', at(id))
    set({ changed: get().changed + 1 })
  } catch (e) {
    toast(`Not kept. ${(e as Error).message}`, undefined, 'task-failed')
  }
}

/** Takes away a vision part Demido lent: its file is deleted and the model is as it was. */
export async function takeSightAway(id: string) {
  try {
    await coreSend<LocalModel>('DELETE', `${at(id)}/part`)
    const lending = { ...get().lending }
    delete lending[id]
    set({ lending, changed: get().changed + 1 })
    toast(`${id}'s vision part is taken away: it cannot see again.`, undefined, 'task-done')
    void readLocal()
  } catch (e) {
    toast(`Not taken away. ${(e as Error).message}`, undefined, 'task-failed')
  }
}

/** Tries a model that sees on the six pictures, and keeps its score. */
export async function trySight(id: string): Promise<SightTrial | null> {
  set({ trying: { ...get().trying, [id]: true } })
  try {
    const t = await coreSend<SightTrial>('POST', `${at(id)}/trial`)
    toast(`${id} described ${t.right} of ${t.of} test pictures rightly.`, undefined, 'task-done')
    return t
  } catch (e) {
    toast(`${id} was not tried. ${(e as Error).message}`, undefined, 'task-failed')
    return null
  } finally {
    const trying = { ...get().trying }
    delete trying[id]
    set({ trying, changed: get().changed + 1 })
    void readLocal()
  }
}

/** Downloads the model Demido offers when none on this computer sees: it is among the downloads under Models. */
export async function getSeer(offer: [string, string, string, number]): Promise<boolean> {
  const started = await startDownload(offer[0], offer[1], offer[2])
  if (started) toast(`Downloading ${seerName(offer[0])}, ${size(offer[3])}: it is among the downloads under Models.`, undefined, 'task-done')
  return started
}

/** A repository's model by its name: `Qwen3-VL-2B-Instruct`. */
export const seerName = (repo: string) => (repo.split('/')[1] ?? repo).replace(/-GGUF$/i, '')

const MB = 1024 * 1024
/** A size as people read it. */
export const size = (bytes: number) => (bytes >= 1024 * MB ? `${(bytes / 1024 / MB).toFixed(1)} GB` : `${Math.round(bytes / MB)} MB`)

/** Whether a session's model sees pictures: `null` while it is not known (a model on this computer not looked at yet). */
export function seesOf(model: string, local: LocalModel[] | undefined): boolean | null {
  if (!model) return null
  if (model.includes('/')) {
    const provider = model.split('/')[0]
    if (provider === 'claude-code') return true
    if (provider === 'opencode') return null
    const m = chosenModels(useProviders.getState().providers).find((x) => x.id === model)
    return m && !m.unknown?.includes('images') ? m.takes.includes('images') : null
  }
  const m = local?.find((x) => x.id === model)
  if (!m) return null
  if (m.takes) return m.takes.includes('images')
  return m.vision_part ? true : null
}

let started = false
/** Called once, when a core is found: follows lendings from the core's news. */
export function startSight() {
  if (started) return
  started = true
  onMissed(() => set({ changed: get().changed + 1 }))
  onCoreEvent('model.sight', (e) => {
    if (!e.subject) return
    const l = e.data as unknown as Lending | { state: 'taken_away' }
    const lending = { ...get().lending }
    if (l.state === 'taken_away') delete lending[e.subject]
    else lending[e.subject] = l as Lending
    set({ lending, changed: get().changed + 1 })
    if (l.state === 'done') toast(`${e.subject} sees now: it described ${(l as Lending).trial?.right ?? 0} of ${(l as Lending).trial?.of ?? 6} test pictures rightly.`, undefined, 'task-done')
    if (l.state === 'failed') toast((l as Lending).problem ?? `${e.subject} did not see with the vision part.`, undefined, 'task-failed')
  })
  for (const kind of ['model.vision_part.added', 'model.vision_part.removed']) onCoreEvent(kind, () => { set({ changed: get().changed + 1 }); void readLocal() })
}
