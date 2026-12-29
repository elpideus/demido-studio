/* Setup: this computer, and the parts Demido runs on it, each a place with whether it is there. It opens at the first that is
   missing. The heavy parts are downloaded from the people who make them, only when asked. */
import { useRef, useState, type ReactNode } from 'react'
import { useLocation, useNavigate } from 'react-router'
import { AudioLines, Box, Cpu, Globe, HardDrive, MemoryStick, MonitorCog, RefreshCw, Server, Zap } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { coreSend, useCore, type CoreSystem } from '@/data/core'
import { useCoreData } from '@/data/read'
import { toast } from '@/data/toasts'
import { GettingStarted, useSetupPlan, type SetupPlan } from '@/features/sessions/start'
import { Button, Glyph, Icon, Section, SettingRow, Signal, Skeleton } from '@/ui'
import { plural } from '@/ui/format'
import { Fact, FactList, Fold, List, Place } from '@/ui/list'
import { Main, Screen, Side } from '@/ui/screen'
import { Runtime } from './runtime'

interface VoiceState { ready: boolean; missing_bytes: number; whisper: boolean; downloading: unknown; problem: string | null }
interface BrowserState { offered: boolean; kept: { version?: string } | null; downloading: unknown }
type At = 'computer' | 'runtime' | 'model' | 'voice' | 'browser'
type State = 'done' | 'missing' | 'busy' | 'broken' | 'unknown'
const GLYPH: Record<State, { name: string; words: string }> = { done: { name: 'task-done', words: 'There' }, missing: { name: 'task-pending', words: 'Not there yet' }, busy: { name: 'task-running', words: 'Being fetched' }, broken: { name: 'task-failed', words: 'Does not start' }, unknown: { name: 'task-pending', words: 'Not known yet' } }

const gigabytes = (n: number) => `${n.toFixed(1)} GB`

function Computer({ data, error, again }: { data: CoreSystem | null; error: string | null; again: () => void }) {
  const card = (g: CoreSystem['gpus'][number]) => [g.shares_memory ? 'Shares the computer’s memory' : g.vram_gb != null ? gigabytes(g.vram_gb) : null, g.vram_used_gb != null && !g.shares_memory ? `${gigabytes(g.vram_used_gb)} in use` : null, g.driver && `driver ${g.driver}`, g.cuda && `CUDA ${g.cuda}`].filter(Boolean).join(' · ')
  return (
    <Page title="This computer" sub={data ? `${data.os.name} ${data.os.version}` : undefined} actions={<Button size="sm" variant="ghost" onClick={again}><Icon icon={RefreshCw} size="sm" />Read again</Button>}>
      {error && <Signal level="caution" actions={<Button size="sm" onClick={again}>Try again</Button>}>This computer could not be read. {error}</Signal>}
      {!data && !error && <Skeleton rows={4} lead />}
      {data && (
        <div className="app-cols">
          <div><Section title="What is in it"><div className="d-settings">
            {data.gpus.map((g) => <SettingRow key={g.name} icon={MonitorCog} label={g.name} desc={card(g)}><span className="set-kind">Graphics</span></SettingRow>)}
            {!data.gpus.length && <SettingRow icon={MonitorCog} label="No graphics card that can run models" desc="Models run on the processor then: small ones only, and slowly."><span className="set-kind">Graphics</span></SettingRow>}
            <SettingRow icon={Cpu} label={data.cpu.model} desc={[`${data.cpu.threads} threads`, ...data.cpu.features].join(' · ')}><span className="set-kind">Processor</span></SettingRow>
            <SettingRow icon={MemoryStick} label={gigabytes(data.memory.total_gb)} desc={`${gigabytes(data.memory.available_gb)} free now`}><span className="set-kind">Memory</span></SettingRow>
            <SettingRow icon={HardDrive} label={`${data.os.name} ${data.os.version}`} desc={`Kernel ${data.os.kernel} · ${data.os.arch}`}><span className="set-kind">System</span></SettingRow>
          </div></Section></div>
          <div><Section title="The runtime that suits it">
            <div className="d-settings">
              <SettingRow icon={Zap} label={data.runtime.recommended.name} desc={data.runtime.recommended.why}
                details={<><p>The file is <span className="d-mono">{data.runtime.recommended.file}</span>, from {data.runtime.source.replace('https://', '')}. Demido downloads it from there; it does not ship it.</p>
                  {data.runtime.others.length > 0 && <p>Would also run here: {data.runtime.others.map((b) => b.name.replace(`${data.runtime.runtime} · `, '')).join(', ')}.</p>}</>} />
            </div>
          </Section></div>
        </div>
      )}
    </Page>
  )
}

