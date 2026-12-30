/* A server that is open in Tools (an MCP server; DECISIONS C22 to C26): what it has, tools, prompts and things to read, each
   with a page of its own where it is tried by hand; whether models may use it; what it wants of the person (a sign-in, a yes
   to what it changed); and how it is reached. Its names and descriptions are its maker's words. */
import { useEffect, useId, useRef, useState, type ReactNode } from 'react'
import { useNavigate } from 'react-router'
import { ArrowLeft, BookText, Copy, LogIn, LogOut, MessageSquareQuote, PenLine, RefreshCw, Trash2, Wrench } from 'lucide-react'
import { coreGet, coreSend } from '@/data/core'
import { change, refresh } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Empty, Glyph, Icon, SettingRow, Signal, Switch, Tip, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { longTime, moment, plural } from '@/ui/format'
import { Fact, FactList, Find, List, Row, Some } from '@/ui/list'
import { Main } from '@/ui/screen'
import { asked } from './built-in'
import { begin } from './dialogs'
import { at, hostOf, SERVERS, serverCalled, titled, why, type McpServer, type ServerPrompt, type ServerResource, type ServerTool } from './kept'
import { flipEntry, Left, One, Start, useLevel, Word, type Gate } from './pages'
import { Inside, Part } from './part'
import { blanksOf, fieldsOf, filledIn, plainFields } from './schema'
import { Try } from './try'

/* ───────── what is done with one ───────── */

/** Those being asked now: pressed twice, one is asked once. */
const asking = new Set<string>()
/** Asks a server again what it has; what it had stays if it does not answer. */
export async function lookAgain(s: McpServer) {
  if (asking.has(s.name)) return
  asking.add(s.name)
  const name = serverCalled(s)
  try {
    const now = await coreSend<McpServer>('POST', `${at(SERVERS, s.name)}/look`)
    if (now.wants) toast(`${name} asks you to sign in.`, undefined, 'needs-input')
    else if (now.changed) toast(`${name} is not what it was. Look at what changed.`, undefined, 'needs-input')
    else toast(`${name} was looked at again: ${has(now)}.`, undefined, 'task-done')
  } catch (e) {
    const now = await coreGet<McpServer[]>(SERVERS).then((all) => all.find((x) => x.name === s.name), () => undefined)
    if (now?.wants && !s.wants) toast(now.wants === 'more' ? `${name} wants more than your sign-in there allows.` : `${name} asks you to sign in.`, undefined, 'needs-input')
    else toast(`${name} was not looked at again, so it is as it was. ${why(e)}`, undefined, 'task-failed')
  } finally { asking.delete(s.name); refresh(SERVERS) }
}
/** What it has, in a line. */
export const has = (s: McpServer) => [s.tools.length || !(s.prompts?.length || s.resources?.length) ? plural(s.tools.length, 'tool') : '', s.prompts?.length ? plural(s.prompts.length, 'prompt') : '', s.resources?.length ? `${plural(s.resources.length, 'thing')} to read` : ''].filter(Boolean).join(', ')
/** Something said of a server or of one of its tools, shown at once and put back when it is refused. */
async function set(s: McpServer, body: { models_read?: boolean; models_use_prompts?: boolean; tool?: string; goes_ahead?: boolean }) {
  change<McpServer[]>(SERVERS, (all) => all?.map((x) => (x.name !== s.name ? x : body.tool ? { ...x, tools: x.tools.map((t) => (t.name === body.tool ? { ...t, goes_ahead: body.goes_ahead } : t)) } : { ...x, ...body })))
  try { await coreSend('PATCH', at(SERVERS, s.name), body) } catch (e) { toast(`That was not changed. ${why(e)}`, undefined, 'task-failed'); refresh(SERVERS) }
}

