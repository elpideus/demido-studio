/* A setting as a row: its sign, its name, what it does, and its control. One the core declares is drawn from the core's own
   description; one this window keeps for itself, from its feature's. */
import { useEffect, useState, type ComponentType } from 'react'
import type { CoreSetting } from '@/data/core'
import { setSetting, useSetting, useSettings } from '@/data/settings'
import { Choices, NotBuilt, Segmented, Select, SettingRow, Slider, Switch } from '@/ui'
import { LEVELS } from '@/data/levels'
import { readPlaces, usePlaces } from '@/data/places'
import { newSessionsUse, readProfiles, useBrowser, watchBrowser } from '@/data/browser'
import { readLocal, useLocal } from '@/data/local-models'
import { FIRST_MODEL, useFirstNow, useModelChoices } from '@/data/model-choices'
import { useCalled } from '@/data/model-names'
import type { Level } from '@/data/real-sessions'
import { costsMoney, useChosenModels, whatItCosts } from '@/data/providers'
import { inTheDesktopApp } from '@/data/schedules'
import { askKeyRefused, useAskKey } from '@/data/shell'
import { readSeers, useSight, type Seers } from '@/data/sight'
import { DockApps, LayoutPicker, ThemePicker } from './look'
import { SIGNS } from './plan'
import type { SettingDef } from './schema'
import { WallpaperPicker } from './wallpaper'

// ───────────── the accent control: the one setting with a shape of its own ─────────────
function AccentControl() {
  const mode = useSetting<string>('appearance.accent', 'auto')
  const custom = useSetting<string>('appearance.accentCustom', '#68efaf')
  return (
    <>
      {mode === 'custom' && <input className="d-colorwell" type="color" aria-label="Custom accent colour" value={custom} onChange={(e) => setSetting('appearance.accentCustom', e.target.value)} />}
      <Select label="Accent colour" value={mode} onChange={(v) => setSetting('appearance.accent', v)} options={[{ value: 'auto', label: 'Automatic' }, { value: 'green', label: 'Demido green' }, { value: 'custom', label: 'Custom' }]} />
    </>
  )
}
// ───────────── settings this window keeps for itself ─────────────
function Switched({ def }: { def: SettingDef & { type: 'switch' } }) {
  return <Switch label={def.label} checked={useSetting(def.id, def.default)} onChange={(v) => setSetting(def.id, v)} />
}
function Chosen({ def }: { def: SettingDef & { type: 'select' } }) {
  return <Select label={def.label} value={useSetting(def.id, def.default)} onChange={(v) => setSetting(def.id, v)} options={def.options} />
}
export function OwnRow({ def }: { def: SettingDef }) {
  const value = useSettings((s) => s.own[def.id])
  const changed = def.type !== 'custom' && value !== undefined && value !== def.default
  return (
    <SettingRow icon={SIGNS[def.id]} label={def.label} desc={def.desc} details={def.details} changed={changed} onReset={() => setSetting(def.id, undefined)}>
      {def.type === 'switch' ? <Switched def={def} /> : def.type === 'select' ? <Chosen def={def} /> : <def.Control />}
    </SettingRow>
  )
}

// ───────────── settings the core declares: drawn from the core's own description ─────────────
/** Controls with a shape of their own, by setting id. Everything else is drawn from the setting's kind. */
const OWN_CONTROL: Record<string, ComponentType> = { 'permissions.level': LevelChoice, 'appearance.accent': AccentControl, 'appearance.look': ThemePicker, 'appearance.layout': LayoutPicker, 'appearance.dock': DockApps, 'notes.vault': NotesVault, 'browser.profile': BrowserProfile, 'appearance.wallpaper': WallpaperPicker, 'apps.model': AppsModel, 'models.describedBy': DescribedBy, 'sessions.model': FirstModel }

