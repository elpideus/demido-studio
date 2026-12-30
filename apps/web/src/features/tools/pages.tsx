/* What is open in Tools: one of Demido's own abilities, an installed tool, one on a list, or the rules that hold for all of
   them (a server is in `server.tsx`, a skill in `skill.tsx`). Each says what it does, whether models may use it, with a
   switch for that, what it may reach and when they ask first. */
import { useState, type ReactNode } from 'react'
import { useNavigate } from 'react-router'
import type { LucideIcon } from 'lucide-react'
import { CircleCheck, CircleDashed, CircleOff, Download, ExternalLink, PenLine, RefreshCw, ShieldCheck, Trash2 } from 'lucide-react'
import { showSettings } from '@/app/settings-at'
import { LEVELS } from '@/data/levels'
import { useModelChoices } from '@/data/model-choices'
import { called as modelCalled } from '@/data/model-names'
import { openOutside } from '@/data/outside'
import { useRead } from '@/data/read'
import type { Level } from '@/data/real-sessions'
import { setSetting, useSetting, useSettings } from '@/data/settings'
import { CoreRow } from '@/features/settings/rows'
import { Button, Choices, Empty, Glyph, Icon, Segmented, Select, SettingRow, Signal, Switch, type MenuEntry } from '@/ui'
import { longTime, plural, shortTime } from '@/ui/format'
import { Fact, FactList } from '@/ui/list'
import { Main } from '@/ui/screen'
import { asked, type Asked, type Own, type OwnGroup } from './built-in'
import { begin, May } from './dialogs'
import { asksFor, at, called, comesAfter, INSTALLED, LISTS, lookForUpdate, lookForUpdates, newerOf, readLists, reachOf, switchOff, useLatest, useOff, type Asks, type Installed, type LeftOut, type Listed, type McpServer, type Skill, type ToolList } from './kept'
import { Inside, Part } from './part'

/* ───────── whether models may use it ───────── */

/** `flip`: its own switch, where it has one; `on`: how that stands, whatever else is missing. */
export interface Gate { may: 'yes' | 'waits' | 'off'; text: string; act?: { label: string; run: () => void }; on?: boolean; flip?: (on: boolean) => void }

/** Those of Demido's own that a setting allows, all of it at once. */
const BY_SETTING = ['web', 'browser', 'mail', 'chats']
/** A plan has a setting of its own, and no switch besides. */
const PLAN = 'plan'
const OFF_TEXT = 'Off: models are not told of it.'

/** For each of Demido's own abilities, and for what others made: whether a model is given it now, what is missing, and how it
    is switched. */
