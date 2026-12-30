/* Tools (DECISIONS C6 to C21; research notes 08 and 34): what models can use here. At the left where it comes from, then
   each thing in it; opened, it says what it does, whether models may use it, what it may reach and when they ask first.

   Demido's own abilities are built in (`built-in.ts`). An installed tool is a package checked against its publisher's
   signature, shut in with only what it asks for; it is looked at before it is installed (C20), an update must be signed with
   the same key, and what a model is told about it is the person's to change. A server (MCP) is someone else's program, run
   shut in for each use, or one at an address; its tools are used as the person said yes to them (C22 to C26). A skill is
   someone else's instructions, with the files and programs they speak of (C28). Lists of tools (C19) are signed files on the
   internet to install from. Each of them can be switched off without going away, everywhere or in one session (C27). */
import { useEffect, useRef, type ReactNode } from 'react'
import { useNavigate, useParams } from 'react-router'
import type { LucideIcon } from 'lucide-react'
import { Blocks, BookOpen, CloudCog, Download, ListPlus, Package, PackagePlus, Plug, Plus, Search, ShieldCheck, SlidersHorizontal, TriangleAlert, Wrench } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { answers } from '@/data/find'
import { AskBeside } from '@/features/sessions/ask-beside'
import { Button, Empty, Icon, Menu, Signal, Skeleton, type MenuEntry } from '@/ui'
import { shortTime } from '@/ui/format'
import { Find, Group, List, Place, Row, Some } from '@/ui/list'
import { Mid, Screen, Side, useScreen } from '@/ui/screen'
import { useSearched } from '@/ui/searched'
import { BUILT_IN } from './built-in'
import { begin, Doings } from './dialogs'
import { FindPage } from './find'
import { called, inShort, newerOf, serverCalled, useKept, useLatest } from './kept'
import { ChecksPage, flipEntry, InstalledPage, ListedPage, ListPage, menuOfInstalled, menuOfList, NothingYet, OwnPage, RulesPage, useGates, type Gate } from './pages'
import { FromTop, StayInList } from './part'
import { has, menuOfServer, ServerPage } from './server'
import { menuOfSkill, SkillPage } from './skill'
import { useBeside } from './try'
import './tools.css'

type PlaceId = 'built-in' | 'installed' | 'servers' | 'skills' | 'lists'
/** One row of a place, and the page it opens. */
interface Thing {
  id: string
  name: string
  sub?: string
  /** What else it answers to in the search. */
  words: string
  icon: LucideIcon
  end?: string
  badge?: string
  menu?: MenuEntry[]
  /** The heading it stands under. */
  group?: string
  groupMenu?: MenuEntry[]
  /** Something about the place rather than a thing in it: not what is open when nothing was chosen. */
  about?: boolean
  /** `inside`: one of the things it has, where it has pages for them. */
  page: (inside: string) => ReactNode
}
interface Whole { id: PlaceId; name: string; icon: LucideIcon; things: Thing[] | null; error: string | null; again: () => void; none: { title: string; text: string; label: string; act: () => void; also?: { label: string; act: () => void } } }

const FIRST: Record<PlaceId, true> = { 'built-in': true, installed: true, servers: true, skills: true, lists: true }
const isPlace = (s: string): s is PlaceId => s in FIRST
const BADGE: Record<Gate['may'], string | undefined> = { yes: undefined, waits: 'Not set up', off: 'Off' }

