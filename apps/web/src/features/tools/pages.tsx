/* What is open in Tools: one of Demido's own abilities, an installed tool, a server, a skill, one on a list, or the rules that
   hold for all of them. Each says what it does, whether models may use it, what it may reach and when they ask first. */
import { useState, type ReactNode } from 'react'
import { useNavigate } from 'react-router'
import type { LucideIcon } from 'lucide-react'
import { CircleCheck, CircleDashed, CircleOff, Copy, Download, ExternalLink, PenLine, RefreshCw, ShieldCheck, Trash2 } from 'lucide-react'
import { showSettings } from '@/app/settings-at'
import { coreSend } from '@/data/core'
import { LEVELS } from '@/data/levels'
import { useModelChoices } from '@/data/model-choices'
import { openOutside } from '@/data/outside'
import { refresh, useRead } from '@/data/read'
import type { Level } from '@/data/real-sessions'
import { setSetting, useSetting, useSettings } from '@/data/settings'
import { toast } from '@/data/toasts'
import { CoreRow } from '@/features/settings/rows'
import { Button, Choices, Empty, Glyph, Icon, NotBuilt, Segmented, Select, SettingRow, Signal, Switch, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { longTime, plural, shortTime } from '@/ui/format'
import { Fact, FactList } from '@/ui/list'
import { Main, useScreen } from '@/ui/screen'
import { asked, type Asked, type Own, type OwnGroup } from './built-in'
import { begin, May } from './dialogs'
import { asksFor, at, called, INSTALLED, LISTS, lookForUpdate, lookForUpdates, newerOf, readLists, reachOf, SERVERS, SKILLS, useLatest, why, type Asks, type Installed, type Listed, type McpServer, type Skill, type ToolList } from './kept'
import { Inside, Part } from './part'

/* ───────── whether models may use it ───────── */

export interface Gate { may: 'yes' | 'waits' | 'off'; text: string; act?: { label: string; run: () => void } }

/** For each of Demido's own abilities, and for what a package asks for: whether a model is given it now, and what is missing. */
export function useGates() {
  const navigate = useNavigate()
  const all = useSetting<boolean>('tools.use', true)
  const core = useSettings((s) => s.core)
  const mail = useRead<unknown[]>('/email/accounts').data
  const linked = useRead<{ state: string }[]>('/linked').data
  const browser = useRead<{ kept: unknown }>('/browser').data
  const value = (id: string) => core[id]?.value
  const none: Gate = { may: 'off', text: 'Models use no tools at all: that is turned off.', act: { label: 'Let them use tools', run: () => setSetting('tools.use', true) } }
  const own = (g: OwnGroup): Gate => {
    if (!all) return none
    if (g.off?.(value)) {
      const by = g.settings[0]
      if (g.id === 'browser' && value('web.use') === false) return { may: 'off', text: 'Off, because the internet is off for models.', act: { label: 'Turn the internet on', run: () => setSetting('web.use', true) } }
      return { may: 'off', text: 'Off: models are not offered it.', act: core[by]?.def.kind.type === 'switch' ? { label: 'Turn it on', run: () => setSetting(by, true) } : undefined }
    }
    if (g.needs === 'mail' && mail && !mail.length) return { may: 'waits', text: 'Models may use it once you add an email account.', act: { label: 'Add one in Email', run: () => navigate('/email') } }
    if (g.needs === 'chats' && linked && !linked.some((a) => a.state === 'linked')) return { may: 'waits', text: 'Models may use it once you link WhatsApp, Telegram or Discord.', act: { label: 'Link one in Messages', run: () => navigate('/messages') } }
    if (g.needs === 'browser' && browser && !browser.kept) return { may: 'waits', text: 'Models may use it once Demido’s browser is downloaded.', act: { label: 'Get it in Browser', run: () => navigate('/browser') } }
    return { may: 'yes', text: g.needs === 'folder' ? 'Models may use it in a session that has a folder.' : 'Models may use it.' }
  }
  const asks = (a: Asks): Gate => {
    if (!all) return none
    if (a.network.length && value('web.use') === false) return { may: 'off', text: 'Off, because the internet is off for models.', act: { label: 'Turn the internet on', run: () => setSetting('web.use', true) } }
    return { may: 'yes', text: a.folder === 'none' ? 'Models may use it.' : 'Models may use it in a session that has a folder.' }
  }
  return { own, asks, any: (all ? { may: 'yes', text: 'Models may use it.' } : none) as Gate }
}

const SIGN: Record<Gate['may'], LucideIcon> = { yes: CircleCheck, waits: CircleDashed, off: CircleOff }
function Gated({ gate }: { gate: Gate }) {
  return <p className="tools__gate" data-may={gate.may}><Icon icon={SIGN[gate.may]} /><span>{gate.text}</span>{gate.act && <Button size="sm" onClick={gate.act.run}>{gate.act.label}</Button>}</p>
}

/** A page's beginning: what the thing is, and whether models may use it. */
const Start = ({ about, gate }: { about: ReactNode; gate?: Gate }) => <div className="tools__start"><p className="app-page__lead" dir="auto">{about}</p>{gate && <Gated gate={gate} />}</div>

/* ───────── when a model asks first ───────── */

/** The level a page tells about: the one new sessions start at, until the person looks at another. */
function useLevel() {
  const usual = useSetting<Level>('permissions.level', 'balanced')
  const [seen, setSeen] = useState<Level | null>(null)
  const navigate = useNavigate()
  const { size } = useScreen()
  const level = seen ?? usual
  const how = { label: 'Show it for sessions at', value: level, options: (Object.keys(LEVELS) as Level[]).map((l) => ({ value: l, label: LEVELS[l].label })) }
  return {
    level,
    choose: size === 'wide' ? <Segmented small {...how} onChange={setSeen} /> : <span className="tools__level"><Select {...how} onChange={(l) => setSeen(l as Level)} /></span>,
    note: <>In a session at {LEVELS[level].label}{level === usual ? ', where new sessions start. ' : `. New sessions start at ${LEVELS[usual].label}. `}<button type="button" className="tools__link" onClick={() => showSettings(navigate, 'permissions.level')}>Change where they start</button></>,
  }
}
const Word = ({ asked: { word } }: { asked: Asked }) => <span className="tools__word" data-word={word}>{word}</span>

function Uses({ of }: { of: (Pick<Own, 'reach' | 'own' | 'each'> & { key: string; label: string; does: string; always?: string })[] }) {
  const { level, choose, note } = useLevel()
  return (
    <Part title="What it can do" end={choose} note={note}>
      <div className="d-settings">
        {of.map((t) => {
          const a = asked(t, level)
          return <SettingRow key={t.key} label={t.label} desc={[t.does, a.when, t.always].filter(Boolean).join(' ')}><Word asked={a} /></SettingRow>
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
        <Uses of={group.tools.map((t) => ({ ...t, key: t.name }))} />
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
        <NotBuilt block>Demido’s own list of tools to install, servers that are reached over the internet, what a server offers besides tools, a skill’s own programs, and files that come with a tool.</NotBuilt>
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
            <Select label="The model that looks at tools" value={auditor} onChange={(v) => setSetting('tools.audit', v)} options={[{ value: '', label: 'None' }, ...choices, ...(auditor && !choices.some((c) => c.value === auditor) ? [{ value: auditor, label: `${auditor} (not here now)` }] : [])]} />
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

export const menuOfInstalled = (tool: Installed): MenuEntry[] => {
  const m = tool.manifest
  return [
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
    <Main title={called(m.name)} sub={`Version ${m.version}, by ${m.publisher}`} menu={menuOfInstalled(tool)}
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
            <Fact name="Signed with the key"><span className="d-mono">{tool.key_id}</span></Fact>
            <Fact name="Installed" title={longTime(tool.installed_at)}>{shortTime(tool.installed_at)}</Fact>
            <Fact name="New versions" title={m.updates ?? undefined}>{m.updates ? 'Announced by its publisher' : 'Its publisher announces none'}</Fact>
          </FactList>
        </Part>
      </Inside>
    </Main>
  )
}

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

/* ───────── a server ───────── */

/** Those being asked now: pressed twice, one is started once. */
const asking = new Set<string>()
/** Asks a server for its tools once more; what it had stays if it does not answer. */
async function readServer(s: McpServer) {
  if (asking.has(s.name)) return
  asking.add(s.name)
  try {
    const now = await coreSend<McpServer>('POST', SERVERS, { name: s.name, command: s.command })
    toast(`${called(s.name)} was read again: ${plural(now.tools.length, 'tool')}.`, undefined, 'task-done')
    refresh(SERVERS)
  } catch (e) {
    toast(`${called(s.name)} was not read again, so its tools are as they were. ${why(e)}`, undefined, 'task-failed')
  } finally { asking.delete(s.name) }
}
export const menuOfServer = (server: McpServer): MenuEntry[] => [
  { label: 'Read its tools again', lead: <Icon icon={RefreshCw} />, onSelect: () => void readServer(server) },
  { label: 'How it is started…', lead: <Icon icon={PenLine} />, onSelect: () => begin({ what: 'server', server }) },
  { kind: 'sep' },
  { label: 'Remove…', lead: <Icon icon={Trash2} />, danger: true, onSelect: () => begin({ what: 'remove', name: called(server.name), text: 'Models are no longer offered its tools. The program itself stays on this computer.', path: at(SERVERS, server.name) }) },
]

export function ServerPage({ server, gate }: { server: McpServer; gate: Gate }) {
  const [busy, setBusy] = useState(false)
  return (
    <Main title={called(server.name)} sub="A server" menu={menuOfServer(server)}
      actions={<Button size="sm" disabled={busy} onClick={() => { setBusy(true); void readServer(server).finally(() => setBusy(false)) }}>{busy ? <Glyph name="task-running" busy /> : <Icon icon={RefreshCw} size="sm" />}{busy ? 'Starting it…' : 'Read its tools again'}</Button>}>
      <Inside>
        <Start about={`A program that offers ${plural(server.tools.length, 'tool')}. Demido starts it when a model uses one, and stops it after.`} gate={gate} />
        {server.tools.length === 0 ? <Signal level="note">It offered no tools when it was last read, so there is nothing a model can use.</Signal> : <Uses of={server.tools.map((t) => ({ key: t.name, label: called(t.name), does: t.description || 'It does not say what this is for.', reach: 'Runs' }))} />}
        <Part title="Good to know">
          <ul className="tools__notes"><li>It runs shut in: without the internet, and with nothing of yours but the session’s folder, or a folder of its own.</li><li>Its tools are kept as they were when they were last read, so it cannot change them unnoticed.</li><li>A computer that cannot shut a program in runs no server.</li></ul>
        </Part>
        <Part title="How it is started" end={<Button size="sm" onClick={() => begin({ what: 'server', server })}>Change…</Button>}>
          <pre className="d-code tools__command" tabIndex={0} aria-label="The command that starts it">{server.command}</pre>
          <FactList><Fact name="Read" title={longTime(server.added_at)}>{shortTime(server.added_at)}</Fact></FactList>
        </Part>
      </Inside>
    </Main>
  )
}

/* ───────── a skill ───────── */

export const menuOfSkill = (skill: Skill): MenuEntry[] => [
  { label: 'Change…', lead: <Icon icon={PenLine} />, onSelect: () => begin({ what: 'skill', skill }) },
  { label: 'Copy its text', lead: <Icon icon={Copy} />, onSelect: () => void copyText(skill.text) },
  { kind: 'sep' },
  { label: 'Remove…', lead: <Icon icon={Trash2} />, danger: true, onSelect: () => begin({ what: 'remove', name: skill.name, text: 'Models are no longer offered it. Its text is deleted from Demido.', path: at(SKILLS, skill.name) }) },
]

export function SkillPage({ skill, gate }: { skill: Skill; gate: Gate }) {
  return (
    <Main title={skill.name} sub="A skill" menu={menuOfSkill(skill)} actions={<Button size="sm" onClick={() => begin({ what: 'skill', skill })}><Icon icon={PenLine} size="sm" />Change…</Button>}>
      <Inside>
        <Start about={skill.description || 'It does not say what it is for, so a model has only its name to choose it by.'} gate={gate} />
        <Part title="What a model is given" note="As someone else’s words, which cannot give it orders. Nothing in it is run, and using it asks nothing of you.">
          <pre className="d-code tools__text" tabIndex={0} aria-label="Its text" dir="auto">{skill.text || 'Nothing: it has no text.'}</pre>
        </Part>
        <FactList><Fact name="Added" title={longTime(skill.added_at)}>{shortTime(skill.added_at)}</Fact></FactList>
      </Inside>
    </Main>
  )
}

/* ───────── on a list ───────── */

export function ListedPage({ list, tool, mine, onOpen }: { list: ToolList; tool: Listed; mine?: Installed; onOpen: () => void }) {
  const same = mine?.manifest.version === tool.version
  return (
    <Main title={called(tool.name)} sub={`Version ${tool.version}, by ${tool.publisher}`}
      actions={same ? <Button size="sm" onClick={onOpen}>Installed: open it</Button> : <Button variant="primary" size="sm" onClick={() => begin({ what: 'listed', list, tool })}><Icon icon={Download} size="sm" />{mine ? `Update to ${tool.version}…` : 'Install…'}</Button>}>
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
export function NothingYet({ icon, title, text, act, label }: { icon: LucideIcon; title: string; text: string; act: () => void; label: string }) {
  return <Main title={title}><Inside><Empty icon={icon} title={`No ${title.toLowerCase()} yet`} text={text} action={<Button variant="primary" onClick={act}>{label}</Button>} /></Inside></Main>
}
