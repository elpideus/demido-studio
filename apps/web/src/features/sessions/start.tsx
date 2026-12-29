/* The first start (DECISIONS F31): what Demido is, what suits this computer and why, and one button that gets it; or a
   model elsewhere, a server of the person's own, or nothing yet. It is a page in a window like any other, so everything
   else can be used meanwhile, and what was begun goes on when it is closed. Read from the core's `/setup`, as
   `demido setup` is. */
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react'
import { useNavigate } from 'react-router'
import { Clock, Cloud, Cpu, Server } from 'lucide-react'
import { coreGet, coreSend, onCoreEvent, onMissed, type CoreSystem } from '@/data/core'
import { stopDownload, useDownloads, type Download } from '@/data/hub'
import { nameOf } from '@/data/model-names'
import { useChosenModels } from '@/data/providers'
import { useCoreData } from '@/data/read'
import { setSetting, useSetting } from '@/data/settings'
import { useRates } from '@/features/models/downloads'
import { Bar } from '@/features/models/parts'
import { leftOf } from '@/features/models/words'
import { Button, Glyph, Section, SettingRow, Signal, useOwnDocument } from '@/ui'
import { shortSize } from '@/ui/format'
import './start.css'

interface Progress { name: string; step: string; done: number; total: number }
export interface SetupPlan {
  /** `installed`: one that starts. `broken`: one is there and none starts. `caution`: the one there runs, and not as it
      could. `offer`: what to get next, which is another one after one that did not work here. `failed`: the last
      installation, until the next begins. */
  runtime: {
    installed: boolean; installing: Progress | null; offer: { id: string; name: string; why: string; size: number } | null; problem: string | null
    broken: { id: string; name: string; problem: string } | null; caution: string | null; failed: { backend: string; problem: string; at: number } | null
  }
  models: number
  first_model: { repo: string; quant: string; local_id: string; size: number; why: string } | null
  first_model_problem: string | null
  downloading: Pick<Download, 'local_id' | 'done' | 'total' | 'state'> & Partial<Download> | null
  ready: boolean
}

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
    const ends = ['runtime.installed', 'runtime.install.failed', 'runtime.install.stopped', 'runtime.removed', 'model.downloaded', 'model.download.failed', 'model.download.stopped']
    const offs = ends.map((kind) => onCoreEvent(kind, () => setTick((n) => n + 1)))
    offs.push(onMissed(() => setTick((n) => n + 1)))
    // A model put in the folder by hand sends no event: looked at again when the window comes back to the front.
    const look = () => { if (page.visibilityState === 'visible') setTick((n) => n + 1) }
    const w = page.defaultView
    w?.addEventListener('focus', look)
    page.addEventListener('visibilitychange', look)
    return () => { offs.forEach((off) => off()); w?.removeEventListener('focus', look); page.removeEventListener('visibilitychange', look) }
  }, [page])
  const again = useCallback(() => setTick((n) => n + 1), [])
  return { plan, error, again }
}

/** How long a download takes on a line of 50 Mbit/s: an example that can be checked, not a promise. */
export const minutesAt50 = (bytes: number) => Math.max(1, Math.ceil((bytes * 8) / 50e6 / 60))

function thisComputer(s: CoreSystem): string {
  const card = s.gpus.find((g) => !g.shares_memory && g.vram_gb) ?? s.gpus[0]
  const memory = `${Math.round(s.memory.total_gb)} GB of memory`
  if (!card) return `This computer has ${memory} and no graphics card that runs models, so small models suit it.`
  return card.vram_gb && !card.shares_memory ? `This computer has a ${card.name} with ${Math.round(card.vram_gb)} GB, and ${memory}.` : `This computer has a ${card.name} that shares its ${memory}.`
}

const LATER = 'ui.start.later'

