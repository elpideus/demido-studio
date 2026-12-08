/* Your own Demido (DECISIONS I17 to I20): the person's copy of the window, from the core. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent } from './core'
import type { Audit } from '@/desktop/audit'

export interface OwnVersion { n: number; made_at: number; base_version: string; changed: string[]; review: Audit }
export interface OwnChanged { path: string; kind: 'added' | 'changed' | 'deleted' }
export interface OwnCandidate { built_at: number; changed: string[]; diff: string; review: Audit }
export interface OwnWorking { what: string; said: string; done: number }
export interface OwnStatus {
  source: string | null; made: boolean; folder: string | null; version: string; base_version: string | null; behind: boolean
  tools: string | null; on: boolean; current: number | null; versions: OwnVersion[]; changed: OwnChanged[]; refused: string[]
  unsettled: string[]; candidate: OwnCandidate | null; working: OwnWorking | null; failed: string | null
}

export const useOwn = create<{ status: OwnStatus | null; failed: boolean }>(() => ({ status: null, failed: false }))

export async function readOwn() {
  try { useOwn.setState({ status: await coreGet<OwnStatus>('/own'), failed: false }) } catch { useOwn.setState({ failed: true }) }
}

let heard = false
let later: ReturnType<typeof setTimeout> | null = null
export function watchOwn() {
  if (heard) return
  heard = true
  void readOwn()
  for (const kind of ['own.made', 'own.built', 'own.failed', 'own.used', 'own.off', 'own.carried']) onCoreEvent(kind, () => void readOwn())
  // Progress comes often while something downloads: read again once it rests.
  onCoreEvent('own.working', (e) => {
    const s = useOwn.getState().status
    if (s && e.data.what) useOwn.setState({ status: { ...s, working: { what: String(e.data.what), said: String(e.data.said ?? ''), done: Number(e.data.done ?? 0) } } })
    if (later) clearTimeout(later)
    later = setTimeout(() => void readOwn(), 400)
  })
}

const post = (path: string, body?: unknown) => coreSend<OwnStatus>('POST', `/own${path}`, body)
export const makeOwn = () => post('/make')
export const buildOwn = () => post('/build')
export const takeOwnBuild = () => post('/use')
export const ownVersion = (n: number) => post(`/versions/${n}`)
export const ownOff = () => post('/off')
export const throwAwayOwn = () => post('/throw-away')
export const carryOwn = () => coreSend<{ status: OwnStatus; unsettled: string[] }>('POST', '/own/carry')
export const reviewOwn = (model: string) => coreSend<OwnCandidate>('POST', '/own/review', { model })
