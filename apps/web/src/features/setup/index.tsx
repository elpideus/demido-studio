import { HardDrive } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { useCore } from '@/data/core'
import { useCoreData } from '@/data/read'
import type { CoreSystem } from '@/data/core'
import { Button, Facts, Glyph, Page, Section, Signal } from '@/ui'
import { Runtime } from './runtime'
import { GettingStarted, useSetupPlan } from '@/features/sessions/start'
import { open } from '@/desktop/store'

/** This computer, read by the core. */
function Computer({ version }: { version: string }) {
  const { data, error, again } = useCoreData<CoreSystem>('/system', true)
  if (error) return <Signal level="caution" actions={<Button size="sm" onClick={again}>Try again</Button>}>The core could not read this computer: {error}</Signal>
  if (!data) return <p className="d-text-secondary"><Glyph name="task-running" /> Reading this computer…</p>
  const r = data.runtime
  return (
    <div className="d-card"><div className="d-card__body app-stack">
      <div className="app-row"><span className="d-badge" data-tone="success"><Glyph name="task-done" />Read from this computer</span><span className="d-type-caption d-text-tertiary">by Demido's core {version}, just now</span><span className="app-spacer" /><Button size="sm" variant="ghost" onClick={again}>Read again</Button></div>
      <Facts rows={[
        ...data.gpus.map((g): [string, string] => ['Graphics', [g.name, g.shares_memory ? "shares the computer's memory" : g.vram_gb != null ? `${g.vram_gb.toFixed(1)} GB${g.vram_used_gb != null ? ` (${g.vram_used_gb.toFixed(1)} GB in use)` : ''}` : null, g.driver && `driver ${g.driver}`, g.cuda && `supports CUDA ${g.cuda}`].filter(Boolean).join(' · ')]),
        ...(data.gpus.length ? [] : [['Graphics', 'none that can run models was found'] as [string, string]]),
        ['Processor', `${data.cpu.model} · ${data.cpu.threads} threads${data.cpu.features.length ? ` · ${data.cpu.features.join(', ')}` : ''}`],
        ['Memory', `${data.memory.total_gb.toFixed(1)} GB, ${data.memory.available_gb.toFixed(1)} GB free`],
        ['System', `${data.os.name} ${data.os.version} · kernel ${data.os.kernel} · ${data.os.arch}`],
      ]} />
      <div>
        <p className="d-list__label" style={{ paddingInline: 0 }}>Model runtime for this computer</p>
        <p><strong>{r.recommended.name}</strong> <span className="d-badge">Recommended</span></p>
        <p className="d-text-secondary">{r.recommended.why}</p>
        <p className="d-type-caption d-text-tertiary d-mono">{r.recommended.file}</p>
        {r.others.length > 0 && <p className="d-type-caption d-text-secondary">Would also run: {r.others.map((b) => b.name.replace(`${r.runtime} · `, '')).join(', ')}.</p>}
        <p className="d-type-caption d-text-tertiary">From {r.source.replace('https://', '')}. Demido downloads it from there; it does not ship it.</p>
      </div>
    </div></div>
  )
}

/** The models folder, and the first model offered while it is empty (F31). */
function FirstModel() {
  const { plan, error, again } = useSetupPlan()
  if (error) return <Signal level="caution" actions={<Button size="sm" onClick={again}>Try again</Button>}>{error}</Signal>
  if (!plan) return <p className="d-text-secondary"><Glyph name="task-running" /> Looking…</p>
  if (plan.models > 0) return <div className="d-card"><div className="d-card__body app-row"><Glyph name="task-done" /><span>{plan.models === 1 ? 'One model' : `${plan.models} models`} in the models folder.</span><span className="app-spacer" /><Button size="sm" onClick={() => open('/models')}>Models</Button></div></div>
  return <div className="d-card"><div className="d-card__body"><GettingStarted plan={plan} again={again} /></div></div>
}

interface VoiceState { ready: boolean; missing_bytes: number; whisper: boolean; downloading: unknown; problem: string | null }
interface BrowserState { offered: boolean; kept: { version?: string } | null; downloading: unknown }

/** Speech, the voice and the browser, as the core has them; each is downloaded on its own screen, where it is used. */
function Parts() {
  const voice = useCoreData<VoiceState>('/voice', true).data
  const browser = useCoreData<BrowserState>('/browser', true).data
  const rows: { id: string; name: string; what: string; state: 'installed' | 'available' | 'busy' | 'unknown'; meta: string; screen: string; label: string }[] = [
    { id: 'voice', name: 'Speech and voice', what: 'For dictation, talking with a model, and answers read aloud.', state: !voice ? 'unknown' : voice.downloading ? 'busy' : voice.ready ? 'installed' : 'available', meta: voice && !voice.ready ? `about ${(voice.missing_bytes / 1e9).toFixed(1)} GB from Hugging Face` : 'From Hugging Face', screen: '/voice', label: 'Voice' },
    { id: 'browser', name: 'Built-in browser', what: 'For pages that need JavaScript, and for the Browser screen.', state: !browser ? 'unknown' : browser.downloading ? 'busy' : browser.kept ? 'installed' : 'available', meta: browser?.kept?.version ? `version ${browser.kept.version}` : 'Chrome for Testing, from Google', screen: '/browser', label: 'Browser' },
  ]
  return (
    <div className="d-settings">
      {rows.map((p) => (
        <div key={p.id} className="d-setting">
          <div className="d-setting__text">
            <span className="d-setting__label"><Glyph name={p.state === 'installed' ? 'task-done' : p.state === 'busy' ? 'task-running' : 'task-pending'} label={p.state} />{p.name}</span>
            <span className="d-setting__desc">{p.what}</span>
            <span className="d-setting__desc d-text-tertiary">{p.state === 'installed' ? 'Downloaded. ' : p.state === 'busy' ? 'Downloading. ' : ''}{p.meta}</span>
          </div>
          <div className="d-setting__control"><Button size="sm" variant={p.state === 'available' ? 'primary' : 'ghost'} onClick={() => open(p.screen)}>{p.state === 'available' ? `Get it in ${p.label}` : p.label}</Button></div>
        </div>
      ))}
    </div>
  )
}

function SetupPage() {
  const core = useCore()
  return (
    <Page narrow title="Setup" lead="This computer, and the parts Demido runs on it."
      about="Demido itself is small. The heavy parts are downloaded to your computer from the people who make them, so you get exactly their files and only the ones you need.">
      <Section title="This computer" hint="Read by the core.">{core.state === 'ready' && <Computer version={core.version} />}</Section>
      <Section title="Model runtime" hint="Installed by the core."><Runtime /></Section>
      <Section title="A model" hint="From the models folder, and Hugging Face for a first one."><FirstModel /></Section>
      <Section title="Other parts" hint="Nothing here is bundled with Demido: each is downloaded where it is used."><Parts /></Section>
      <Signal level="note">On a server without a screen the same setup runs in the terminal: <code>demido setup</code>. It installs the same runtime and downloads the same first model.</Signal>
    </Page>
  )
}

export const feature: Feature = { id: 'setup', title: 'Setup', icon: HardDrive, group: 'system', order: 5, path: 'setup', Page: SetupPage }