/** `inSetup`: it is a page of Setup, which says already where one is, and which one does not put off. */
export function GettingStarted({ plan, again, inSetup }: { plan: SetupPlan; again: () => void; inSetup?: boolean }) {
  const go = useNavigate()
  const later = useSetting<boolean>(LATER, false) && !inSetup
  const elsewhere = useChosenModels().length > 0
  const [starting, setStarting] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const downloads = useDownloads((s) => s.list)
  const r = plan.runtime, m = plan.first_model
  useEffect(() => onCoreEvent('runtime.install.failed', (e) => setProblem(String(e.data.message ?? 'The program that runs models was not installed.'))), [])

  const coming = plan.downloading && (downloads.find((d) => d.id === plan.downloading!.id) ?? plan.downloading)
  // What was begun before and did not come to its end.
  const left = plan.models === 0 && !coming ? downloads.findLast((d) => d.local_id === m?.local_id && (d.state === 'failed' || d.state === 'stopped')) : undefined
  const get = async (what: { runtime?: boolean; model?: boolean } = {}) => {
    setStarting(true)
    setProblem(null)
    try { await coreSend('POST', '/setup', what) } catch (e) { setProblem((e as Error).message); setStarting(false) }
    again()
  }
  // Begun: the button waits until the plan says so too, instead of offering it a second time for a moment.
  useEffect(() => setStarting(false), [plan])
  const stopRuntime = () => coreSend('DELETE', '/runtime/install').catch((e: Error) => setProblem(e.message)).then(again)

  // Why the last installation came to nothing, also after the window was loaded again. What a program that does not start
  // says is said of that one.
  const failed = problem ?? (!r.installed && r.failed && r.failed.problem !== r.broken?.problem ? r.failed.problem : null)

  if (coming || r.installing) {
    return (
      <Start title={inSetup ? null : 'Demido is getting ready'} lead="This goes on if you close the window. Everything else can be used meanwhile.">
        <ol className="start__steps">
          <Step state={r.installed ? 'done' : r.installing ? 'running' : failed || r.broken ? 'failed' : 'pending'} name="The program that runs models" end={r.installed ? 'Installed' : undefined}>
            {!r.installed && !r.installing && (
              <>
                {r.broken && <span className="start__end"><Broken of={r.broken} /></span>}
                {(failed ?? r.problem) && <span className="start__far">{failed ?? r.problem}</span>}
                {r.offer ? <Button size="sm" disabled={starting} onClick={() => void get()}>{r.broken ? `Try ${r.offer.name}` : failed ? 'Try again' : 'Get it'}</Button> : <Button size="sm" onClick={() => go('/setup/runtime')}>See what can be done</Button>}
              </>
            )}
            {r.installing && <Coming name={r.installing.name} done={r.installing.done} total={r.installing.total} words={r.installing.step === 'downloading' ? null : 'Being put in place…'} onStop={() => void stopRuntime()} />}
          </Step>
          <Step state={plan.models > 0 ? 'done' : coming ? 'running' : left ? 'failed' : 'pending'} name={coming ? nameOf(coming.local_id).name : m ? nameOf(m.local_id).name : 'A model'} end={plan.models > 0 ? 'On this computer' : undefined}>
            {coming && <ModelComing d={coming} />}
            {!coming && plan.models === 0 && m && <>{left?.problem && <span className="start__far">{left.problem}</span>}<Button size="sm" disabled={starting} onClick={() => void get()}>{left?.state === 'stopped' ? 'Go on' : left ? 'Try again' : 'Get it'}</Button></>}
          </Step>
          <Step state="pending" name="Ask it something" />
        </ol>
        {!elsewhere && <p className="start__or">No time to wait? <button type="button" className="start__link" onClick={() => go('/providers')}>Use a model elsewhere</button> with an account of yours.</p>}
      </Start>
    )
  }

  if (later) {
    return (
      <Start title="Nothing can answer yet" lead="Demido needs a model for that: one on this computer, or one elsewhere.">
        <div className="start__acts"><Button variant="primary" onClick={() => setSetting(LATER, undefined)}>Get a model</Button></div>
      </Start>
    )
  }

  const needsModel = plan.models === 0
  const size = (r.installed ? 0 : (r.offer?.size ?? 0)) + (needsModel ? Math.max(0, (m?.size ?? 0) - (left?.done ?? 0)) : 0)
  const stuck = (!r.installed && !r.offer && (r.problem ?? 'Nothing is offered for this computer.')) || (needsModel && !m && (plan.first_model_problem ?? 'No first model is offered for this computer.')) || null
  return (
    <Start title={inSetup ? null : r.broken ? 'Demido cannot run models yet' : 'Welcome to Demido'} lead={inSetup ? undefined : r.broken ? 'The program that runs models is on this computer, but it does not start here. There are other builds of it for other computers.' : 'Demido answers questions and works for you with a model: a program that reads and writes text. It can run on this computer, and then what you write stays here.'}>
      <section className="start__best" aria-label="On this computer">
        <header className="start__head">
          <h3 className="d-type-title-3">{needsModel && m ? nameOf(m.local_id).name : needsModel ? 'A model on this computer' : r.offer?.name ?? 'The program that runs models'}</h3>
          {!r.broken && <span className="d-badge">Recommended</span>}
        </header>
        {r.broken && <Signal level="caution"><Broken of={r.broken} />{r.offer && ` The next one to try is ${r.offer.name}.`}</Signal>}
        {needsModel && m && <p>{m.why}</p>}
        {!needsModel && r.offer && <p>{r.offer.why}</p>}
        <Computer />
        {r.installed && r.caution && <Signal level="caution" actions={r.offer && <Button size="sm" disabled={starting} onClick={() => void get({ runtime: true, model: false })}>Try {r.offer.name}</Button>}>{r.caution}</Signal>}
        {!stuck && (
          <p>{shortSize(size)} to download{left ? ', the rest of it' : ''}: about {minutesAt50(size)} min at 50 Mbit/s. {!needsModel ? 'It comes from llama.cpp’s releases on GitHub.' : r.installed ? 'The model comes from Hugging Face.' : 'That is the model, from Hugging Face, and the program that runs it, from GitHub.'} It costs nothing, and needs no account.</p>
        )}
        {left && <Signal level={left.state === 'failed' ? 'caution' : 'note'}>{left.state === 'failed' ? `The download did not finish. ${left.problem ?? ''}` : `Stopped at ${shortSize(left.done)} of ${shortSize(left.total)}. It goes on from there.`}</Signal>}
        {stuck && <Signal level="caution" actions={<><Button size="sm" onClick={again}>Try again</Button>{r.broken && !inSetup && <Button size="sm" onClick={() => go('/setup/runtime')}>See what can be done</Button>}</>}>{stuck}</Signal>}
        {failed && <Signal level="caution">{failed}</Signal>}
        <div className="start__acts">
          {!stuck && <Button variant="primary" size="lg" disabled={starting} onClick={() => void get()}>{starting ? 'Starting…' : left?.state === 'stopped' ? 'Go on' : left || failed ? 'Try again' : 'Get it'}</Button>}
          <Button size="lg" onClick={() => go('/models')}>Choose another model</Button>
          {!inSetup && <Button size="lg" variant="ghost" onClick={() => go('/setup')}>Setup</Button>}
        </div>
      </section>
      <Section title="Or">
        <div className="d-settings">
          {!elsewhere && <SettingRow icon={Cloud} label="A model elsewhere" desc="With an account of yours at OpenAI, Anthropic, Google or another. It answers at once and can do more. What you write goes to them, and most charge for it."><Button size="sm" onClick={() => go('/providers')}>Connect one</Button></SettingRow>}
          <SettingRow icon={Server} label="A model server you have" desc="LM Studio, Ollama, llama.cpp or vLLM, on this computer or another of yours."><Button size="sm" onClick={() => go('/providers/own')}>Add it</Button></SettingRow>
          {!inSetup && <SettingRow icon={Clock} label="Look around first" desc="Everything is open to you. Only answers need a model."><Button size="sm" onClick={() => setSetting(LATER, true)}>Later</Button></SettingRow>}
        </div>
      </Section>
    </Start>
  )
}