export function useGates() {
  const navigate = useNavigate()
  const all = useSetting<boolean>('tools.use', true)
  const core = useSettings((s) => s.core)
  const mail = useRead<unknown[]>('/email/accounts').data
  const linked = useRead<{ state: string }[]>('/linked').data
  const browser = useRead<{ kept: unknown }>('/browser').data
  const off = new Set(useOff().everywhere)
  const value = (id: string) => core[id]?.value
  const none: Gate = { may: 'off', text: 'Models use no tools at all: that is turned off.', act: { label: 'Let them use tools', run: () => setSetting('tools.use', true) } }
  const offline: Gate = { may: 'off', text: 'Off, because the internet is off for models.', act: { label: 'Turn the internet on', run: () => setSetting('web.use', true) } }
  /** With the switch of its own, which says no before anything else does. */
  const switched = (gate: Gate, what: string[]): Gate => {
    const on = what.some((w) => !off.has(w))
    const mine = { on, flip: (now: boolean) => void switchOff(what, !now) }
    return on ? { ...gate, ...mine } : { may: 'off', text: OFF_TEXT, ...mine }
  }
  const own = (g: OwnGroup): Gate => {
    if (!all) return none
    const by = BY_SETTING.includes(g.id) ? g.settings[0] : undefined
    const what = g.tools.filter((t) => t.name !== PLAN).map((t) => `tool:${t.name}`), less = what.filter((w) => off.has(w)).length
    const some = (gate: Gate): Gate => (less && gate.may === 'yes' ? { ...gate, text: `${gate.text.replace(/\.$/, '')}, but for ${less} of the ${plural(what.length, 'thing')} below.` } : gate)
    const allowed = ((): Gate => {
      if (g.off?.(value)) {
        if (g.id === 'browser' && value('web.use') === false) return offline
        return { may: 'off', text: OFF_TEXT }
      }
      if (g.needs === 'mail' && mail && !mail.length) return { may: 'waits', text: 'Models may use it once you add an email account.', act: { label: 'Add one in Email', run: () => navigate('/email') } }
      if (g.needs === 'chats' && linked && !linked.some((a) => a.state === 'linked')) return { may: 'waits', text: 'Models may use it once you link WhatsApp, Telegram or Discord.', act: { label: 'Link one in Messages', run: () => navigate('/messages') } }
      if (g.needs === 'browser' && browser && !browser.kept) return { may: 'waits', text: 'Models may use it once Demido’s browser is downloaded.', act: { label: 'Get it in Browser', run: () => navigate('/browser') } }
      return some({ may: 'yes', text: g.needs === 'folder' ? 'Models may use it in a session that has a folder.' : 'Models may use it.' })
    })()
    if (!by) return allowed.may === 'off' ? allowed : switched(allowed, what)
    // Its setting is its switch. Each thing in it can be off besides, and with all of them off so is the whole.
    const on = value(by) !== false && less < what.length
    return { ...(on || allowed.may === 'off' ? allowed : { may: 'off', text: OFF_TEXT }), on, flip: (now) => {
      setSetting(by, now)
      if (now && g.id === 'browser') setSetting('web.use', true)
      if (now && less === what.length) void switchOff(what, false)
    } }
  }
  const asks = (t: Installed): Gate => {
    const a = t.manifest.asks
    return !all ? none : switched(a.network.length && value('web.use') === false ? offline : { may: 'yes', text: a.folder === 'none' ? 'Models may use it.' : 'Models may use it in a session that has a folder.' }, [`tool:${t.manifest.name}`])
  }
  const server = (s: McpServer): Gate => !all ? none : switched(s.address && value('web.use') === false ? offline
    : s.wants ? { may: 'waits', text: s.wants === 'more' ? 'It wants more than your sign-in there allows.' : s.tools.length ? 'It asks you to sign in.' : 'It asks you to sign in before it says what it has.', act: { label: 'Sign in…', run: () => begin({ what: 'sign-in', server: s }) } }
      : { may: 'yes', text: 'Models may use it.' }, [`server:${s.name}`])
  const skill = (s: Skill): Gate => !all ? none : switched({ may: 'yes', text: 'Models may use it.' }, [`skill:${s.name}`])
  return { own, asks, server, skill, isOff: (what: string) => off.has(what) }
}

/** The switch of a thing, for its menu. */
export const flipEntry = (gate: Gate): MenuEntry[] => (gate.flip ? [{ label: 'Models may use it', checked: Boolean(gate.on), onSelect: () => gate.flip!(!gate.on) }] : [])

const SIGN: Record<Gate['may'], LucideIcon> = { yes: CircleCheck, waits: CircleDashed, off: CircleOff }
function Gated({ gate }: { gate: Gate }) {
  return (
    <div className="tools__gate" data-may={gate.may}>
      <Icon icon={SIGN[gate.may]} /><span>{gate.text}</span>
      {gate.act && gate.on !== false && <Button size="sm" onClick={gate.act.run}>{gate.act.label}</Button>}
      {gate.flip && <Switch label="Models may use it" checked={Boolean(gate.on)} onChange={gate.flip} />}
    </div>
  )
}

/** A page's beginning: what the thing is, and whether models may use it. */
export const Start = ({ about, gate }: { about: ReactNode; gate?: Gate }) => <div className="tools__start"><p className="app-page__lead" dir="auto">{about}</p>{gate && <Gated gate={gate} />}</div>

/* ───────── when a model asks first ───────── */

/** The level a page tells about: the one new sessions start at, until the person looks at another. */
export function useLevel() {
  const usual = useSetting<Level>('permissions.level', 'balanced')
  const [seen, setSeen] = useState<Level | null>(null)
  const navigate = useNavigate()
  const level = seen ?? usual
  return {
    level,
    choose: <Segmented small label="Show it for sessions at" value={level} onChange={setSeen} options={(Object.keys(LEVELS) as Level[]).map((l) => ({ value: l, label: LEVELS[l].label }))} />,
    note: <>In a session at {LEVELS[level].label}{level === usual ? ', where new sessions start. ' : `. New sessions start at ${LEVELS[usual].label}. `}<button type="button" className="tools__link" onClick={() => showSettings(navigate, 'permissions.level')}>Change where they start</button></>,
  }
}
export const Word = ({ asked: { word }, of }: { asked: Asked; of?: string }) => {
  // Of something switched off there is nothing to say: no model comes to ask.
  const off = useOff().everywhere.includes(of ?? '')
  return off ? null : <span className="tools__word" data-word={word}>{word}</span>
}