export const menuOfServer = (server: McpServer, gate: Gate): MenuEntry[] => [
  ...flipEntry(gate),
  { label: 'Look again at what it has', lead: <Icon icon={RefreshCw} />, onSelect: () => void lookAgain(server) },
  { label: server.address ? 'How it is reached…' : 'How it is started…', lead: <Icon icon={PenLine} />, onSelect: () => begin({ what: 'server', server }) },
  { label: server.address ? 'Copy its address' : 'Copy its command', lead: <Icon icon={Copy} />, onSelect: () => void copyText(server.address ?? server.command) },
  ...(server.wants ? [{ label: 'Sign in…', lead: <Icon icon={LogIn} />, onSelect: () => begin({ what: 'sign-in', server }) }] : []),
  ...(server.sign_in?.signed_in ? [{ label: 'Sign out…', lead: <Icon icon={LogOut} />, onSelect: () => begin({ what: 'sign-out', server }) }] : []),
  { kind: 'sep' },
  { label: 'Remove…', lead: <Icon icon={Trash2} />, danger: true, onSelect: () => begin({ what: 'remove-server', server }) },
]

/* ───────── its page ───────── */

const none = 'It does not say what this is for.'

/** What was opened last. What was pressed goes with its page, and the keyboard with it: it is taken to the way back, and on
    the way back to what was opened, which is then in sight again too. */
let opened = ''
const adrift = () => !document.activeElement || document.activeElement === document.body

export function ServerPage({ server, gate, inside }: { server: McpServer; gate: Gate; /** One thing of it that is open: `tool/<name>`, `prompt/<name>` or `read/<address>`. */ inside: string }) {
  const cut = inside.indexOf('/'), kind = inside.slice(0, cut), name = inside.slice(cut + 1)
  const navigate = useNavigate()
  const go = (thing?: string) => { if (thing) opened = thing; void navigate(`/tools/servers/${encodeURIComponent(thing ? `${server.name}/${thing}` : server.name)}`) }
  const back = () => go()
  if (kind === 'tool') { const t = server.tools.find((x) => x.name === name); return t ? <ToolPage key={inside} server={server} tool={t} gate={gate} back={back} /> : <Gone server={server} back={back} /> }
  if (kind === 'prompt') { const p = server.prompts?.find((x) => x.name === name); return p ? <PromptPage key={inside} server={server} prompt={p} back={back} /> : <Gone server={server} back={back} /> }
  if (kind === 'read') { const r = server.resources?.find((x) => x.uri === name); return r ? <ReadPage key={inside} server={server} resource={r} back={back} /> : <Gone server={server} back={back} /> }
  return <Whole server={server} gate={gate} go={go} />
}

function Back({ server, back }: { server: McpServer; back: () => void }) {
  const id = useId(), words = `Back to ${serverCalled(server)}`
  useEffect(() => { if (adrift()) document.getElementById(id)?.focus({ preventScroll: true }) }, [id])
  return <Tip label={words} side="bottom"><Button id={id} variant="ghost" size="sm" iconOnly className="tools__back" aria-label={words} onClick={back}><Icon icon={ArrowLeft} /></Button></Tip>
}
const Gone = ({ server, back }: { server: McpServer; back: () => void }) => <Main title={serverCalled(server)} lead={<Back server={server} back={back} />}><Inside><Empty icon={Wrench} title="It has this no more" text="The server took it away, or it has another name now." action={<Button onClick={back}>See what it has</Button>} /></Inside></Main>