/** Everything that is here, place by place. */
function useEverything(go: (place: PlaceId, id?: string) => void): Whole[] {
  const { installed, servers, skills, lists } = useKept()
  const gates = useGates()
  const latest = useLatest()
  const own: Thing[] = [
    { id: 'rules', name: 'Using tools', sub: 'Whether, and how much without asking', icon: SlidersHorizontal, about: true, words: 'permissions level allow ask cautious balanced smart autonomous turn off all', page: () => <RulesPage /> },
    ...BUILT_IN.map((g): Thing => {
      const gate = gates.own(g)
      const menu = flipEntry(gate)
      return { id: g.id, name: g.name, sub: g.about, icon: g.icon, badge: BADGE[gate.may], group: g.in, menu, words: `${g.about} ${g.words} ${g.tools.map((t) => `${t.label} ${t.name}`).join(' ')}`, page: () => <OwnPage group={g} gate={gate} menu={menu} /> }
    }),
  ]
  const inst = installed.data && [
    { id: 'checks', name: 'Checks and updates', sub: 'Before a tool is installed, and after', icon: ShieldCheck, about: true, words: 'audit model looks safety signature update automatically', page: () => <ChecksPage tools={installed.data!} /> },
    ...installed.data.map((t): Thing => {
      const gate = gates.asks(t)
      return { id: t.manifest.name, name: called(t.manifest.name), sub: inShort(t.manifest.asks), icon: Wrench, badge: newerOf(t.manifest, latest[t.manifest.name]) ? 'Newer version' : BADGE[gate.may], menu: menuOfInstalled(t, gate), words: `${t.manifest.name} ${t.manifest.about} ${t.does} ${t.manifest.publisher}`, page: () => <InstalledPage tool={t} gate={gate} /> }
    }),
  ]
  const run = servers.data && [
    { id: FIND, name: 'Find a server', sub: 'In the official registry', icon: Search, about: true, words: 'registry search new mcp marketplace connector', page: () => <FindPage servers={servers.data!} onOpen={(name) => go('servers', name)} /> },
    ...servers.data.map((s): Thing => {
      const gate = gates.server(s)
      return { id: s.name, name: serverCalled(s), sub: s.wants && !s.tools.length ? 'Not signed in' : has(s), icon: s.address ? CloudCog : Plug, badge: s.wants ? 'Sign in' : s.changed && gate.may !== 'off' ? 'Changed' : BADGE[gate.may], menu: menuOfServer(s, gate), words: `${s.name} mcp server connector ${s.address ?? s.command} ${s.tools.map((t) => `${t.name} ${t.title ?? ''} ${t.description}`).join(' ')} ${(s.prompts ?? []).map((p) => `${p.name} ${p.title ?? ''}`).join(' ')} ${(s.resources ?? []).map((r) => `${r.name} ${r.title ?? ''}`).join(' ')}`, page: (inside) => <ServerPage server={s} gate={gate} inside={inside} /> }
    }),
  ]
  const said = skills.data?.map((s): Thing => {
    const gate = gates.skill(s)
    return { id: s.name, name: s.name, sub: s.description || 'It does not say what it is for', icon: BookOpen, badge: BADGE[gate.may], menu: menuOfSkill(s, gate), words: `${s.description} ${s.author ?? ''} skill ${(s.files ?? []).map((f) => f.path).join(' ')}`, page: () => <SkillPage skill={s} gate={gate} /> }
  })
  const listed = lists.data?.flatMap((l): Thing[] => [
    { id: l.url, name: 'About this list', sub: l.problem ? `Not read again since ${shortTime(l.read_at)}` : `Read ${shortTime(l.read_at)}`, icon: l.problem ? TriangleAlert : ListPlus, about: true, group: l.name, groupMenu: menuOfList(l), menu: menuOfList(l), words: `${l.name} ${l.url}`, page: () => <ListPage list={l} /> },
    ...l.tools.map((t): Thing => {
      const mine = installed.data?.find((i) => i.manifest.name === t.name)
      return { id: `${l.url}#${t.name}`, name: called(t.name), sub: t.about, icon: Wrench, group: l.name, words: `${t.name} ${t.about} ${t.publisher}`, badge: !mine ? undefined : mine.manifest.version === t.version ? 'Installed' : 'Newer', page: () => <ListedPage list={l} tool={t} mine={mine} onOpen={() => go('installed', t.name)} /> }
    }),
  ])
  return [
    { id: 'built-in', name: 'Built in', icon: Blocks, things: own, error: null, again: () => {}, none: { title: '', text: '', label: '', act: () => {} } },
    { id: 'installed', name: 'Installed', icon: Package, things: inst ?? null, error: installed.error, again: () => void installed.again(), none: { title: 'Installed tools', text: 'Tools other people made, each signed by its publisher and shut in with only what it asks for. Install one from its files, or from a list.', label: 'Install a tool…', act: () => begin({ what: 'install' }) } },
    { id: 'servers', name: 'Servers', icon: Plug, things: run ?? null, error: servers.error, again: () => void servers.again(), none: { title: 'Servers', text: 'Services and programs that offer tools to a model (MCP servers): your notes at a service, a database, a calendar. You are asked before one is used.', label: 'Add a server…', act: () => begin({ what: 'server' }), also: { label: 'Find one…', act: () => go('servers', FIND) } } },
    { id: 'skills', name: 'Skills', icon: BookOpen, things: said ?? null, error: skills.error, again: () => void skills.again(), none: { title: 'Skills', text: 'Instructions someone wrote for a kind of work, with the files they need: release notes, a weekly report. A model is given them when they fit.', label: 'Add a skill…', act: () => begin({ what: 'skill' }) } },
    { id: 'lists', name: 'To install', icon: Download, things: listed ?? null, error: lists.error, again: () => void lists.again(), none: { title: 'Lists', text: 'A list is a collection of tools that somebody keeps on the internet and signs. Add one that someone you trust gave you. Demido has none of its own yet.', label: 'Add a list…', act: () => begin({ what: 'list' }) } },
  ]
}

