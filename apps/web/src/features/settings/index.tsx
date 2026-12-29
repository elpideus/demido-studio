import { useEffect, useMemo, useState, type ComponentType, type ReactNode } from 'react'
import { SearchX, Search, Settings as SettingsIcon } from 'lucide-react'
import { allFeatures, type Feature } from '@/app/registry'
import type { CoreSetting } from '@/data/core'
import { setSetting, useSetting, useSettings } from '@/data/settings'
import { Brief, Empty, Icon, NotBuilt, Page, Segmented, Select, SettingRow, Skeleton, Slider, Switch } from '@/ui'
import type { SettingDef, SettingsSection } from './schema'
import { OTHER_WORDS } from './words'
import { answers } from '@/data/find'
import { DockApps, LayoutPicker, ThemePicker } from './look'
import { WallpaperPicker } from './wallpaper'
import { readPlaces, usePlaces } from '@/data/places'
import { readProfiles, useBrowser, watchBrowser } from '@/data/browser'
import { readLocal, useLocal } from '@/data/local-models'
import { chosenModels, useProviders } from '@/data/providers'
import { readSeers, useSight, type Seers } from '@/data/sight'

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
/** The sections of the settings that belong to no one feature. The others come from the features. */
const SECTIONS: SettingsSection[] = [
  {
    id: 'appearance', title: 'Appearance', order: 0,
    settings: [
      'appearance.look', 'appearance.theme', 'appearance.accent',
      { id: 'appearance.desktop', type: 'switch', label: 'Desktop of windows', desc: 'Every screen in a window of its own, moved, sized and snapped freely, over a desktop with a dock.', default: true,
        details: 'Default on (DECISIONS I). Each window can be pinned (kept above the others and held where it is), snapped to a half or a quarter by dragging it to an edge or a corner, maximized, minimized to the dock, taken out of Demido as a window of its own for another screen (its ⧉ button, or dragged past the edge), and closed; where they are is kept, so the desktop comes back as it was. Ctrl+Alt with the arrows snaps the window in front, Ctrl+Alt+P pins it, Ctrl+Alt+W closes it, Ctrl+Alt+Tab goes to the next. Off: the rail and its screens, as before. Changing this starts the window again.' },
      'appearance.textSize',
    ],
  },
  { id: 'models', title: 'Models and memory', lead: 'Models load only when needed and unload when idle.', order: 2, settings: ['models.idleUnload', 'models.reserve'] },
  { id: 'permissions', title: 'Permissions', lead: 'What Demido may do without asking.', order: 3, settings: ['permissions.level'] },
  { id: 'context', title: 'Context and compaction', order: 4, settings: ['context.autoCompact', 'context.compactAt'] },
  { id: 'server', title: 'Server and remote use', lead: 'Use Demido from a browser or another computer.', order: 8, settings: ['server.address'] },
]

// ───────────── settings this window keeps for itself ─────────────
function Switched({ def }: { def: SettingDef & { type: 'switch' } }) {
  return <Switch label={def.label} checked={useSetting(def.id, def.default)} onChange={(v) => setSetting(def.id, v)} />
}
function Chosen({ def }: { def: SettingDef & { type: 'select' } }) {
  return <Select label={def.label} value={useSetting(def.id, def.default)} onChange={(v) => setSetting(def.id, v)} options={def.options} />
}
function OwnRow({ def }: { def: SettingDef }) {
  const value = useSettings((s) => s.own[def.id])
  const changed = def.type !== 'custom' && value !== undefined && value !== def.default
  return (
    <SettingRow label={def.label} desc={def.desc} details={def.details} changed={changed} onReset={() => setSetting(def.id, undefined)}>
      {def.type === 'switch' ? <Switched def={def} /> : def.type === 'select' ? <Chosen def={def} /> : <def.Control />}
    </SettingRow>
  )
}