/** One thing a model can do with it, switched off or on by itself. `whole`: all of it is off, and with it this. */
export const One = ({ name, label, whole }: { name: string; label: string; whole: boolean }) => {
  const off = useOff().everywhere.includes(name)
  return <Switch label={`Models may use: ${label}`} checked={!off && !whole} disabled={whole} onChange={(on) => void switchOff([name], !on)} />
}

function Uses({ of, whole }: { of: Own[]; whole: boolean }) {
  const { level, choose, note } = useLevel()
  return (
    <Part title="What it can do" end={choose} note={note}>
      <div className="d-settings">
        {of.map((t) => {
          const a = asked(t, level)
          return <SettingRow key={t.name} label={t.label} desc={[t.does, a.when, t.always].filter(Boolean).join(' ')}><Word asked={a} of={`tool:${t.name}`} />{t.name !== PLAN && <One name={`tool:${t.name}`} label={t.label} whole={whole} />}</SettingRow>
        })}
      </div>
    </Part>
  )
}

/* ───────── Demido's own ───────── */

export function OwnPage({ group, gate, menu }: { group: OwnGroup; gate: Gate; menu: MenuEntry[] }) {
  const core = useSettings((s) => s.core)
  const settings = group.settings.flatMap((id) => (core[id] ? [core[id]] : []))
  return (
    <Main title={group.name} sub="Built in" menu={menu}>
      <Inside>
        <Start about={group.about} gate={gate} />
        <Uses of={group.tools} whole={gate.on === false} />
        {settings.length > 0 && <Part title="Settings"><div className="d-settings">{settings.map((s) => <CoreRow key={s.def.id} entry={s} />)}</div></Part>}
        {group.notes.length > 0 && <Part title="Good to know"><ul className="tools__notes">{group.notes.map((n) => <li key={n}>{n}</li>)}</ul></Part>}
      </Inside>
    </Main>
  )
}

/** Whether models use tools at all, and how much they may do before they ask. */
export function RulesPage() {
  const use = useSettings((s) => s.core['tools.use'])
  const level = useSetting<Level>('permissions.level', 'balanced')
  return (
    <Main title="Using tools">
      <Inside>
        <Start about="A tool is something a model can ask Demido to do: read a file, look something up, send a message. Demido does it, and asks you first where it should." />
        {use && <div className="d-settings"><CoreRow entry={use} /></div>}
        <Part title="How much new sessions may do without asking" note="Each session can be set to another level, from the message box.">
          <Choices label="New sessions start at" value={level} onChange={(v) => setSetting('permissions.level', v)} options={(Object.keys(LEVELS) as Level[]).map((l) => ({ value: l, label: LEVELS[l].label, text: LEVELS[l].text, icon: LEVELS[l].icon }))} />
        </Part>
        <Part title="One thing at a time"><ul className="tools__notes"><li>Each tool, server and skill has a switch of its own here. What is off stays, and models are not told of it.</li><li>For one session alone, they are switched in its details, under Tools.</li></ul></Part>
      </Inside>
    </Main>
  )
}

/** Who looks at a tool before it is installed, and whether tools update by themselves (DECISIONS C20, C21). */
export function ChecksPage({ tools }: { tools: Installed[] }) {
  const announced = tools.filter((t) => t.manifest.updates)
  const looking = useLatest((s) => announced.some((t) => s[t.manifest.name] === 'looking'))
  const auditor = useSetting<string>('tools.audit', '')
  const auto = useSetting<boolean>('tools.auto_update', false)
  const choices = useModelChoices()
  return (
    <Main title="Checks and updates">
      <Inside>
        <Start about="Before a tool is installed or updated, Demido checks who signed it, reads what it asks for, and shows you both. A model of yours can look at it too." />
        <div className="d-settings">
          <SettingRow wide icon={ShieldCheck} label="A model looks at every tool first" desc="With one chosen, a tool is installed only once it has looked."
            details="It is given what the tool asks for and what it tells a model, and for an update the version before; nothing of yours. A model at a provider costs a little each time. A small model on this computer may miss what a larger one sees, so Demido’s own reading is shown whatever it says." changed={auditor !== ''} onReset={() => setSetting('tools.audit', undefined)}>
            <Select label="The model that looks at tools" value={auditor} onChange={(v) => setSetting('tools.audit', v)} options={[{ value: '', label: 'None' }, ...choices, ...(auditor && !choices.some((c) => c.value === auditor) ? [{ value: auditor, label: `${modelCalled(auditor)}, not here now` }] : [])]} />
          </SettingRow>
          <SettingRow icon={RefreshCw} label="Tools update by themselves" desc="Without asking you, when the same key signed the new version and it asks for nothing more."
            details="Off unless you turn it on. Demido looks every six hours. With a model chosen above, a tool is updated only when that model found the new version fine. Anything else waits for you. You take on not checking each update yourself." changed={auto} onReset={() => setSetting('tools.auto_update', undefined)}>
            <Switch label="Tools update by themselves" checked={auto} onChange={(v) => setSetting('tools.auto_update', v)} />
          </SettingRow>
          <SettingRow icon={Download} label="New versions now" desc={announced.length ? announced.length === tools.length ? 'Each of your tools says where new versions are announced.' : `${announced.length} of your ${plural(tools.length, 'tool')} ${announced.length === 1 ? 'says' : 'say'} where new versions are announced.` : 'None of your tools says where new versions are announced.'}>
            <Button size="sm" disabled={looking || !announced.length} onClick={() => void lookForUpdates(announced)}>{looking && <Glyph name="task-running" busy />}{looking ? 'Looking…' : 'Look for them'}</Button>
          </SettingRow>
        </div>
      </Inside>
    </Main>
  )
}

