/**
 * Getting started (DECISIONS F31): on a computer with no model runtime or no model yet, what is missing, the first
 * model chosen for this computer, and one button that gets both. Read from the core's `/setup`, as `demido setup` is.
 */
import { useEffect, useState } from 'react'
import { Button, Signal, Tasks, useOwnDocument, type Task } from '@/ui'
import { coreGet, coreSend, onCoreEvent, onMissed } from '@/data/core'
import { useProviders, chosenModels } from '@/data/providers'
import { open } from '@/desktop/store'

interface Progress { name: string; step: string; done: number; total: number }
interface Download { local_id: string; done: number; total: number; state: string; problem?: string | null }
export interface SetupPlan {
  runtime: { installed: boolean; installing: Progress | null; offer: { id: string; name: string; why: string; size: number } | null; problem: string | null }
  models: number
  first_model: { repo: string; quant: string; local_id: string; size: number; why: string } | null
  first_model_problem: string | null
  downloading: Download | null
  ready: boolean
}

const mb = (n: number) => (n >= 1e9 ? `${(n / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(n / 1e6))} MB`)
const part = (done: number, total: number) => (total > 0 ? `${mb(done)} of ${mb(total)}` : mb(done))

/** The plan, read again every second while something is being installed or downloaded, and on the core's events. */
export function useSetupPlan(): { plan: SetupPlan | null; error: string | null; again: () => void } {
  const [plan, setPlan] = useState<SetupPlan | null>(null)
  const [error, setError] = useState<string | null>(null)
  const page = useOwnDocument()
  const [tick, setTick] = useState(0)
  useEffect(() => {
    let gone = false
    coreGet<SetupPlan>('/setup').then((p) => { if (!gone) { setPlan(p); setError(null) } }, (e: Error) => { if (!gone) setError(e.message) })
    return () => { gone = true }
  }, [tick])
  const busy = !!(plan?.runtime.installing || plan?.downloading)
  useEffect(() => {
    if (!busy) return
    const t = setInterval(() => setTick((n) => n + 1), 1000)
    return () => clearInterval(t)
  }, [busy])
  useEffect(() => {
    const ends = ['runtime.installed', 'runtime.install.failed', 'runtime.install.stopped', 'model.downloaded', 'model.download.failed', 'model.download.stopped']
    const offs = ends.map((kind) => onCoreEvent(kind, () => setTick((n) => n + 1)))
    offs.push(onMissed(() => setTick((n) => n + 1)))
    // A model put in the folder by hand sends no event: looked at again when the window comes back to the front.
    const look = () => { if (page.visibilityState === 'visible') setTick((n) => n + 1) }
    const w = page.defaultView
    w?.addEventListener('focus', look)
    page.addEventListener('visibilitychange', look)
    return () => { offs.forEach((off) => off()); w?.removeEventListener('focus', look); page.removeEventListener('visibilitychange', look) }
  }, [page])
  return { plan, error, again: () => setTick((n) => n + 1) }
}

/** `inSetup`: it is shown in Setup itself, so the way there is left out. */
export function GettingStarted({ plan, again, inSetup }: { plan: SetupPlan; again: () => void; inSetup?: boolean }) {
  const [starting, setStarting] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const elsewhere = chosenModels(useProviders((s) => s.providers)).length > 0
  const r = plan.runtime
  const d = plan.downloading
  const m = plan.first_model
  const tasks: Task[] = [
    r.installed
      ? { id: 'runtime', label: 'The model runtime', state: 'done', meta: 'installed' }
      : r.installing
        ? { id: 'runtime', label: `Installing ${r.installing.name}`, state: 'running', meta: part(r.installing.done, r.installing.total) }
        : { id: 'runtime', label: r.offer ? `The model runtime: ${r.offer.name}` : 'The model runtime', state: r.offer ? 'pending' : 'failed', meta: r.offer ? mb(r.offer.size) : (r.problem ?? 'nothing offered') },
    plan.models > 0
      ? { id: 'model', label: plan.models === 1 ? 'A model' : `${plan.models} models`, state: 'done', meta: 'in the models folder' }
      : d
        ? { id: 'model', label: `Downloading ${d.local_id}`, state: 'running', meta: part(d.done, d.total) }
        : { id: 'model', label: m ? `A first model: ${m.local_id}` : 'A first model', state: m ? 'pending' : 'failed', meta: m ? mb(m.size) : (plan.first_model_problem ?? 'nothing offered') },
    { id: 'ask', label: 'Ask it something', state: 'pending' },
  ]
  const missing = (!r.installed && !r.installing && r.offer) || (plan.models === 0 && !d && m)
  const get = async () => {
    setStarting(true)
    setProblem(null)
    try { await coreSend('POST', '/setup', {}) } catch (e) { setProblem((e as Error).message) }
    setStarting(false)
    again()
  }
  return (
    <div className="start">
      <h2 className="d-type-title-2">Getting started</h2>
      <p className="d-text-secondary">A model answers here, on this computer. Two things are needed first: the program that runs models, and a model.</p>
      <Tasks tasks={tasks} />
      {m && plan.models === 0 && !d && <p className="d-type-caption d-text-tertiary">{m.why} From Hugging Face, {m.repo}.</p>}
      {problem && <Signal level="caution">{problem}</Signal>}
      <div className="start__acts">
        {missing && <Button variant="primary" disabled={starting} onClick={get}>{starting ? 'Starting…' : 'Get them'}</Button>}
        <Button onClick={() => open('/models')}>Choose a model myself</Button>
        {!inSetup && <Button variant="ghost" onClick={() => open('/setup')}>Setup</Button>}
        {!elsewhere && <Button variant="ghost" onClick={() => open('/providers')}>Use one elsewhere, with a key</Button>}
      </div>
    </div>
  )
}
