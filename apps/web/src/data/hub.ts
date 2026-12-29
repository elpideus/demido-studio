/* Finding models on Hugging Face and downloading them, through the core.

   Searches and model pages are asked of the core each time; the core keeps them (ten minutes, an hour) so that
   asking again costs nothing. Downloads are the core's: this keeps the list right from the core's news. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'
import { readLocal } from './local-models'
import { toast } from './toasts'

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
export interface HubDetail { model: HubModel; revision: string; quants: HubQuant[]; vision_part: HubFile | null; others: HubFile[]; card: string | null; page: string; machine: Machine }
export interface HubPage { models: HubModel[]; next: string | null; machine: Machine }
export interface Download { id: string; repo: string; quant: string; local_id: string; files: string[]; total: number; done: number; state: 'waiting' | 'downloading' | 'done' | 'failed' | 'stopped'; problem: string | null; started_at: number }

export interface Search { q: string; sort: 'measured' | 'trending' | 'downloads' | 'likes' | 'updated'; takes: string[]; does: string[]; fits: boolean }

export function searchHub(s: Search, cursor?: string | null): Promise<HubPage> {
  const p = new URLSearchParams({ q: s.q.trim(), sort: s.sort })
  if (s.takes.length) p.set('takes', s.takes.join(','))
  if (s.does.length) p.set('does', s.does.join(','))
  if (s.fits) p.set('fits', 'true')
  if (cursor) p.set('cursor', cursor)
  return coreGet<HubPage>(`/hub/models?${p}`)
}

export function hubModel(repo: string): Promise<HubDetail> {
  return coreGet<HubDetail>(`/hub/models/${repo.split('/').map(encodeURIComponent).join('/')}`)
}

interface Downloads { list: Download[] }
export const useDownloads = create<Downloads>(() => ({ list: [] }))
const set = useDownloads.setState
const get = useDownloads.getState

function put(d: Download) {
  const list = get().list.filter((x) => x.id !== d.id)
  set({ list: [...list, d].sort((a, b) => a.started_at - b.started_at) })
}

export async function readDownloads() {
  try {
    set({ list: await coreGet<Download[]>('/hub/downloads') })
  } catch { /* the core says why when asked again */ }
}

/** `vision`: of several vision parts, the one whose file name holds it (`Q8_0`) in place of the one in half precision. */
export async function startDownload(repo: string, quant: string, vision?: string): Promise<boolean> {
  try {
    put(await coreSend<Download>('POST', '/hub/downloads', { repo, quant, vision }))
    return true
  } catch (e) {
    toast((e as Error).message, undefined, 'model-error')
    return false
  }
}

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
    toast(`${e.subject} is downloaded and checked. It is on this computer now.`, undefined, 'model-unloaded')
  })
  for (const kind of ['model.download.failed', 'model.download.stopped', 'model.download.started']) onCoreEvent(kind, () => void readDownloads())
}