function Whole({ server, gate, go }: { server: McpServer; gate: Gate; go: (thing: string) => void }) {
  const [busy, setBusy] = useState(false)
  const { level, choose, note } = useLevel()
  const [q, setQ] = useState('')
  const here = useRef<HTMLSpanElement>(null)
  useEffect(() => {
    if (opened && adrift()) {
      const it = [...(here.current?.parentElement?.querySelectorAll<HTMLElement>('[data-id]') ?? [])].find((e) => e.dataset.id === opened)
      ;(it instanceof HTMLButtonElement ? it : it?.querySelector('button'))?.focus()
    }
    opened = ''
  }, [])
  const held = server.tools.filter((t) => t.held).length, fresh = (server.changed?.tools ?? []).filter((t) => !server.tools.some((o) => o.name === t.name)).length
  const needle = q.trim().toLocaleLowerCase()
  const holds = (...words: (string | undefined)[]) => !needle || words.some((w) => w?.toLocaleLowerCase().includes(needle))
  const tools = server.tools.filter((t) => holds(t.name, t.title, t.description))
  const prompts = (server.prompts ?? []).filter((p) => holds(p.name, p.title, p.description)), resources = (server.resources ?? []).filter((r) => holds(r.name, r.title, r.description, r.uri))
  const many = server.tools.length + (server.prompts?.length ?? 0) + (server.resources?.length ?? 0) > 12
  const nothing = !server.wants && !server.tools.length && !server.prompts?.length && !server.resources?.length
  return (
    <Main title={serverCalled(server)} sub={server.address ? hostOf(server.address) : 'A program on this computer'} menu={menuOfServer(server, gate)}
      actions={server.wants
        ? <Button variant="primary" size="sm" onClick={() => begin({ what: 'sign-in', server })}><Icon icon={LogIn} size="sm" />Sign in…</Button>
        : <Button size="sm" disabled={busy} onClick={() => { setBusy(true); void lookAgain(server).finally(() => setBusy(false)) }}>{busy ? <Glyph name="task-running" busy /> : <Icon icon={RefreshCw} size="sm" />}{busy ? 'Asking it…' : 'Look again'}</Button>}>
      <Inside>
        <span ref={here} hidden />
        <Start about={server.address ? `A server at ${hostOf(server.address)}. What a model gives its tools goes there.` : 'A program that offers tools. Demido starts it when one is used, and stops it after.'} gate={server.wants && gate.may === 'waits' ? { ...gate, act: undefined } : gate} />
        {server.changed && (
          <Signal level="caution" actions={<Button variant="primary" size="sm" onClick={() => begin({ what: 'changed', server })}>Look at what changed…</Button>}>
            {[held && `${plural(held, 'tool')} ${held === 1 ? 'is' : 'are'} not what you said yes to, and ${held === 1 ? 'is' : 'are'} not used until you looked.`, fresh && `It has ${plural(fresh, 'new tool')}.`, server.changed.instructions !== undefined && 'What it tells a model is new.'].filter(Boolean).join(' ')}
          </Signal>
        )}
        {nothing && <Signal level="note">It has nothing to use now, as it was last looked at.</Signal>}
        {many && <Find main={false} value={q} onChange={setQ} label={`Search what ${serverCalled(server)} has`} />}
        {tools.length > 0 && (
          <Part title="Tools" end={choose} note={note}>
            <div className="d-settings">
              <Some key={needle} of={tools} first={40}>{(t) => {
                const a = asked({ reach: server.address ? 'Outside' : 'Runs', ahead: t.goes_ahead }, level)
                return (
                  <SettingRow key={t.name} label={titled(t)} desc={<Brief of={t.description || none} />}>
                    {t.held ? <span className="d-badge" data-tone="caution">Changed</span> : <Word asked={a} of={`tool:${t.offered_as}`} />}
                    <Button size="sm" data-id={`tool/${t.name}`} aria-label={`Open ${titled(t)}`} onClick={() => go(`tool/${t.name}`)}>Open</Button>
                    <One name={`tool:${t.offered_as}`} label={titled(t)} whole={gate.on === false} />
                  </SettingRow>
                )
              }}</Some>
            </div>
          </Part>
        )}
        {resources.length > 0 && (
          <Part title="Things to read" end={<Switched label="Models may read them" on={server.models_read !== false} onChange={(on) => void set(server, { models_read: on })} />}>
            <List label="Things to read" className="tools__things"><Some key={needle} of={resources} first={20}>{(r) => <Row key={r.uri} id={`read/${r.uri}`} lead={<Icon icon={BookText} />} title={titled(r)} sub={r.description || r.uri} opens={false} onSelect={() => go(`read/${r.uri}`)} />}</Some></List>
          </Part>
        )}
        {prompts.length > 0 && (
          <Part title="Prompts" note="Requests its maker wrote for you to use. A model can use them by itself only when you let it." end={<Switched label="Models may use them" on={server.models_use_prompts === true} onChange={(on) => void set(server, { models_use_prompts: on })} />}>
            <List label="Prompts" className="tools__things"><Some key={needle} of={prompts} first={20}>{(p) => <Row key={p.name} id={`prompt/${p.name}`} lead={<Icon icon={MessageSquareQuote} />} title={titled(p)} sub={p.description || none} opens={false} onSelect={() => go(`prompt/${p.name}`)} />}</Some></List>
          </Part>
        )}
        {needle && !tools.length && !prompts.length && !resources.length && <Empty compact icon={Wrench} title={`Nothing in it answers to “${q.trim()}”`} action={<Button size="sm" onClick={() => setQ('')}>Show all of it</Button>} />}
        {server.instructions && !needle && <Part title="What it tells a model" note="Given with the first thing a model gets from it, as the server’s words."><pre className="d-code tools__text" tabIndex={0} dir="auto">{server.instructions}</pre></Part>}
        {!needle && <Left of={server.left_out} title="Tools that cannot be used" />}
        {!needle && <Reached server={server} />}
      </Inside>
    </Main>
  )
}
const Switched = ({ label, on, onChange }: { label: string; on: boolean; onChange: (on: boolean) => void }) => <label className="tools__switched"><span>{label}</span><Switch label={label} checked={on} onChange={onChange} /></label>
/** The first lines of a description that may be long: all of it is on the thing's own page. */
const Brief = ({ of }: { of: string }) => <span className="tools__brief" dir="auto">{of}</span>