// ───────────── settings the core declares: drawn from the core's own description ─────────────
/** Controls with a shape of their own, by setting id. Everything else is drawn from the setting's kind. */
const OWN_CONTROL: Record<string, ComponentType> = { 'appearance.accent': AccentControl, 'appearance.look': ThemePicker, 'appearance.layout': LayoutPicker, 'appearance.dock': DockApps, 'notes.vault': NotesVault, 'browser.profile': BrowserProfile, 'appearance.wallpaper': WallpaperPicker, 'apps.model': AppsModel, 'models.describedBy': DescribedBy }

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
  const providers = useProviders((s) => s.providers)
  useEffect(() => { if (!local) void readLocal() }, [local])
  const options = [
    { value: '', label: 'The one new sessions start with' },
    ...(local?.models ?? []).map((m) => ({ value: m.id, label: `${m.id} · on this computer` })),
    ...chosenModels(providers).map((m) => ({ value: m.id, label: `${m.name} · ${m.provider}` })),
  ]
  if (chosen && !options.some((o) => o.value === chosen)) options.push({ value: chosen, label: `${chosen} (not here now)` })
  return <Select label="The model apps ask" value={chosen} onChange={(v) => setSetting('apps.model', v || undefined)} options={options} />
}
/** The model that describes pictures for models that cannot see (DECISIONS L37): one that sees here, the best measured
    first, or one elsewhere that reads pictures, which costs money; or Demido's choice. */
function DescribedBy() {
  const chosen = useSetting<string>('models.describedBy', '')
  const changed = useSight((s) => s.changed)
  const local = useLocal((s) => s.list)
  const providers = useProviders((s) => s.providers)
  const [seers, setSeers] = useState<Seers | null>(null)
  useEffect(() => { readSeers().then(setSeers, () => setSeers(null)) }, [changed, local])
  const options = [
    { value: '', label: seers?.seers.length ? `The best here that sees (now ${seers.seers[0].id})` : 'The best here that sees (none now)' },
    ...(seers?.seers ?? []).map((m) => ({ value: m.id, label: `${m.id} · ${m.sight ? `${m.sight[0]} of ${m.sight[1]} right` : 'not tried yet'}` })),
    ...chosenModels(providers).filter((m) => m.takes.includes('images')).map((m) => ({ value: m.id, label: `${m.name} · ${m.provider}, costs money` })),
  ]
  if (chosen && !options.some((o) => o.value === chosen)) options.push({ value: chosen, label: seers ? `${chosen} (not here now, or it cannot see)` : chosen })
  return <Select label="Pictures for models that cannot see are described by" value={chosen} onChange={(v) => setSetting('models.describedBy', v)} options={options} />
}
/** The sign-ins a new session's browser uses (DECISIONS Z20): one of the person's sets, or Private. */
function BrowserProfile() {
  const chosen = useSetting<string>('browser.profile', 'mine')
  const profiles = useBrowser((s) => s.profiles)
  useEffect(() => { watchBrowser(); if (!profiles) void readProfiles() }, [profiles])
  const options = (profiles ?? []).map((p) => ({ value: p.id, label: p.private ? 'Private: nothing of yours' : p.name }))
  if (!options.some((o) => o.value === chosen)) options.unshift({ value: chosen, label: profiles ? 'A set since deleted: Mine is used' : 'Reading the sets…' })
  return <Select label="Sign-ins for new sessions" value={chosen} onChange={(v) => setSetting('browser.profile', v)} options={options} />
}
/** Controls that take the row's whole width, under its words. */
const FULL = new Set(['appearance.look', 'appearance.layout', 'appearance.dock', 'appearance.wallpaper'])
/** What the system's accent is, said under the Accent setting: Automatic follows it. */
function SystemAccentNote() {
  const seen = useSettings((s) => s.systemAccent)
  if (!seen) return null
  if (!seen.here) return <> This window is on another computer than the core, so your system's accent cannot be read here.</>
  if (!seen.supported) return <> Reading the system accent on this system: <NotBuilt /></>
  if (!seen.accent) return <> Your system reports no accent colour.</>
  return <> Your system reports <span className="app-swatch" style={{ background: seen.accent }} aria-hidden="true" /> <code>{seen.accent}</code>.</>
}
/** Words added under a setting's description, by setting id. */
const OWN_NOTE: Record<string, ComponentType> = { 'appearance.accent': SystemAccentNote }
/** Settings that are shown inside another setting's control, so they get no row of their own. */
const INSIDE_ANOTHER = new Set(['appearance.accentCustom'])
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

function CoreRow({ entry }: { entry: CoreSetting }) {
  const { def } = entry
  const Note = OWN_NOTE[def.id]
  return (
    <SettingRow label={def.label} desc={<>{def.desc}{Note && <Note />} {!def.built && <NotBuilt />}</>} details={def.details ?? undefined} changed={entry.changed} onReset={() => setSetting(def.id, undefined)} wide={def.kind.type === 'slider'} full={FULL.has(def.id)}>
      <CoreControl entry={entry} />
    </SettingRow>
  )
}

interface Shown { key: string; name: string; words: string; body: ReactNode }
interface ShownSection { id: string; title: string; lead?: string; order: number; rows: Shown[] }

