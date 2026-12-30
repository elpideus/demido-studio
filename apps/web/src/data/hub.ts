/* Finding models on Hugging Face and ModelScope, or at an address, and downloading them, through the core.

   Searches and model pages are asked of the core each time; the core keeps them (ten minutes, an hour) so that
   asking again costs nothing. Downloads are the core's: this keeps the list right from the core's news. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'
import { readLocal } from './local-models'
import { toast } from './toasts'

/** Where a model comes from. `link`: the address of a file, which a person gave. */
export type HubPlace = 'huggingface' | 'modelscope' | 'link'
export const PLACES: Record<HubPlace, string> = { huggingface: 'Hugging Face', modelscope: 'ModelScope', link: 'a web address' }

export interface Machine { card_mb: number; ram_mb: number; margin_mb: number; context: number }
export interface HubModel {
  id: string; author: string; downloads: number; likes: number; trending: number; updated: string | null; params: number | null
  architecture: string | null; context_length: number | null; licence: string | null; gated: boolean; takes: string[]; does: string[]
  usual_size: number | null; fits: 'fits' | 'slow' | 'no' | null
  /** What Demido measured of it on this computer (IDEAS 120): a file of it downloaded here, tried on its use of tools. */
  measured?: { model: string; right: number; of: number } | null
}
export interface HubFile { path: string; size: number; sha256: string | null }
export interface HubQuant { name: string; files: HubFile[]; size: number; needs_mb: number; fits: 'fits' | 'slow' | 'no'; recommended: boolean; on_disk: boolean; local_id: string }
export interface HubDetail { place: HubPlace; model: HubModel; revision: string; quants: HubQuant[]; vision_part: HubFile | null; others: HubFile[]; card: string | null; page: string; machine: Machine }
export interface HubPage { place: HubPlace; models: HubModel[]; next: string | null; machine: Machine }
/** `repo` is empty for a model from an address; `from` is where it comes from, as a person reads it. `checksum`: the place
    gives one for each file. `again_at`: its connection broke, and it is tried again then. `part_for` and `replaces`: it is
    a vision part for that model, or its newer version. */
export interface Download {
  id: string; repo: string; quant: string; local_id: string; files: string[]; total: number; done: number; state: 'waiting' | 'downloading' | 'paused' | 'done' | 'failed'; problem: string | null; started_at: number
  place: HubPlace; from: string; checksum: boolean; per_second: number | null; again_at: number | null; folder: string; part_for: string | null; replaces: string | null
}

export interface Search { place: HubPlace; q: string; sort: 'measured' | 'trending' | 'downloads' | 'likes' | 'updated'; takes: string[]; does: string[]; fits: boolean }

export function searchHub(s: Search, cursor?: string | null): Promise<HubPage> {
  const p = new URLSearchParams({ q: s.q.trim(), sort: s.sort, ...(s.place === 'huggingface' ? {} : { place: s.place }) })
  if (s.takes.length) p.set('takes', s.takes.join(','))
  if (s.does.length) p.set('does', s.does.join(','))
  if (s.fits) p.set('fits', 'true')
  if (cursor) p.set('cursor', cursor)
  return coreGet<HubPage>(`/hub/models?${p}`)
}

export function hubModel(repo: string, place: HubPlace = 'huggingface'): Promise<HubDetail> {
  return coreGet<HubDetail>(`/hub/models/${repo.split('/').map(encodeURIComponent).join('/')}${place === 'huggingface' ? '' : `?place=${place}`}`)
}

/** A file at an address, as it was looked at. `checksum`: there is one to compare the download with. `resumes`: a
    download that broke off goes on from there. */
export interface LinkFile { address: string; host: string; name: string; size: number; parts: number; checksum: boolean; resumes: boolean; encrypted: boolean; own_network: boolean; title: string | null; architecture: string | null; size_label: string | null; context_length: number | null; quant: string | null; base_model: string | null; local_id: string; on_disk: boolean; needs_mb: number; fits: 'fits' | 'slow' | 'no' }
/** What an address is. `own_network`: on this computer or its network; nothing was asked there, and `says` why. */
export interface Looked { what: 'model' | 'file' | 'own_network'; place: HubPlace; says: string | null; repo: string | null; quant: string | null; file: LinkFile | null }
/** Looks at a model's address: what it is, how large, from where. Throws with the core's words. `ownNetwork`: the person
    said yes to an address on this computer or its own network. */
export const lookAt = (address: string, ownNetwork = false) => coreSend<Looked>('POST', '/hub/look', { address, own_network: ownNetwork })
/** Whether what was typed into the search is an address, and not words to look for. */
export const isAddress = (typed: string) => /^(https?:\/\/\S+|(www\.)?(huggingface\.co|hf\.co|modelscope\.(cn|com|ai))\/\S+|[\w-]+(\.[\w-]+)+(:\d+)?\/\S+\.gguf(\?\S*)?)$/i.test(typed.trim())