/** Where it is, how the person is known there, and what holds it. */
function Reached({ server: s }: { server: McpServer }) {
  const signed = s.sign_in
  return (
    <>
      <Part title={s.address ? 'How it is reached' : 'How it is started'} end={<Button size="sm" onClick={() => begin({ what: 'server', server: s })}>Change…</Button>}>
        <pre className="d-code tools__command" tabIndex={0} aria-label={s.address ? 'Its address' : 'The command that starts it'}>{s.address ?? s.command}</pre>
        <FactList>
          {s.near && <Fact name="Where">On this computer or your own network</Fact>}
          {s.folder && <Fact name="Starts in, and may read"><span className="d-mono tools__path" dir="ltr">{s.folder}</span></Fact>}
          {s.headers?.length ? <Fact name="Sent with each request">{s.headers.join(', ')}, kept in the vault</Fact> : null}
          {s.version && <Fact name="Its version">{s.version}</Fact>}
          {s.speaks && <Fact name="Speaks">MCP of {s.speaks}</Fact>}
          <Fact name="Added" title={longTime(s.added_at)}>{moment(s.added_at)}</Fact>
          {s.read_at ? <Fact name="Looked at" title={longTime(s.read_at)}>{moment(s.read_at)}</Fact> : null}
        </FactList>
      </Part>
      {signed && (
        <Part title="Your sign-in" end={signed.signed_in ? <Button size="sm" onClick={() => begin({ what: 'sign-out', server: s })}><Icon icon={LogOut} size="sm" />Sign out…</Button> : <Button size="sm" onClick={() => begin({ what: 'sign-in', server: s })}><Icon icon={LogIn} size="sm" />Sign in…</Button>}>
          <FactList>
            <Fact name="At">{hostOf(signed.issuer)}</Fact>
            <Fact name="Now">{signed.signed_in ? 'Signed in' : 'Signed out'}</Fact>
            {signed.signed_in && signed.since ? <Fact name="Since" title={longTime(signed.since)}>{moment(signed.since)}</Fact> : null}
            {signed.signed_in && (signed.renews ? <Fact name="Renewed">By itself</Fact> : signed.expires_at ? <Fact name="Runs out" title={longTime(signed.expires_at)}>{moment(signed.expires_at)}</Fact> : null)}
            {signed.scopes?.length ? <Fact name="It allows"><span className="d-mono">{signed.scopes.join(', ')}</span></Fact> : null}
          </FactList>
        </Part>
      )}
      <Part title="Good to know">
        <ul className="tools__notes">
          {s.address ? <><li>Somebody else’s computer does what its tools do. Demido cannot undo it.</li><li>It is given what the model writes for a tool, and nothing else of yours.</li></> : <><li>It runs shut in: without the internet, and with nothing of yours but the session’s folder, or one that Demido keeps for it.{s.folder && ' The folder it starts in, it may only read.'}</li><li>A computer that cannot shut a program in runs no server.</li></>}
          <li>A tool that changes is not used until you looked at it.</li>
        </ul>
      </Part>
    </>
  )
}