function Start({ title, lead, children }: { title: string | null; lead?: string; children: ReactNode }) {
  return (
    <div className="start">
      {title && <h2 className="d-type-title-2">{title}</h2>}
      {lead && <p className="start__lead">{lead}</p>}
      {children}
    </div>
  )
}

/** A runtime that does not start here, and what it says of it. */
const Broken = ({ of }: { of: NonNullable<SetupPlan['runtime']['broken']> }) => <>{of.name} does not start. <span className="start__says">{of.problem}</span></>

/** What this computer has, in a sentence. Nothing until it is read: the choice stands without it. */
function Computer() {
  const { data } = useCoreData<CoreSystem>('/system', true)
  return data && <p className="start__computer"><Cpu aria-hidden="true" /><span>{thisComputer(data)}</span></p>
}

const STATE = { done: 'task-done', running: 'task-running', pending: 'task-pending', failed: 'task-failed' } as const
const SAID = { done: 'Done', running: 'Going on', pending: 'Not yet', failed: 'Not finished' } as const
function Step({ state, name, end, children }: { state: keyof typeof STATE; name: string; end?: string; children?: ReactNode }) {
  return (
    <li className="start__step" data-state={state}>
      <Glyph name={STATE[state]} busy={state === 'running'} label={SAID[state]} />
      <div className="start__what"><span className="start__name"><span>{name}</span>{end && <span className="start__end">{end}</span>}</span>{children}</div>
    </li>
  )
}

function Coming({ name, done, total, words, rate, onStop }: { name: string; done: number; total: number; words: string | null; rate?: number | null; onStop?: () => void }) {
  const said = words ?? [total > 0 ? `${shortSize(done)} of ${shortSize(total)}` : shortSize(done), rate ? `${shortSize(rate)}/s` : null, rate && total > done ? leftOf(total - done, rate) : null].filter(Boolean).join(' · ')
  return (
    <>
      <Bar part={total > 0 ? (done / total) * 100 : 0} label={`Downloading ${name}`} unknown={Boolean(words) || total <= 0} />
      <span className="start__far"><span>{said}</span>{onStop && <Button size="sm" variant="ghost" onClick={onStop}>Stop</Button>}</span>
    </>
  )
}
function ModelComing({ d }: { d: NonNullable<SetupPlan['downloading']> }) {
  const rates = useRates(useMemo(() => (d.id ? [d as Download] : []), [d]))
  return <Coming name={d.local_id} done={d.done} total={d.total} words={d.state === 'waiting' ? 'Waits for the one before it' : null} rate={d.id ? rates[d.id] : null} onStop={d.id ? () => void stopDownload(d.id!) : undefined} />
}
