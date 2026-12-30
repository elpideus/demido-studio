/* Settings: a category at a time, or everything that answers to a person's own words. */
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { useLocation, useNavigate, useParams } from 'react-router'
import type { LucideIcon } from 'lucide-react'
import { ArrowUpRight, SearchX, Settings as SettingsIcon } from 'lucide-react'
import { allFeatures, type Feature } from '@/app/registry'
import type { CoreSetting } from '@/data/core'
import { answers } from '@/data/find'
import { useSettings } from '@/data/settings'
import { Button, Empty, Icon, SettingRow, Skeleton } from '@/ui'
import { Find, Group, List, Place } from '@/ui/list'
import { useSearched, useThingShown } from '@/ui/searched'
import { Main, Screen, Side } from '@/ui/screen'
import { GROUPS, OTHER, SIGNS, type Category } from './plan'
import { CoreRow, FULL, INSIDE_ANOTHER, OwnRow } from './rows'
import type { SettingDef, SettingsSection } from './schema'
import { OTHER_WORDS } from './words'
import './settings.css'

/** The sections of the settings that belong to no one feature. The others come from the features. */
const SECTIONS: SettingsSection[] = [
  {
    id: 'appearance', title: 'Appearance', order: 0,
    settings: [
      'appearance.look', 'appearance.layout', 'appearance.theme', 'appearance.accent', 'appearance.textSize',
      { id: 'appearance.desktop', type: 'switch', label: 'Desktop of windows', desc: 'Every screen in a window of its own, moved, sized and snapped freely, over a desktop with a dock.', default: true,
        details: 'Default on. A window can be pinned (kept above the others and held where it is), snapped to a half or a quarter by dragging it to an edge or a corner, maximized, minimized to the dock, taken out of Demido as a window of its own for another screen, and closed. The layout is kept for each computer. Off: one screen at a time, with the list of screens at the side.' },
      'appearance.home', 'appearance.dock', 'appearance.wallpaper', 'appearance.wallpaperFit', 'appearance.wallpaperDim',
    ],
  },
]

interface Shown { id: string; name: string; about: string; words: string; full: boolean; body: ReactNode }
interface ShownSection { id: string; title: string; lead?: string; icon: LucideIcon; group: string; parts: Category['parts']; leads?: string; rows: Shown[] }

/** One list from two sources: what the core declares, and what this window keeps for itself. What the core declares and
    nobody names is added under its section, so a new one needs no change here. */
function useSections(): ShownSection[] {
  const core = useSettings((s) => s.core)
  const known = useSettings((s) => s.sections)
  return useMemo(() => {
    const named = new Map<string, SettingsSection>()
    for (const s of [...SECTIONS, ...allFeatures().flatMap((f: Feature) => f.settings ?? [])]) named.set(s.id, s)
    const ids = new Set([...named.keys(), ...known.map((s) => s.id), ...Object.values(core).map((e) => e.def.section)])
    const placed = new Set([...named.values()].flatMap((s) => s.settings.filter((d): d is string => typeof d === 'string')))
    const section = (at: Category, group: string): ShownSection => {
      const own = named.get(at.id), theirs = known.find((s) => s.id === at.id)
      const title = at.title ?? own?.title ?? theirs?.title ?? at.id
      const row = (d: SettingDef | CoreSetting['def'], entry?: CoreSetting): Shown => ({
        id: d.id, name: d.label, about: d.desc, words: `${d.desc} ${d.details ?? ''} ${title} ${OTHER_WORDS[d.id] ?? ''}`, full: FULL.has(d.id),
        body: entry ? <CoreRow key={d.id} entry={entry} /> : <OwnRow key={d.id} def={d as SettingDef} />,
      })
      const rows = (own?.settings ?? []).flatMap((d) => (typeof d !== 'string' ? [row(d)] : core[d] ? [row(core[d].def, core[d])] : []))
      for (const e of Object.values(core)) if (e.def.section === at.id && !placed.has(e.def.id) && !INSIDE_ANOTHER.has(e.def.id)) rows.push(row(e.def, e))
      return { id: at.id, title, lead: own?.lead ?? theirs?.lead ?? undefined, icon: at.icon, group, parts: at.parts, leads: at.leads, rows }
    }
    const plan = GROUPS.flatMap((g) => g.categories.map((c) => { ids.delete(c.id); return section(c, g.title) }))
    return [...plan, ...[...ids].map((id) => section({ id, icon: OTHER }, 'Demido'))].filter((s) => s.rows.length)
  }, [core, known])
}

/** Every setting there is, for the search across all of Demido: its name, the words it is found by, and where it is. */
export function useEverySetting(): { id: string; name: string; words: string; section: string; sectionId: string; icon: LucideIcon }[] {
  const sections = useSections()
  return useMemo(() => sections.flatMap((s) => s.rows.map((r) => ({ id: r.id, name: r.name, words: r.words, section: s.title, sectionId: s.id, icon: SIGNS[r.id] ?? s.icon }))), [sections])
}