/** No server can have this name. */
const FIND = 'find-one'
const ADD: MenuEntry[] = [
  { label: 'Install a tool from its files…', lead: <Icon icon={PackagePlus} />, onSelect: () => begin({ what: 'install' }) },
  { label: 'Add a server…', lead: <Icon icon={Plug} />, onSelect: () => begin({ what: 'server' }) },
  { label: 'Add a skill…', lead: <Icon icon={BookOpen} />, onSelect: () => begin({ what: 'skill' }) },
  { kind: 'sep' },
  { label: 'Add a list to install from…', lead: <Icon icon={ListPlus} />, onSelect: () => begin({ what: 'list' }) },
]

export function Tools() {
  const { '*': rest = '' } = useParams()
  const cut = rest.indexOf('/')
  const wanted = cut < 0 ? rest : rest.slice(0, cut), id = cut < 0 ? '' : rest.slice(cut + 1)
  const navigate = useNavigate()
  const go = (place: PlaceId, thing?: string) => navigate(`/tools/${place}${thing ? `/${encodeURIComponent(thing)}` : ''}`)
  const all = useEverything(go)
  const place = all.find((p) => isPlace(wanted) && p.id === wanted) ?? all[0]
  const [q, setQ] = useSearched()
  const needle = q.trim()
  const found = needle ? all.map((p) => ({ ...p, things: (p.things ?? []).map((t) => [answers(needle, t.name, t.words), t] as const).filter(([n]) => n).sort(([a], [b]) => b - a).map(([, t]) => t) })).filter((p) => p.things.length) : []
  // A server's own things have pages too: `notes/tool/add_note`.
  const open = place.things?.find((t) => t.id === id) ?? (place.id === 'servers' ? place.things?.find((t) => id.startsWith(`${t.id}/`)) : undefined) ?? place.things?.find((t) => place.id === 'built-in' || !t.about) ?? (place.id === 'lists' ? place.things?.[0] : undefined)
  // A narrow window shows what was opened; going to another place there shows its list, not whatever is first in it.
  const opened = useRef<string>(undefined)
  if (id) opened.current = `${place.id}/${id}`
  const inside = open && id.startsWith(`${open.id}/`) ? id.slice(open.id.length + 1) : ''
  // What a model is asked about beside the page goes when another thing is opened.
  const beside = useBeside((s) => s.asks)
  useEffect(() => () => useBeside.setState({ asks: null }), [place.id, id])

  const row = (p: { id: PlaceId }) => (t: Thing) => (
    <Row key={`${p.id}/${t.id}`} lead={<Icon icon={t.icon} />} title={t.name} sub={t.sub} badge={t.badge && <span className="d-badge">{t.badge}</span>} quiet={t.badge === 'Off'} menu={t.menu} current={p.id === place.id && t === open} onSelect={() => go(p.id, t.id)} />
  )
  return (
    <Screen name="tools" className="tools" place={opened.current} start={id ? 'main' : 'list'} detailsTitle="Ask a model" details={beside && <AskBeside key={JSON.stringify(beside.about)} about={beside.about} title={beside.title} suggestions={['What does it say?', 'What matters most in it?', 'Say it shorter']} />}>
      <Side icon={Wrench} title="Tools" rail>
        <List label="Tools">
          <Group label="What models can use">{all.slice(0, 4).map((p) => <Place key={p.id} icon={p.icon} name={p.name} count={p.things?.filter((t) => !t.about).length} current={!needle && p.id === place.id} opens={false} onSelect={() => { setQ(''); go(p.id) }} />)}</Group>
          <Group label="More of them">{all.slice(4).map((p) => <Place key={p.id} icon={p.icon} name={p.name} count={p.things?.filter((t) => !t.about).length} current={!needle && p.id === place.id} opens={false} onSelect={() => { setQ(''); go(p.id) }} />)}</Group>
        </List>
      </Side>
      <Mid label={needle ? 'What was found' : place.name} find={<Find value={q} onChange={setQ} label="Search all tools" onEnter={() => { const p = found[0]; if (p) go(p.id, p.things[0].id) }} />}
        actions={<Menu align="end" items={ADD} trigger={<Button variant="ghost" size="sm" iconOnly aria-label="Add a tool"><Icon icon={Plus} /></Button>} />}>
        <FromTop words={`${needle}/${place.id}`} />
        <StayInList key={place.id} left={place.things?.length ?? 0} />
        {needle ? (
          found.length ? <List label="What was found">{found.map((p) => <Group key={p.id} label={p.name} end={p.things.length}><Some key={needle} of={p.things}>{row(p)}</Some></Group>)}</List>
            : <Empty compact icon={Wrench} title={`Nothing answers to “${needle}”`} text="Their names, what they do and who made them are searched." action={<Button size="sm" onClick={() => setQ('')}>Show all tools</Button>} />
        ) : <InPlace place={place} row={row(place)} />}
      </Mid>
      {open ? <Opened key={`${place.id}/${open.id}`} thing={open} inside={inside} /> : place.things ? <NothingYet icon={place.icon} {...place.none} /> : <main className="scr__col scr__main" />}
      <Doings onMade={(p, name) => { setQ(''); go(p as PlaceId, name) }} />
    </Screen>
  )
}
const Opened = ({ thing, inside }: { thing: Thing; inside: string }) => thing.page(inside)