/* ───────── one thing of it ───────── */

const OfServer = ({ server, title, what, back, actions, children }: { server: McpServer; title: string; what: string; back: () => void; actions?: ReactNode; children: ReactNode }) => (
  <Main title={title} sub={`${what} of ${serverCalled(server)}`} lead={<Back server={server} back={back} />} actions={actions}><Inside>{children}</Inside></Main>
)

function ToolPage({ server, tool, gate, back }: { server: McpServer; tool: ServerTool; gate: Gate; back: () => void }) {
  const { level, choose, note } = useLevel()
  const a = asked({ reach: server.address ? 'Outside' : 'Runs', ahead: tool.goes_ahead }, level)
  const says = [tool.hints?.only_reads ? 'only reads' : '', tool.hints?.destroys ? 'may delete or overwrite things' : ''].filter(Boolean).join(', and ')
  return (
    <OfServer server={server} title={titled(tool)} what="A tool" back={back}>
      <div className="tools__start"><p className="app-page__lead" dir="auto">{tool.description || none}</p></div>
      {tool.held && <Signal level="caution" actions={<Button size="sm" onClick={() => begin({ what: 'changed', server })}>Look at what changed…</Button>}>It is not what you said yes to any more. It is not used until you looked.</Signal>}
      <Try server={server} fields={fieldsOf(tool.input_schema)} start="Run it" use={(args) => ({ use: { tool: tool.name }, args })} />
      <Part title="When a model uses it" end={choose} note={note}>
        <div className="d-settings">
          <SettingRow label="Models may use it" desc={gate.on === false ? `All of ${serverCalled(server)} is off.` : `A model asks for it as ${tool.offered_as}.`}><One name={`tool:${tool.offered_as}`} label={titled(tool)} whole={gate.on === false} /></SettingRow>
          <SettingRow label="Goes ahead without asking" desc="Except in sessions at Cautious. When the tool changes, it asks again."><Switch label="Goes ahead without asking" checked={tool.goes_ahead === true} onChange={(on) => void set(server, { tool: tool.name, goes_ahead: on })} /></SettingRow>
          <SettingRow label="Asking you first" desc={a.when ?? (a.word === 'Goes ahead' ? 'It is used without asking.' : a.word === 'The model decides' ? 'The model says when it should ask you.' : 'Each time a model wants to use it.')}><Word asked={a} /></SettingRow>
        </div>
      </Part>
      {says && <p className="tools__small">The server says that this tool {says}. Anybody can say so: nothing follows from it here.</p>}
    </OfServer>
  )
}

function PromptPage({ server, prompt, back }: { server: McpServer; prompt: ServerPrompt; back: () => void }) {
  return (
    <OfServer server={server} title={titled(prompt)} what="A prompt" back={back}>
      <div className="tools__start"><p className="app-page__lead" dir="auto">{prompt.description || none}</p></div>
      <Try server={server} fields={plainFields(prompt.arguments ?? [])} start="Get it" nothing="It is the same each time: there is nothing to fill in." use={(args) => ({ use: { prompt: prompt.name }, args })}
        about={(args) => ({ about: { kind: 'server', server: server.name, prompt: prompt.name, args }, title: titled(prompt) })} />
    </OfServer>
  )
}

function ReadPage({ server, resource: r, back }: { server: McpServer; resource: ServerResource; back: () => void }) {
  const blanks = r.has_blanks ? blanksOf(r.uri) : []
  const uri = (given: Record<string, unknown>) => (blanks.length ? filledIn(r.uri, given as Record<string, string>) : r.uri)
  return (
    <OfServer server={server} title={titled(r)} what="Something to read" back={back}>
      <div className="tools__start"><p className="app-page__lead" dir="auto">{r.description || none}</p><p className="tools__small d-mono">{r.uri}{r.mime_type ? ` · ${r.mime_type}` : ''}</p></div>
      <Try server={server} fields={plainFields(blanks.map((name) => ({ name })))} start="Read it" nothing="There is nothing to fill in." use={(given) => ({ use: { uri: uri(given) } })}
        about={(given) => ({ about: { kind: 'server', server: server.name, uri: uri(given) }, title: titled(r) })} />
    </OfServer>
  )
}