/* ───────── an installed tool ───────── */

export const menuOfInstalled = (tool: Installed, gate: Gate): MenuEntry[] => {
  const m = tool.manifest
  return [
    ...flipEntry(gate),
    { label: 'What a model is told…', lead: <Icon icon={PenLine} />, onSelect: () => begin({ what: 'words', tool }) },
    ...(m.updates ? [{ label: 'Look for an update', lead: <Icon icon={RefreshCw} />, onSelect: () => void lookForUpdate(tool) }] : []),
    { kind: 'sep' },
    { label: 'Remove…', lead: <Icon icon={Trash2} />, danger: true, onSelect: () => begin({ what: 'remove', name: called(m.name), text: 'Models are no longer offered it, and what you changed of its words goes with it.', path: at(INSTALLED, m.name) }) },
  ]
}

export function InstalledPage({ tool, gate }: { tool: Installed; gate: Gate }) {
  const m = tool.manifest
  const latest = useLatest((s) => s[m.name])
  const newer = newerOf(m, latest)
  return (
    <Main title={called(m.name)} sub={`Version ${m.version}, by ${m.publisher}`} menu={menuOfInstalled(tool, gate)}
      actions={m.updates && !newer ? <Button size="sm" disabled={latest === 'looking'} onClick={() => void lookForUpdate(tool)}>{latest === 'looking' ? <Glyph name="task-running" busy /> : <Icon icon={RefreshCw} size="sm" />}{latest === 'looking' ? 'Looking…' : 'Look for an update'}</Button> : undefined}>
      <Inside>
        <Start about={m.about} gate={gate} />
        {newer && <Signal level="note" actions={<Button variant="primary" size="sm" onClick={() => begin({ what: 'update', tool })}>Look at version {newer}</Button>}>Version {newer} is there. It is checked, and shown to you, before it takes the place of this one.</Signal>}
        <Reached asks={m.asks} />
        <Part title="What a model is told" end={<span className="tools__ends">{tool.edited && <span className="d-badge">Your words</span>}<Button size="sm" onClick={() => begin({ what: 'words', tool })}>Change…</Button></span>}>
          <div className="d-card tools__told">
            <p dir="auto">{tool.does}</p>
            <code className="d-mono">{asksFor(m)}</code>
            {tool.guidance.trim() && <pre className="d-code" tabIndex={0} aria-label="How to use it" dir="auto">{tool.guidance.trim()}</pre>}
          </div>
        </Part>
        <Part title="Where it comes from">
          <FactList>
            <Fact name="Publisher">{m.publisher}</Fact>
            {m.licence && <Fact name="Licence">{m.licence}</Fact>}
            <Fact name="Signed with the key"><span className="d-mono">{tool.key_id}</span></Fact>
            <Fact name="Installed" title={longTime(tool.installed_at)}>{shortTime(tool.installed_at)}</Fact>
            <Fact name="New versions" title={m.updates ?? undefined}>{m.updates ? 'Announced by its publisher' : 'Its publisher announces none'}</Fact>
          </FactList>
        </Part>
      </Inside>
    </Main>
  )
}