function Page({ title, sub, actions, children }: { title: string; sub?: string; actions?: ReactNode; children: ReactNode }) {
  return <Main title={title} sub={sub} actions={actions}><div className="app-page"><div className="app-page__inner app-page__inner--narrow">{children}</div></div></Main>
}

/** A part that is fetched on the screen it is used in: what it is for, whether it is there, and the way to it. */
function Part({ title, what, state, meta, to, label }: { title: string; what: string; state: State; meta: string; to: string; label: string }) {
  const go = useNavigate()
  return (
    <Page title={title} sub={GLYPH[state].words} actions={<Button size="sm" variant={state === 'missing' ? 'primary' : undefined} onClick={() => go(to)}>{state === 'missing' ? `Get it in ${label}` : `Open ${label}`}</Button>}>
      <p className="set-what">{what}</p>
      <div className="d-settings"><SettingRow icon={to === '/voice' ? AudioLines : Globe} label={state === 'done' ? 'It is on this computer' : state === 'busy' ? 'It is being downloaded' : state === 'missing' ? 'It is not here yet' : 'Looking…'} desc={meta} /></div>
    </Page>
  )
}

/** After a runtime that does not work here, or not as it could: the next one, with one button. And how the last installation
    failed, as long as nothing newer was tried. */
function Next({ plan: { runtime: r }, again }: { plan: SetupPlan; again: () => void }) {
  const [busy, setBusy] = useState(false)
  const get = async () => {
    setBusy(true)
    try { await coreSend('POST', '/setup', { runtime: true, model: false }) } catch (e) { toast(`Not begun. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(false)
    again()
  }
  if (r.installing) return null
  const failed = !r.installed && r.failed && r.failed.problem !== r.broken?.problem ? r.failed.problem : null
  return (
    <>
      {failed && <Signal level="caution">The last installation failed. {failed}</Signal>}
      {(r.broken || r.caution) && (r.offer
        ? <Signal level="caution" actions={<Button size="sm" variant="primary" disabled={busy} onClick={() => void get()}>Try {r.offer.name}</Button>}>{r.broken ? `${r.broken.name} does not start on this computer.` : r.caution} Another build may do better: {r.offer.name}. {r.offer.why}</Signal>
        : r.broken && r.problem && <Signal level="caution">{r.problem}</Signal>)}
    </>
  )
}

function SetupPage() {
  const go = useNavigate()
  const core = useCore()
  const on = core.state === 'ready'
  const system = useCoreData<CoreSystem>('/system', on)
  const voice = useCoreData<VoiceState>('/voice', on).data
  const browser = useCoreData<BrowserState>('/browser', on).data
  const { plan, error, again } = useSetupPlan()
  const state: Record<At, State> = {
    computer: system.data ? 'done' : 'unknown',
    runtime: !plan ? 'unknown' : plan.runtime.installing ? 'busy' : plan.runtime.broken ? 'broken' : plan.runtime.installed ? 'done' : 'missing',
    model: !plan ? 'unknown' : plan.models > 0 ? 'done' : plan.downloading ? 'busy' : 'missing',
    voice: !voice ? 'unknown' : voice.downloading ? 'busy' : voice.ready ? 'done' : 'missing',
    browser: !browser ? 'unknown' : browser.downloading ? 'busy' : browser.kept ? 'done' : 'missing',
  }
  const places: { id: At; name: string; icon: typeof Cpu }[] = [
    { id: 'computer', name: 'This computer', icon: MonitorCog }, { id: 'runtime', name: 'Model runtime', icon: Cpu }, { id: 'model', name: 'A model', icon: Box }, { id: 'voice', name: 'Speech and voice', icon: AudioLines }, { id: 'browser', name: 'Built-in browser', icon: Globe },
  ]
  const word = useLocation().pathname.replace(/^\/?setup\/?/, '').replace(/\/$/, '')
  const asked = places.find((p) => p.id === word)?.id
  // Models need the first two; speech and the browser are extra, and nothing is missing without them.
  const at: At = asked ?? (['runtime', 'model'] as const).find((p) => state[p] === 'missing' || state[p] === 'busy' || state[p] === 'broken') ?? 'computer'
  const last = useRef<string>(asked ?? 'first')
  if (asked) last.current = asked
  return (
    <Screen name="setup" place={last.current} start={asked ? 'main' : 'list'}
      details={system.data && at === 'computer' ? (
        <Fold id="setup.demido" title="Demido">
          <FactList>
            <Fact name="Version">{core.state === 'ready' ? core.version : 'not known'}</Fact>
            <Fact name="Models here">{plan ? plan.models : 'not known yet'}</Fact>
            <Fact name="Runtime">{state.runtime === 'done' ? 'installed' : state.runtime === 'broken' ? 'does not start' : 'not installed'}</Fact>
          </FactList>
        </Fold>
      ) : undefined}>
      <Side icon={HardDrive} title="Setup" foot={<p className="set-server"><Icon icon={Server} size="sm" /><span>On a server without a screen: <code>demido setup</code></span></p>}>
        <List label="Setup">
          {places.map((p) => <Place key={p.id} icon={p.icon} name={p.name} current={at === p.id} onSelect={() => go(`/setup/${p.id}`)} end={<Glyph name={GLYPH[state[p.id]].name} busy={state[p.id] === 'busy'} label={GLYPH[state[p.id]].words} />} />)}
        </List>
      </Side>
      {at === 'computer' && <Computer data={system.data} error={system.error} again={system.again} />}
      {at === 'runtime' && <Page title="Model runtime" sub={state.runtime === 'done' ? 'Installed' : state.runtime === 'broken' ? 'Does not start' : 'The program that runs models'}>{plan && <Next plan={plan} again={again} />}<Runtime onRead={again} /></Page>}
      {at === 'model' && (
        <Page title="A model" sub={plan && plan.models > 0 ? `${plural(plan.models, 'model')} on this computer` : 'None on this computer yet'} actions={plan && plan.models > 0 ? <Button size="sm" onClick={() => go('/models')}>Open Models</Button> : undefined}>
          {error && <Signal level="caution" actions={<Button size="sm" onClick={again}>Try again</Button>}>What is missing could not be read. {error}</Signal>}
          {!plan && !error && <Skeleton rows={3} lead />}
          {plan && (plan.models > 0
            ? <div className="d-settings"><SettingRow icon={Box} label={`${plural(plan.models, 'model')} in the models folder`} desc="Find more, load one or let one go in Models." /></div>
            : <GettingStarted plan={plan} again={again} inSetup />)}
        </Page>
      )}
      {at === 'voice' && <Part title="Speech and voice" state={state.voice} to="/voice" label="Voice" what="For dictation, for talking with a model, and for answers read aloud. All of it runs on this computer." meta={voice && !voice.ready ? `About ${(voice.missing_bytes / 1e9).toFixed(1)} GB, from Hugging Face.` : 'From Hugging Face.'} />}
      {at === 'browser' && <Part title="Built-in browser" state={state.browser} to="/browser" label="Browser" what="For pages that need JavaScript, and for the Browser screen. It keeps its own profile, apart from your own browser." meta={browser?.kept?.version ? `Version ${browser.kept.version}.` : 'Chrome for Testing, from Google.'} />}
    </Screen>
  )
}

export const feature: Feature = { id: 'setup', title: 'Setup', icon: HardDrive, group: 'system', order: 5, path: 'setup', Page: SetupPage }
