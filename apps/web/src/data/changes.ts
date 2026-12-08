/* Changes to the window (DECISIONS I21 to I24): what a model changed when the person asked, listed with their words,
   and what is done with a change: undone, used again, forgotten, looked at by a model. The window swaps each change in
   while it runs (src/app/swap.tsx); this keeps the list, and tells the person when one is made or breaks. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent } from './core'
import { toast } from './store'
import { again } from '@/app/swap'
import type { Audit } from '@/desktop/audit'

export interface Touched { path: string; added: number; removed: number; new: boolean }
export interface WinChange {
  n: number
  said: string
  summary: string
  by: string
  session: string | null
  made_at: number
  changed_at: number
  /** `on`, `off` (undone), `failed` (it broke as it was drawn) or `unsettled` (it no longer fits a newer Demido). */
  state: 'on' | 'off' | 'failed' | 'unsettled'
  why: string | null
  review: Audit
  files: Touched[]
  carried: boolean
  /** Still being made: the window shows it once the model's turn ends. */
  making: boolean
}
export interface WinChanges { on: boolean; can: boolean; build: string | null; changes: WinChange[] }

/** A request made with "Change this", while its session works on it. */
export interface Asked { session: string; said: string; state: 'working' | 'asking' | 'answered' }

export const useChanges = create<{ list: WinChanges | null; failed: boolean; asked: Asked | null }>(() => ({ list: null, failed: false, asked: null }))

export async function readChanges() {
  try {
    useChanges.setState({ list: await coreGet<WinChanges>('/window/changes'), failed: false })
  } catch {
    useChanges.setState({ failed: true })
  }
}

const post = (path: string) => coreSend<WinChange>('POST', `/window/changes${path}`)
export const undoChange = (n: number) => post(`/${n}/undo`)
export const changeAgain = (n: number) => post(`/${n}/again`)
export const forgetChange = (n: number) => coreSend<void>('DELETE', `/window/changes/${n}`)
export const reviewChange = (n: number, model: string) => coreSend<WinChange>('POST', `/window/changes/${n}/review`, { model })
export const changeDiff = (n: number) => coreGet<{ diff: string }>(`/window/changes/${n}/diff`).then((d) => d.diff)
export const useChangesAtAll = (on: boolean) => coreSend<WinChanges>('PUT', '/window/use', { on })

const quoted = (s: string) => (s.length > 90 ? `“${s.slice(0, 88)}…”` : `“${s}”`)

let heard = false
/** Once for the page: the list kept as it is, the window's parts swapped as the changes move, and the person told when a
    change is made (with Undo) or breaks. */
export function watchChanges() {
  if (heard) return
  heard = true
  void readChanges()
  let toldOf = { n: 0, at: 0 }
  onCoreEvent('window.changed', (e) => {
    const n = Number(e.data.n ?? 0)
    const said = String(e.data.said ?? '')
    const what = String(e.data.what ?? '')
    // An edit of a change still being made is not drawn: the change is, whole, when the model's turn ends.
    if (what !== 'making') void again()
    void readChanges()
    if (what === 'made') {
      const asked = useChanges.getState().asked
      if (asked && asked.session === e.subject) useChanges.setState({ asked: null })
      // A change of several files is made a file at a time: told once.
      if (toldOf.n === n && Date.now() - toldOf.at < 15_000) return
      toldOf = { n, at: Date.now() }
      toast(`Demido changed as you asked: ${quoted(said)}`, { label: 'Undo', run: () => void undoChange(n).catch((err: Error) => toast(err.message, undefined, 'task-failed')) }, 'task-done')
    } else if (what === 'failed') {
      toast(`A change broke as it was drawn, so Demido put its own part back: ${quoted(said)}. It is in Changes, with what broke.`, undefined, 'task-failed')
    } else if (what === 'carried') {
      toast('Demido was updated, and some of your changes no longer fit it. They are set aside in Changes, where a model can make them again.', undefined, 'task-failed')
    }
  })
  // The session working on a request made with "Change this": waiting for the person, or done without a change.
  onCoreEvent('permission.asked', (e) => {
    const asked = useChanges.getState().asked
    if (asked && asked.session === e.subject) useChanges.setState({ asked: { ...asked, state: 'asking' } })
  })
  for (const kind of ['message.done', 'message.stopped', 'message.failed'])
    onCoreEvent(kind, (e) => {
      const asked = useChanges.getState().asked
      if (asked && asked.session === e.subject) useChanges.setState({ asked: { ...asked, state: 'answered' } })
    })
}