/** What came with a thing and is not used, or cannot be, each with why. */
export const Left = ({ of, title = 'Left out' }: { of: LeftOut[] | undefined; title?: string }) => (of?.length ? (
  <Part title={title}><ul className="tools__left">{of.map((l) => <li key={l.name}><bdi className="d-mono">{l.name}</bdi><span>{l.why.charAt(0).toLocaleUpperCase() + l.why.slice(1)}{/[.!?]$/.test(l.why) ? '' : '.'}</span></li>)}</ul></Part>
) : null)

/** What a package may reach, and whether it asks before it is used. */
function Reached({ asks }: { asks: Asks }) {
  const { level, choose, note } = useLevel()
  const a = asked({ reach: reachOf(asks) }, level)
  return (
    <Part title="What it may do" end={choose} note={note}>
      <May asks={asks}>
        <SettingRow icon={ShieldCheck} label="Asking you first" desc={a.when ?? (a.word === 'Goes ahead' ? 'It is used without asking.' : 'Each time a model wants to use it.')}><Word asked={a} /></SettingRow>
      </May>
    </Part>
  )
}

/* ───────── on a list ───────── */

export function ListedPage({ list, tool, mine, onOpen }: { list: ToolList; tool: Listed; mine?: Installed; onOpen: () => void }) {
  const same = mine?.manifest.version === tool.version
  return (
    <Main title={called(tool.name)} sub={`Version ${tool.version}, by ${tool.publisher}`}
      actions={same ? <Button size="sm" onClick={onOpen}>Installed: open it</Button> : <Button variant="primary" size="sm" onClick={() => begin({ what: 'listed', list, tool })}><Icon icon={Download} size="sm" />{!mine ? 'Install…' : comesAfter(tool.version, mine.manifest.version) ? `Update to ${tool.version}…` : `Go back to ${tool.version}…`}</Button>}>
      <Inside>
        <Start about={tool.about} />
        <Reached asks={tool.asks} />
        <Part title="Where it comes from" note="It is fetched, checked and shown to you before it is installed.">
          <FactList>
            <Fact name="On the list">{list.name}</Fact>
            <Fact name="Publisher">{tool.publisher}</Fact>
            {mine && !same && <Fact name="Installed now">Version {mine.manifest.version}</Fact>}
          </FactList>
          {tool.home && <div><Button size="sm" onClick={() => openOutside(tool.home!)}><Icon icon={ExternalLink} size="sm" />Its own page</Button></div>}
        </Part>
      </Inside>
    </Main>
  )
}

export const menuOfList = (list: ToolList): MenuEntry[] => [
  { label: 'Read again', lead: <Icon icon={RefreshCw} />, onSelect: () => void readLists() },
  { kind: 'sep' },
  { label: 'Remove…', lead: <Icon icon={Trash2} />, danger: true, onSelect: () => begin({ what: 'remove', name: list.name, text: 'Its tools are no longer offered to install. Those you installed from it stay.', path: `${LISTS}?url=${encodeURIComponent(list.url)}` }) },
]
export function ListPage({ list }: { list: ToolList }) {
  const [busy, setBusy] = useState(false)
  return (
    <Main title={list.name} sub="A list to install from" menu={menuOfList(list)}
      actions={<Button size="sm" disabled={busy} onClick={() => { setBusy(true); void readLists().finally(() => setBusy(false)) }}>{busy ? <Glyph name="task-running" busy /> : <Icon icon={RefreshCw} size="sm" />}{busy ? 'Reading…' : 'Read again'}</Button>}>
      <Inside>
        <Start about={`${plural(list.tools.length, 'tool')} that somebody keeps together, signed with their key. Each is still checked against its own publisher’s signature before it is installed.`} />
        {list.problem && <Signal level="caution">It could not be read again, so this is how it was at {longTime(list.read_at)}. {list.problem}</Signal>}
        <FactList>
          <Fact name="Address"><span className="d-mono">{list.url}</span></Fact>
          <Fact name="Signed with the key"><span className="d-mono">{list.key_id}</span></Fact>
          <Fact name="Read" title={longTime(list.read_at)}>{shortTime(list.read_at)}</Fact>
        </FactList>
      </Inside>
    </Main>
  )
}

/** A place with nothing in it yet: what belongs there, and how the first one comes. */
export function NothingYet({ icon, title, text, act, label, also }: { icon: LucideIcon; title: string; text: string; act: () => void; label: string; also?: { label: string; act: () => void } }) {
  return <Main title={title}><Inside><Empty icon={icon} title={`No ${title.toLowerCase()} yet`} text={text} action={<span className="tools__ends"><Button variant="primary" onClick={act}>{label}</Button>{also && <Button onClick={also.act}>{also.label}</Button>}</span>} /></Inside></Main>
}