function SettingsPage() {
  const [q, setQ] = useState('')
  const core = useSettings((s) => s.core)
  const coreSections = useSettings((s) => s.sections)
  /* One list from two sources: what the core declares, and what this window keeps for itself. What the core declares
     and no section names is added under its section, so a new one needs no change here. */
  const sections = useMemo<ShownSection[]>(() => {
    const placed = new Set<string>()
    const row = (title: string, d: SettingDef | CoreSetting['def'], core?: CoreSetting): Shown => (
      { key: d.id, name: d.label, words: `${d.desc} ${d.details ?? ''} ${title} ${OTHER_WORDS[d.id] ?? ''}`, body: core ? <CoreRow key={d.id} entry={core} /> : <OwnRow key={d.id} def={d as SettingDef} /> }
    )
    const out: ShownSection[] = [...SECTIONS, ...allFeatures().flatMap((f: Feature) => f.settings ?? [])].map((s) => ({
      id: s.id, title: s.title, lead: s.lead, order: s.order,
      rows: s.settings.flatMap((d) => {
        if (typeof d !== 'string') return [row(s.title, d)]
        placed.add(d)
        return core[d] ? [row(s.title, core[d].def, core[d])] : []
      }),
    }))
    for (const entry of Object.values(core)) {
      if (placed.has(entry.def.id) || INSIDE_ANOTHER.has(entry.def.id)) continue
      let section = out.find((s) => s.id === entry.def.section)
      if (!section) {
        const known = coreSections.find((s) => s.id === entry.def.section)
        section = { id: entry.def.section, title: known?.title ?? entry.def.section, lead: known?.lead ?? undefined, order: 9, rows: [] }
        out.push(section)
      }
      section.rows.push(row(section.title, entry.def, entry))
    }
    return out.sort((a, b) => a.order - b.order)
  }, [core, coreSections])
  const needle = q.trim()
  const read = coreSections.length > 0
  const shown = !read ? [] : sections.map((s) => ({ ...s, rows: s.rows.filter((r) => !needle || answers(needle, r.name, r.words)) })).filter((s) => s.rows.length)
  const total = sections.reduce((n, s) => n + s.rows.length, 0)
  return (
    <div className="app-split">
      <aside className="app-side" aria-label="Settings sections">
        <div className="app-side__head"><span className="d-type-headline">Settings</span></div>
        <label className="d-input-wrap">
          <Icon icon={Search} />
          <input className="d-input" type="search" placeholder={`Search ${total} settings`} aria-label="Search settings" value={q} onChange={(e) => setQ(e.target.value)} />
        </label>
        <div className="app-side__scroll">
          <ul className="d-list">
            {shown.map((s) => (
              <li key={s.id}>
                <a className="d-row d-row--compact" href={`#/settings`} onClick={(e) => { e.preventDefault(); e.currentTarget.ownerDocument.getElementById(`set-${s.id}`)?.scrollIntoView({ block: 'start' }) }}>
                  <span className="d-row__text"><span className="d-row__title">{s.title}</span></span>
                  <span className="d-row__meta">{s.rows.length}</span>
                </a>
              </li>
            ))}
          </ul>
        </div>
        <div className="app-side__foot">
          <Brief className="" text="Every setting is here. Nothing is hidden behind an advanced mode: detail is one step away, under Details. Most are kept by the core: saved on this computer, and the same in every window. A few are about this window alone, and stay in this browser." />
        </div>
      </aside>
      <Page narrow title="Settings" lead="Each row says what it does. A changed one resets with one press." about="Details, under a row, gives the default, the range and the trade-off.">
        {!read ? <Skeleton rows={8} /> : shown.map((s) => (
          <section key={s.id} id={`set-${s.id}`} className="d-settings" style={{ scrollMarginTop: 'var(--d-space-16)' }}>
            <h2 className="d-settings__title">{s.title}{s.lead && <span style={{ textTransform: 'none', letterSpacing: 0, fontWeight: 'var(--d-font-weight-small)' }}> · {s.lead}</span>}</h2>
            {s.rows.map((r) => r.body)}
          </section>
        ))}
        {read && !shown.length && <Empty icon={SearchX} title={`No setting matches “${q}”`} text="Try another word: every setting's name and description is searched." />}
      </Page>
    </div>
  )
}

export const feature: Feature = { id: 'settings', title: 'Settings', icon: SettingsIcon, group: 'system', order: 9, path: 'settings', Page: SettingsPage }