/** The model new sessions begin with, and Demido's own window. */
function FirstModel() {
  const chosen = useSetting<string>(FIRST_MODEL, '')
  const choices = useModelChoices(true)
  const called = useCalled()
  const options = [{ value: '', label: 'One on this computer' }, ...choices.map((c) => ({ ...c, label: [c.label, whatItCosts(c.value)].filter(Boolean).join(', ') }))]
  if (chosen && !choices.some((c) => c.value === chosen)) options.push({ value: chosen, label: `${called(chosen)}, not here now` })
  return <Select label="Begin new sessions with" value={chosen} onChange={(v) => setSetting(FIRST_MODEL, v)} options={options} />
}
/** Who that is just now, where the person left it to Demido or chose one that is not there. */
function FirstNote() {
  const chosen = useSetting<string>(FIRST_MODEL, ''), called = useCalled(), now = useFirstNow()
  if (!now?.model || now.chosen) return null
  return <> {chosen ? `${called(chosen)} is not here now, so ${called(now.model)} answers.` : `Now that is ${called(now.model)}.`}</>
}
/** How much a model may do, each level with what it means: too much hangs on it for a name alone. */
function LevelChoice() {
  const level = useSetting<Level>('permissions.level', 'balanced')
  return <Choices label="New sessions start at" value={level} onChange={(v) => setSetting('permissions.level', v)} options={(Object.keys(LEVELS) as Level[]).map((l) => ({ value: l, label: LEVELS[l].label, text: LEVELS[l].text, icon: LEVELS[l].icon }))} />
}
/** Which vault models keep notes in (DECISIONS I11): one of the vaults, or none. */
function NotesVault() {
  const chosen = useSetting<string>('notes.vault', 'vault')
  const places = usePlaces((s) => s.places)
  useEffect(() => { if (!places) void readPlaces() }, [places])
  const vaults = (places ?? []).filter((p) => p.kind === 'vault')
  const options = [...vaults.map((v) => ({ value: v.id, label: v.name })), { value: '', label: 'None: no note tools' }]
  if (chosen && !vaults.some((v) => v.id === chosen)) options.unshift({ value: chosen, label: places ? 'A vault no longer in Files' : 'Reading the vaults…' })
  return <Select label="Notes for models" value={chosen} onChange={(v) => setSetting('notes.vault', v)} options={options} />
}
/** The model apps ask (DECISIONS I16): one of the person's models, or the one new sessions start with. */
function AppsModel() {
  const chosen = useSetting<string>('apps.model', '')
  const local = useLocal((s) => s.list)
  const others = useChosenModels()
  useEffect(() => { if (!local) void readLocal() }, [local])
  const options = [
    { value: '', label: 'The one new sessions start with' },
    ...(local?.models ?? []).map((m) => ({ value: m.id, label: `${m.id} · on this computer` })),
    ...others.map((m) => ({ value: m.id, label: `${m.name} · ${m.server ?? m.provider}` })),
  ]
  if (chosen && !options.some((o) => o.value === chosen)) options.push({ value: chosen, label: `${chosen} (not here now)` })
  return <Select label="The model apps ask" value={chosen} onChange={(v) => setSetting('apps.model', v || undefined)} options={options} />
}
/** The model that describes pictures for models that cannot see (DECISIONS L37): one that sees here, the best measured
    first, one on a server of the person's own, or one elsewhere that reads pictures, which costs money; or Demido's choice. */