interface Downloads { list: Download[] }
export const useDownloads = create<Downloads>(() => ({ list: [] }))
const set = useDownloads.setState
const get = useDownloads.getState

/** Keeps the core's order; one that is new comes last. */
function put(d: Download) {
  const list = get().list
  set({ list: list.some((x) => x.id === d.id) ? list.map((x) => (x.id === d.id ? d : x)) : [...list, d] })
}

export async function readDownloads() {
  try {
    set({ list: await coreGet<Download[]>('/hub/downloads') })
  } catch { /* the core says why when asked again */ }
}

async function begin(body: object): Promise<boolean> {
  try {
    put(await coreSend<Download>('POST', '/hub/downloads', body))
    return true
  } catch (e) {
    toast((e as Error).message, undefined, 'model-error')
    return false
  }
}
/** `vision`: of several vision parts, the one whose file name holds it (`Q8_0`) in place of the one in half precision. */
export const startDownload = (repo: string, quant: string, vision?: string, place: HubPlace = 'huggingface') => begin({ repo, quant, vision, ...(place === 'huggingface' ? {} : { place }) })
/** A model from the address of its file, which was looked at first. */
export const startAddress = (address: string, ownNetwork: boolean) => begin({ address, own_network: ownNetwork })

/** Changes a download, or its place among the others; the list as it is then. */
async function change(id: string, body: { paused?: boolean; to?: Turn }) {
  try {
    set({ list: await coreSend<Download[]>('PUT', `/hub/downloads/${encodeURIComponent(id)}`, body) })
  } catch (e) {
    toast((e as Error).message, undefined, 'model-error')
    await readDownloads()
  }
}
/** `now`: what goes now waits for it. `first`: the next. */
export type Turn = 'now' | 'first' | 'up' | 'down' | 'last'
export const pauseDownload = (id: string) => change(id, { paused: true })
/** Goes on with one that is paused, or tries one again that did not finish. */
export const resumeDownload = (id: string) => change(id, { paused: false })
export const orderDownload = (id: string, to: Turn) => change(id, { to })

/** Takes one off the list; `discard`: what came of it is deleted, too. */
export async function stopDownload(id: string, discard = false) {
  try {
    await coreSend<Download>('DELETE', `/hub/downloads/${encodeURIComponent(id)}${discard ? '?discard=true' : ''}`)
  } catch (e) {
    toast((e as Error).message, undefined, 'model-error')
  }
  await readDownloads()
}

/** What is known of the Hugging Face token kept for gated models: where, and its last four characters. */
export interface TokenFacts { name: string; label: string; kept_in: 'keyring' | 'file'; ends_with: string; added_at: number }

/** Whether a Hugging Face token is kept. Null: none. */
export function readToken(): Promise<TokenFacts | null> {
  return coreGet<TokenFacts | null>('/hub/token')
}

/** Keeps the person's Hugging Face token. The facts of it, or null with the reason shown. */
export async function saveToken(value: string): Promise<TokenFacts | null> {
  try {
    const facts = await coreSend<TokenFacts>('PUT', '/hub/token', { value })
    toast(`Kept: the Hugging Face token ending in …${facts.ends_with}, in ${facts.kept_in === 'keyring' ? 'the system keyring' : 'a file only your user can read'}.`, undefined, 'task-done')
    return facts
  } catch (e) {
    toast(`The token was not kept. ${(e as Error).message}`, undefined, 'task-failed')
    return null
  }
}

export async function removeToken(): Promise<boolean> {
  try {
    await coreSend('DELETE', '/hub/token')
    toast('The Hugging Face token is deleted.', undefined, 'task-done')
    return true
  } catch (e) {
    toast(`Not deleted. ${(e as Error).message}`, undefined, 'task-failed')
    return false
  }
}

let started = false
/** Called once, when a core is found. */
export function startHub() {
  if (started) return
  started = true
  void readDownloads()
  onMissed(() => void readDownloads())
  onCoreEvent('model.download', (e) => put(e.data as unknown as Download))
  onCoreEvent('model.downloaded', (e) => {
    void readDownloads()
    void readLocal()
    toast(e.data.replaces ? `The newer version of ${e.subject} is here, and has taken its place.` : `${e.subject} is downloaded and checked. It is on this computer now.`, undefined, 'model-unloaded')
  })
  for (const kind of ['model.download.failed', 'model.download.stopped', 'model.download.started', 'model.downloads']) onCoreEvent(kind, () => void readDownloads())
}