/** A category's settings, those that belong together in one card under a heading; a picker of pictures stands by itself. */
function Rows({ section }: { section: ShownSection }) {
  const inPart = new Set(section.parts?.flatMap((p) => p.ids))
  const cards: { title?: string; rows: Shown[] }[] = []
  const free = section.rows.filter((r) => !inPart.has(r.id) && !r.full)
  if (free.length) cards.push({ rows: free })
  for (const p of section.parts ?? []) {
    const rows = p.ids.flatMap((id) => section.rows.filter((r) => r.id === id))
    if (rows.length) cards.push({ title: p.title, rows })
  }
  const pictures = section.rows.filter((r) => r.full)
  return (
    <>
      {pictures.slice(0, 1).map((r) => <div key={r.id} data-setting={r.id}>{r.body}</div>)}
      {cards.map((c, i) => <Card key={c.title ?? i} title={c.title} rows={c.rows} />)}
      {pictures.slice(1).map((r) => <div key={r.id} data-setting={r.id}>{r.body}</div>)}
    </>
  )
}
function Card({ title, rows }: { title?: ReactNode; rows: Shown[] }) {
  return (
    <section className="set__part">
      {title && <h2 className="set__title">{title}</h2>}
      <div className="d-settings">{rows.map((r) => <div key={r.id} data-setting={r.id}>{r.body}</div>)}</div>
    </section>
  )
}

export function SettingsPage() {
  const { '*': rest = '' } = useParams()
  const [wanted = '', one] = rest.split('/')
  const go = useNavigate()
  const { key } = useLocation()
  const [q, setQ] = useSearched()
  const sections = useSections()
  const read = useSettings((s) => s.sections.length > 0)
  const needle = q.trim()
  const found = useMemo(() => (needle ? sections.map((s) => ({ ...s, rows: s.rows.map((r) => [answers(needle, r.name, r.words), r] as const).filter(([n]) => n).sort(([a], [b]) => b - a).map(([, r]) => r) })).filter((s) => s.rows.length) : sections), [needle, sections])
  const at = sections.find((s) => s.id === wanted) ?? sections[0]
  const total = sections.reduce((n, s) => n + s.rows.length, 0)
  const hits = found.reduce((n, s) => n + s.rows.length, 0)
  const open = (id: string) => { setQ(''); go(`/settings/${id}`) }

  const page = useRef<HTMLDivElement>(null)
  // Another category starts at its top.
  useEffect(() => { page.current?.closest('.scr__scroll')?.scrollTo({ top: 0 }) }, [at?.id, needle])
  // Asked for one setting, by the search over all of Demido or by another screen: an old search does not hide it.
  useEffect(() => { if (one) setQ('') }, [one, key, setQ])
  useThingShown(page, one, read && !needle, 'setting')

  return (
    <Screen name="settings" place={at?.id} start={wanted ? 'main' : 'list'}>
      <Side icon={SettingsIcon} title="Settings" find={<Find value={q} onChange={setQ} label={read ? `Search ${total} settings` : 'Search settings'} />}>
        <List label="Settings">
          {GROUPS.map((g) => {
            const here = found.filter((s) => s.group === g.title)
            return here.length > 0 && (
              <Group key={g.title} label={g.title}>
                {here.map((s) => <Place key={s.id} icon={s.icon} name={s.title} count={needle ? s.rows.length : undefined} current={!needle && s.id === at?.id} opens={!s.leads} end={s.leads && !needle ? <Icon icon={ArrowUpRight} size="sm" label="Opens in a window of its own" /> : undefined} onSelect={() => (s.leads && !needle ? go(s.leads) : open(s.id))} />)}
              </Group>
            )
          })}
        </List>
      </Side>
      <Main title={needle ? `“${needle}”` : (at?.title ?? 'Settings')} sub={needle ? (hits === 1 ? '1 setting' : `${hits} settings`) : undefined}>
        <div className="app-page">
          <div className="app-page__inner app-page__inner--narrow set" ref={page}>
            {!read ? <Skeleton rows={8} /> : needle ? (
              found.length ? found.map((s) => <Card key={s.id} title={<button type="button" className="set__to" onClick={() => open(s.id)}>{s.title}</button>} rows={s.rows.map((r) => (r.full ? { ...r, body: <SettingRow icon={SIGNS[r.id]} label={r.name} desc={r.about}><Button size="sm" onClick={() => open(`${s.id}/${r.id}`)}>Choose</Button></SettingRow> } : r))} />)
                : <Empty icon={SearchX} title={`No setting answers to “${needle}”`} text="Their names, what they do, and what other programs call them are all searched. Try another word." action={<Button onClick={() => setQ('')}>Show all settings</Button>} />
            ) : at && <>{at.lead && <p className="app-page__lead">{at.lead}</p>}<Rows section={at} /></>}
          </div>
        </div>
      </Main>
    </Screen>
  )
}

export const feature: Feature = { id: 'settings', title: 'Settings', icon: SettingsIcon, group: 'system', order: 9, path: 'settings', Page: SettingsPage }