function DescribedBy() {
  const chosen = useSetting<string>('models.describedBy', '')
  const changed = useSight((s) => s.changed)
  const local = useLocal((s) => s.list)
  const others = useChosenModels()
  const [seers, setSeers] = useState<Seers | null>(null)
  useEffect(() => { readSeers().then(setSeers, () => setSeers(null)) }, [changed, local])
  const options = [
    { value: '', label: seers?.seers.length ? `The best here that sees (now ${seers.seers[0].id})` : 'The best here that sees (none now)' },
    ...(seers?.seers ?? []).map((m) => ({ value: m.id, label: `${m.id} · ${m.sight ? `${m.sight[0]} of ${m.sight[1]} right` : 'not tried yet'}` })),
    ...others.filter((m) => m.takes.includes('images')).map((m) => ({ value: m.id, label: costsMoney(m.id) ? `${m.name} · ${m.provider}, costs money` : `${m.name} · ${m.server}` })),
  ]
  if (chosen && !options.some((o) => o.value === chosen)) options.push({ value: chosen, label: seers ? `${chosen} (not here now, or it cannot see)` : chosen })
  return <Select label="Pictures for models that cannot see are described by" value={chosen} onChange={(v) => setSetting('models.describedBy', v)} options={options} />
}
/** The sign-ins a new session's browser uses (DECISIONS Z20): one of the person's sets, or Private. */
function BrowserProfile() {
  const chosen = useSetting<string>('browser.profile', 'mine')
  const profiles = useBrowser((s) => s.profiles)
  useEffect(() => { watchBrowser(); if (!profiles) void readProfiles() }, [profiles])
  return <Select label="Sign-ins for new sessions" value={chosen} onChange={(v) => setSetting('browser.profile', v)} options={newSessionsUse(profiles, chosen)} />
}
/** Settings that need the page's width (a picker of pictures, choices with a line each): a part of the page, not a row in a card. */
export const FULL = new Set(['permissions.level', 'appearance.look', 'appearance.layout', 'appearance.dock', 'appearance.wallpaper'])
/** What the system's accent is, said under the Accent setting: Automatic follows it. */
function SystemAccentNote() {
  const seen = useSettings((s) => s.systemAccent)
  if (!seen) return null
  if (!seen.here) return <> This window is on another computer than the core, so your system's accent cannot be read here.</>
  if (!seen.supported) return <> Reading the system accent on this system: <NotBuilt /></>
  if (!seen.accent) return <> Your system reports no accent colour.</>
  return <> Your system reports <span className="app-swatch" style={{ background: seen.accent }} aria-hidden="true" /> <code>{seen.accent}</code>.</>
}
/** How the key for the whole computer stands (DECISIONS F49): only the desktop app has one, and the system may refuse it. */
function AskKeyNote() {
  const at = useAskKey((s) => s.at)
  const chosen = useSetting<string>('desktop.askKey', 'off')
  if (!inTheDesktopApp()) return <> It is a key of the desktop app: this browser has none.</>
  if (chosen === 'off' || !at || at.state === 'off') return null
  if (at.state === 'asking') return <> Waiting for your system, which may ask you about it.</>
  if (at.state === 'refused') return <> <b>{askKeyRefused(at)}</b></>
  return at.by ? <> On. Your system keeps this key and says it is: {at.by}. It is changed in the system’s own settings.</> : <> On.</>
}
/** Words added under a setting's description, by setting id. */
const OWN_NOTE: Record<string, ComponentType> = { 'appearance.accent': SystemAccentNote, 'desktop.askKey': AskKeyNote, [FIRST_MODEL]: FirstNote }
/** Settings that are shown inside another setting's control, so they get no row of their own. */
export const INSIDE_ANOTHER = new Set(['appearance.accentCustom'])
/** A choice between a few short words reads faster side by side than in a list. */
const fitsSideBySide = (options: { label: string }[]) => options.length <= 4 && options.reduce((n, o) => n + o.label.length, 0) <= 32

function CoreControl({ entry }: { entry: CoreSetting }) {
  const { def, value } = entry
  const Own = OWN_CONTROL[def.id]
  if (Own) return <Own />
  const kind = def.kind
  switch (kind.type) {
    case 'switch':
      return <Switch label={def.label} checked={Boolean(value)} onChange={(v) => setSetting(def.id, v)} />
    case 'select':
      return fitsSideBySide(kind.options)
        ? <Segmented label={def.label} small value={String(value)} onChange={(v) => setSetting(def.id, v)} options={kind.options} />
        : <Select label={def.label} value={String(value)} onChange={(v) => setSetting(def.id, v)} options={kind.options} />
    case 'slider':
      return <Slider label={def.label} value={Number(value)} onChange={(v) => setSetting(def.id, v)} min={kind.min} max={kind.max} step={kind.step} format={(v) => (kind.unit === '%' ? `${v}%` : `${v} ${kind.unit}`)} mark={Number(def.default)} />
    case 'text':
      return <input className={`d-input${kind.code ? ' d-input--mono' : ''}`} style={{ width: '14rem' }} aria-label={def.label} type={kind.secret ? 'password' : 'text'} value={String(value)} onChange={(e) => setSetting(def.id, e.target.value)} />
    case 'colour':
      return <input className="d-colorwell" type="color" aria-label={def.label} value={String(value)} onChange={(e) => setSetting(def.id, e.target.value)} />
  }
}

export function CoreRow({ entry }: { entry: CoreSetting }) {
  const { def } = entry
  const Note = OWN_NOTE[def.id]
  return (
    <SettingRow icon={FULL.has(def.id) ? undefined : SIGNS[def.id]} label={def.label} desc={<>{def.desc}{Note && <Note />} {!def.built && <NotBuilt />}</>} details={def.details ?? undefined} changed={entry.changed} onReset={() => setSetting(def.id, undefined)} wide={def.kind.type === 'slider'} full={FULL.has(def.id)}>
      <CoreControl entry={entry} />
    </SettingRow>
  )
}