/** The list of one place, its things under their headings. */
function InPlace({ place, row }: { place: Whole; row: (t: Thing) => ReactNode }) {
  const { size } = useScreen()
  const failed = place.error && <Signal level="error" actions={<Button size="sm" onClick={place.again}>Try again</Button>}>{place.things ? 'This may be out of date: Demido could not read it again.' : 'Demido could not read what is here.'} {place.error}</Signal>
  if (!place.things) return failed || <Skeleton rows={5} lead />
  const groups = new Map<string, Thing[]>()
  for (const t of place.things) groups.set(t.group ?? '', [...(groups.get(t.group ?? '') ?? []), t])
  const none = !place.things.some((t) => !t.about) && place.id !== 'lists' || place.things.length === 0
  return (
    <>
      {failed}
      <List label={place.name}>
        {[...groups].map(([label, things]) => (label ? <Group key={label} label={label} menu={things[0].groupMenu}><Some of={things}>{row}</Some></Group> : <Some key="" of={things}>{row}</Some>))}
      </List>
      {none && (size === 'narrow' ? <Empty compact icon={place.icon} title={`No ${place.none.title.toLowerCase()} yet`} text={place.none.text} action={<Button size="sm" onClick={place.none.act}>{place.none.label}</Button>} /> : <p className="tools__none">Nothing here yet.</p>)}
    </>
  )
}

export const feature: Feature = {
  id: 'tools', title: 'Tools', icon: Wrench, group: 'library', order: 1, path: 'tools', Page: Tools,
  settings: [{ id: 'tools', title: 'Tools', lead: 'What models can ask Demido to do. Skills and servers are on the Tools screen.', order: 5, settings: ['tools.use', 'tools.plan'] }],
}
