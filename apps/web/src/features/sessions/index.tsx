/* Sessions: conversations with a model on this computer, or one chosen elsewhere, kept and run by the core.

   The conversation leads. What the session works with sits where it is used: the model, its thinking, the
   permission level and the folder under the message box; the browser and the folder open beside the
   conversation (panels.tsx), from the header and from the card of each page the model opened. Each message has
   its own actions under it: copy, and for the person's own, edit and send again. */
import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Popover } from '@base-ui/react/popover'
import { Prose } from '@/ui/prose'
import { Tags, AppWindow, FilePen, FolderCog, Image as ImageIcon, KeyRound, Mail, MousePointerClick, NotebookPen, Palette, PanelsTopLeft, UserRound, Network, Pin, PinOff, ArrowDown, ArrowUp, AudioLines, Brain, ImagePlus, X, CalendarClock, MessageSquare, ChevronDown, Copy, FilePlus, Folder, FolderOpen, Globe, Info, ListChecks, Loader, Mic, MicOff, MoreHorizontal, Pencil, Plus, RotateCcw, ShieldCheck, ShieldEllipsis, ShieldHalf, ShieldOff, Square, Trash2, Volume2, Wifi, WifiOff, type LucideIcon, Sparkles } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { Dictation, ReadAloud, getReadyToRead, type Dictated } from '@/data/voice'
import { Navigate, Route, Routes, useLocation, useNavigate, useParams } from 'react-router'
import { useLocal } from '@/data/local-models'
import { getSeer, lendSight, readSeers, readSight, seerName, seesOf, size, useSight, type Seers, type SightState } from '@/data/sight'
import { useDownloads } from '@/data/hub'
import { holdsUp, phaseSaid } from '@/data/phase'
import { chosenModels, dollars, modelName, useProviders } from '@/data/providers'
import { answerNow, answerPermission, madeBy, undoMade, type Made, nameSession, pinMessage, taskAgain, useOpenSession, answerPlan, keepPicture, pictureUrl, changeDiff, changeSession, deleteSession, makeShorter, newSession, queueMessage, readSession, say, sayAgain, sendNow, setUpSandbox, stopAnswer, takeBack, undoChange, useReal, type ContextUse, type CoreChange, type CoreMessage, type CoreStep, type CoreTask, type Level, type PermissionRequest, type PlanProposal, type CorePicture, agentRoster, type AgentMember } from '@/data/real-sessions'
import { Button, Dialog, Glyph, Icon, Menu, Signal, StepRow, Tip, type MenuEntry, useLeaving, useLiveList, ContextMenu, selectedWithin, useLayer } from '@/ui'
import { inField, inFront, isSend, useKeysHere } from '@/ui/keys'
import { asAFile, keepAsFile, openArtifact, useFilesFocus } from '@/data/artifacts'
import { showSettings } from '@/app/settings-at'
import { onCoreEvent } from '@/data/core'
import { back, draftOf, dropDraft, setDraft, under, useDraft } from '@/data/drafts'
import { refresh, useRead } from '@/data/read'
import { useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { runSchedule, scheduleRuns, whenFromNow, type Schedule } from '@/data/schedules'
import { BrowserCard, FolderPanel, shotsOf, type Shot } from './panels'
import { List, RenameSession, TagsDialog, copy } from './list'
import { ServersBar } from './servers'
import { LiveBrowser } from './live-browser'
import { firstModel } from '@/data/model-choices'
import { NOTHING, placeOf, useInserted, type Said } from './draft'
import { GettingStarted, useSetupPlan } from './start'
import { pictureOf, useCharacters, watchCharacters } from '@/data/characters'
import logo from '@brand/logo/demido-symbol-small.svg?raw'
import { AuditShown, type Audit } from '@/desktop/audit'
import { iconOf } from '@/data/apps'
import { DRAGGED, moveTo, usePlaces, type Dragged } from '@/data/places'

/** A changed file as the person knows it: a note of a vault (`vault:<id>/<path>`, DECISIONS I11) by its name and
    its vault's, a file of the session's folder by its path. */
function shownPath(path: string): string {
  const m = /^vault:([^/]+)\/(.+)$/.exec(path)
  if (!m) return path
  const vault = usePlaces.getState().places?.find((p) => p.id === m[1])?.name ?? 'your vault'
  return `your note ${m[2].replace(/\.md$/i, '')} (${vault})`
}
import { fileUrl } from '@/data/session-files'

/** The provider a session's model runs at, by name. `null` for a model on this computer. */
function elsewhere(model: string | null | undefined): string | null {
  if (!model || !model.includes('/')) return null
  const id = model.split('/')[0]
  return useProviders.getState().providers?.find((p) => p.id === id)?.name ?? id
}

/** Whether a session's model is run by a program on this computer (Claude Code, OpenCode). */
function byProgram(model: string | null | undefined): boolean {
  return Boolean(model && ['claude-code/', 'opencode/'].some((p) => model.startsWith(p)))
}

const folderName = (folder: string) => folder.split(/[\\/]/).filter(Boolean).at(-1) ?? folder

/** What a tool is called when it is used, in plain words, and which of its arguments says what it was used on. */
const TOOL_SAID: Record<string, [string, string]> = {
  time: ['Read the clock', ''], calculate: ['Calculated', 'expression'], list_files: ['Listed the files', ''], read_file: ['Read', 'path'], search_files: ['Searched the files for', 'text'],
  add_to_file: ['Added to', 'path'], write_file: ['Wrote', 'path'], edit_file: ['Changed', 'path'], run_command: ['Ran', 'command'], start_server: ['Started the server', 'command'], server_log: ['Read what the server printed', 'server'], stop_server: ['Stopped the server', 'server'],
  message_session: ['Told another session', 'to'], make_schedule: ['Made a schedule:', 'what'], install_theme: ['Installed the theme', 'name'], set_wallpaper: ['Changed the wallpaper to', 'wallpaper'],
  make_app: ['Made the app', 'name'], change_app: ['Changed the app', 'app'], read_app: ['Read the app', 'app'],
  // Demido's own window, changed when the person asks (DECISIONS I21).
  find_in_window: ['Looked in Demido\'s window for', 'words'], read_window_file: ['Read', 'path'], change_window: ['Changed Demido\'s window:', 'path'],
  list_mail: ['Listed your mail', 'folder'], search_mail: ['Searched your mail for', 'words'], read_mail: ['Read message', 'number'], send_mail: ['Sent an email to', 'to'],
  reply_mail: ['Answered', 'to'], save_mail_file: ['Saved from your mail', 'file'],
  search_web: ['Searched for', 'query'], give_file: ['Gave you', 'file_name'], read_page: ['Read', 'url'], read_output: ['Read more of the output, from line', 'from_line'],
  // Demido's browser (DECISIONS Z).
  open_page: ['Opened', 'url'], press: ['Pressed', 'number'], type_text: ['Typed', 'text'],
  // Claude Code's own tools, by their names in its stream.
  Read: ['Read', 'file_path'], Write: ['Wrote', 'file_path'], Edit: ['Changed', 'file_path'], MultiEdit: ['Changed', 'file_path'], NotebookEdit: ['Changed', 'notebook_path'],
  Bash: ['Ran', 'command'], Glob: ['Looked for files', 'pattern'], Grep: ['Searched the files for', 'pattern'], WebFetch: ['Read', 'url'], WebSearch: ['Searched for', 'query'],
  TodoWrite: ['Wrote its to-do list', ''], Task: ['Gave part of it to a helper', 'description'], Agent: ['Gave part of it to a helper', 'description'],
  // OpenCode's own tools, by their names in its updates.
  read: ['Read', 'path'], write: ['Wrote', 'path'], edit: ['Changed', 'path'], shell: ['Ran', 'command'], bash: ['Ran', 'command'], glob: ['Looked for files', 'pattern'],
  grep: ['Searched the files for', 'pattern'], list: ['Listed the files', 'path'], webfetch: ['Read', 'url'], websearch: ['Searched for', 'query'], todowrite: ['Wrote its to-do list', ''],
  // Everything a program changed in the folder in one turn, undone in one go.
  all_it_changed: ['Changed files in the folder', ''],
}
/** What a step does, in one short line, for where there is no room for the step itself. */
export function stepSaid(step: CoreStep): string {
  const [words, arg] = TOOL_SAID[step.tool] ?? [step.tool.replaceAll('_', ' '), '']
  const about = arg ? step.args?.[arg] : undefined
  return typeof about === 'string' || typeof about === 'number' ? `${words} ${flat(String(about), 60)}` : words
}
/** The four levels. One shield each, so the level reads from the icon alone: whole, half, deciding, off. */
const LEVELS: Record<Level, { label: string; hint: string; text: string; icon: LucideIcon }> = {
  cautious: { label: 'Cautious', icon: ShieldCheck, hint: 'Asks before every tool', text: 'Asks you before every use of a tool that reaches the folder or the internet, reading included.' },
  balanced: { label: 'Balanced', icon: ShieldHalf, hint: 'Asks before programs', text: 'Reads and changes files in the folder without asking: a change can be undone. Asks before every program, before an address the model wrote itself, and, once the session read the internet, before a change to a file.' },
  smart: { label: 'Smart', icon: ShieldEllipsis, hint: 'The model decides', text: 'The model decides when to ask you, wherever Balanced would ask. A page or a file can talk a small model into going ahead; the folder, the sandbox and Undo hold as at Balanced.' },
  autonomous: { label: 'Autonomous', icon: ShieldOff, hint: 'Hardly ever asks', text: 'Asks only before what reaches further than this session: a change to Demido itself, or to a file that other programs obey. A model that obeys something it read can then send what it has read to any address.' },
}
const flat = (text: string, most: number) => { const one = text.replace(/\s+/g, ' ').trim(); return one.length > most ? `${one.slice(0, most)}…` : one }

/** What a change changed, fetched when it is opened: the lines that went, and the lines that came. */
function ChangeShown({ change }: { change: CoreChange }) {
  const [text, setText] = useState<string | null>(null)
  const [failed, setFailed] = useState<string | null>(null)
  const load = () => {
    if (text !== null || failed) return
    changeDiff(change.session_id, change.id).then(setText, (e: Error) => setFailed(e.message))
  }
  const kind = (line: string) =>
    line.startsWith('+++') || line.startsWith('---') ? 'file' : line.startsWith('+') ? 'add' : line.startsWith('-') ? 'del' : line.startsWith('@@') ? 'hunk' : undefined
  return (
    <details className="d-disclosure chat__diff" onToggle={(e) => { if (e.currentTarget.open) load() }}>
      <summary>Changes <span className="d-text-tertiary">{change.diff_stat}</span></summary>
      <div className="d-disclosure__body">
        {failed ? <p className="d-type-caption d-text-secondary">{failed}</p>
          : text === null ? <p className="d-type-caption d-text-tertiary"><Glyph name="task-running" busy /></p>
          : <pre className="d-code chat__diff-text"><code>{text.replace(/\n$/, '').split('\n').map((line, i) => <span key={i} data-line={kind(line)}>{line}{'\n'}</span>)}</code></pre>}
      </div>
    </details>
  )
}

/** One use of a tool: what was asked for and what came back. Opened, it shows the request as the model made it.
    A use that changed a file can be undone from here, and shows what it changed. */
/** What a finished step gave, at a glance: a page's site, a short answer as it is, or how long a long one is. The
    whole of it is one press away, under the step. */
function glance(step: CoreStep): string {
  if (step.page?.address) { try { return new URL(step.page.address).host } catch { return '' } }
  const said = (step.result ?? '').trim()
  if (!said) return ''
  if (!said.includes('\n') && said.length <= 48) return said
  const lines = said.split('\n').length
  return lines > 1 ? `${lines.toLocaleString()} lines` : flat(said, 40)
}

function ToolUse({ step, at, change, session, program }: { step: CoreStep; at: string; change?: CoreChange; session: string; program?: boolean }) {
  // Demido's own tools used by a program come under the program's name for them (DECISIONS U40): said as Demido's.
  const own = step.tool.replace(/^mcp__demido__|^demido_/, '')
  const [said, on] = TOOL_SAID[own] ?? [step.tool, '']
  const value = (name: string) => { const v = (step.args ?? {})[name]; return typeof v === 'string' ? v : v === undefined ? '' : JSON.stringify(v) }
  const shown = on ? value(on) : Object.keys(step.args ?? {}).map(value).join(', ')
  const denied = step.state === 'refused' && step.result === 'the person said no'
  const refused = step.state === 'refused' && !denied
  return (
    <div className="chat__use">
      <div className="chat__step">
        <StepRow step={{
          id: at,
          state: step.state === 'running' ? 'running' : step.state === 'waiting' ? 'needs-input' : step.state === 'done' ? 'done' : 'failed',
          what: refused ? (program ? `${said}: not allowed` : `Asked for ${step.tool} in a way that cannot be used`) : denied ? `${said}: you said no` : said,
          code: refused ? undefined : flat(shown, 80) || undefined,
          meta: step.state === 'done' ? glance(step) : step.state === 'running' ? '' : step.state === 'waiting' ? 'waiting for you' : step.state === 'refused' ? 'not run' : 'could not',
          request: JSON.stringify({ tool: step.tool, args: step.args }, null, 1),
          output: step.state === 'running' || step.state === 'waiting' ? undefined : step.result,
        }} />
        {step.artifact && step.state === 'done' && <Button variant="ghost" size="sm" onClick={() => { if (step.artifact) openArtifact(session, step.artifact.id, step.artifact.n) }}>Open</Button>}
        {step.tool === 'make_schedule' && step.state === 'done' && <Button variant="ghost" size="sm" onClick={() => { window.location.hash = '#/schedules' }}>Schedules</Button>}
        {step.output && <Tip label="Everything it printed"><a className="d-button d-button--ghost d-button--sm" href={`/api/v1/sessions/${session}/outputs/${step.output}`} target="_blank" rel="noopener">Output</a></Tip>}
        {step.model_chose === 'go' && <Tip label="At Smart the model chose not to ask you, both ways round."><span className="d-type-caption d-text-tertiary">model's call</span></Tip>}
        {change && (change.undone_at
          ? <span className="d-type-caption d-text-tertiary">Undone</span>
          : <Tip label={change.whole_folder ? 'Puts the whole folder back as it was before this command ran.' : change.created ? `Removes ${shownPath(change.path)}: this created it.` : `Puts ${shownPath(change.path)} back as it was.`}><Button variant="ghost" size="sm" onClick={() => void undoChange(change.session_id, change.id)}>Undo</Button></Tip>)}
      </div>
      {change?.diff_stat && <ChangeShown change={change} />}
    </div>
  )
}

/** The sandbox, set up from here where the core's computer allows it (Windows, DECISIONS T27). */
function SetUpSandbox({ id }: { id: string }) {
  const [busy, setBusy] = useState(false)
  return <Tip label="Windows asks for an administrator once. Programs then run as a user of Demido's own, with no network."><Button size="sm" disabled={busy} onClick={() => { setBusy(true); void setUpSandbox(id).finally(() => setBusy(false)) }}>{busy ? 'Windows asks first…' : 'Set up the sandbox'}</Button></Tip>
}

/** What the person is shown of an app a model would make or change: what it would be granted, its page, the review. */
function AppAsked({ args }: { args: Record<string, unknown> }) {
  const asks = Array.isArray(args.needs_said) ? (args.needs_said as string[]) : []
  const Own = iconOf(String(args.icon ?? ''))
  return (
    <div className="apps__asked">
      <div className="apps__who"><span className="apps__icon"><Own /></span><strong>{String(args.app_name ?? args.name ?? 'An app')}</strong></div>
      {asks.length ? <><p className="d-permission__why">Saying yes lets it:</p><ul className="apps__needs">{asks.map((a) => <li key={a}>{a}</li>)}</ul></> : <p className="d-permission__why">It asks for nothing more of Demido's.</p>}
      {typeof args.page === 'string' && <details className="d-disclosure"><summary>Its page ({Math.max(1, Math.round(args.page.length / 1024))} kB)</summary><div className="d-disclosure__body"><pre className="d-code apps__page"><code>{args.page}</code></pre></div></details>}
      {typeof args.audit === 'object' && args.audit !== null && <AuditShown audit={args.audit as Audit} of="app" />}
    </div>
  )
}

/** What a question is about, in a few words. */
export function riskOf({ tool, reach, once_only, args }: PermissionRequest): string {
  if (tool === 'spend_more') return 'Costs more than you set for one answer'
  // The page of a server a model started, and the sites it wants to load from (DECISIONS T34).
  if (Array.isArray(args.hosts)) return "A server's page wants to reach the internet"
  switch (reach) {
    case 'runs': return 'Runs a program'
    case 'changes': return once_only ? 'Changes a file that other programs obey' : 'Changes a file'
    case 'looks': return tool === 'change_window' ? "Changes Demido's window" : 'Changes how Demido looks'
    case 'apps': return 'An app in Demido'
    case 'network': return tool === 'run_script' ? 'A script the model wrote' : !once_only ? 'Reads the internet' : tool === 'type_text' ? 'Words the model wrote' : 'An address the model wrote'
    case 'mail': return 'Reads your mail'
    case 'chats': return 'Reads your chats'
    case 'sends': return tool === 'mark_chat_read' ? 'Marks a chat as read' : 'Sends a message as you'
    case 'schedules': return 'Makes a schedule'
    case 'signins': return 'Uses your sign-ins'
    default: return 'Reads'
  }
}

export function Asking({ request }: { request: PermissionRequest }) {
  const answer = (said: 'once' | 'session' | 'no') => void answerPermission(request.session_id, request.id, said)
  return (
    <section className="d-permission" data-risk={request.reach === 'runs' || request.once_only ? 'high' : request.reach === 'changes' ? 'medium' : 'low'} aria-label={request.what}>
      <header className="d-permission__head">
        <span className="d-permission__risk">{riskOf(request)}</span>
      </header>
      <pre className="d-permission__what"><code>{request.what}</code></pre>
      <p className="d-permission__why">{request.why}</p>
      {/* A theme a model would install (DECISIONS I7): its CSS whole, and how it was looked at. */}
      {request.tool === 'install_theme' && typeof request.args.css === 'string' && <pre className="d-code audit__css"><code>{request.args.css}</code></pre>}
      {request.tool === 'install_theme' && request.args.audited === false && <p className="d-permission__why">No model looked at it first: the model says you asked it not to.</p>}
      {request.tool === 'install_theme' && typeof request.args.audit === 'object' && request.args.audit !== null && <AuditShown audit={request.args.audit as Audit} />}
      {/* A message a model would send (DECISIONS Y5, Y17): all it says, as it would go; an answer's quote goes under it. */}
      {(request.tool === 'send_mail' || request.tool === 'reply_mail') && typeof request.args.text === 'string' && <pre className="asked-mail">{request.args.text}</pre>}
      {/* An app a model would make or change (DECISIONS I14, I15): what it asks for, its page, and how it was looked at. */}
      {(request.tool === 'make_app' || request.tool === 'change_app') && <AppAsked args={request.args} />}
      {/* A change to Demido's window (DECISIONS I23): the lines it changes, and how Demido read it. */}
      {request.tool === 'change_window' && typeof request.args.diff === 'string' && <pre className="d-code audit__css"><code>{request.args.diff}</code></pre>}
      {request.tool === 'change_window' && typeof request.args.audit === 'object' && request.args.audit !== null && <AuditShown audit={request.args.audit as Audit} of="change" />}
      <details className="d-disclosure">
        <summary>The request</summary>
        <div className="d-disclosure__body"><pre className="d-code"><code>{JSON.stringify({ tool: request.tool, args: request.args }, null, 1)}</code></pre></div>
      </details>
      <div className="d-permission__actions">
        <Button onClick={() => answer('no')}>No</Button>
        {/* A yes to an address the model wrote is for that one address. */}
        {!request.once_only && <Tip label={`Do not ask again for ${request.tool} in this session`}><Button onClick={() => answer('session')}>Always here</Button></Tip>}
        {/* What is asked each time is asked for a reason: neither answer is the louder one. */}
        <Button variant={request.once_only ? undefined : 'primary'} onClick={() => answer('once')}>Yes</Button>
      </div>
    </section>
  )
}

/** A plan shown for the person's yes before it runs (DECISIONS L26): each task a line to reword or cross
    out, a line to add, then Go; Cancel stops the answer with nothing done. */
export function PlanForYes({ proposal }: { proposal: PlanProposal }) {
  const [steps, setSteps] = useState<string[]>(proposal.steps)
  // The model the person chooses for each task (DECISIONS O20): empty, it is chosen for it.
  const [models, setModels] = useState<string[]>(proposal.steps.map(() => ''))
  const [roster, setRoster] = useState<AgentMember[]>([])
  const [busy, setBusy] = useState(false)
  const card = useRef<HTMLElement>(null)
  // It waits for the person: brought into view, not left below the message box.
  useEffect(() => { card.current?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }) }, [])
  useEffect(() => { agentRoster().then(setRoster, () => {}) }, [])
  const paired = steps.map((s, i) => [s.trim(), models[i] ?? ''] as const).filter(([s]) => s)
  const kept = paired.map(([s]) => s)
  const changed = kept.length !== proposal.steps.length || kept.some((s, i) => s !== proposal.steps[i]) || models.some(Boolean)
  const send = async (answer: string[] | null) => { setBusy(true); if (!(await answerPlan(proposal.session_id, answer, answer ? paired.map(([, m]) => m || null) : undefined))) setBusy(false) }
  return (
    <section ref={card} className="d-permission chat__plan" data-risk="low" aria-label="The plan, for your yes">
      <header className="d-permission__head"><span className="d-permission__risk">The plan, before it runs</span></header>
      <ol className="chat__plan-steps">
        {steps.map((step, i) => (
          <li key={i} className="chat__plan-step">
            <input className="d-input" value={step} maxLength={300} aria-label={`Task ${i + 1}`} disabled={busy}
              onChange={(e) => setSteps(steps.map((s, j) => (j === i ? e.target.value : s)))}
              onKeyDown={(e) => { if (isSend(e) && kept.length && !busy) { e.preventDefault(); void send(kept) } }} />
            {roster.length > 1 && (
              <select className="d-input chat__plan-model" aria-label={`The model for task ${i + 1}`} disabled={busy} value={models[i] ?? ''} onChange={(e) => setModels(models.map((m, j) => (j === i ? e.target.value : m)))}>
                <option value="">Chosen for it</option>
                {roster.map((m) => <option key={m.id} value={m.id}>{m.id}</option>)}
              </select>
            )}
            <Tip label="Cross it out"><Button variant="ghost" size="sm" iconOnly aria-label={`Cross out task ${i + 1}`} disabled={busy || steps.length === 1} onClick={() => { setSteps(steps.filter((_, j) => j !== i)); setModels(models.filter((_, j) => j !== i)) }}><Icon icon={Trash2} size="sm" /></Button></Tip>
          </li>
        ))}
      </ol>
      <div className="d-permission__actions">
        <Button variant="ghost" size="sm" disabled={busy || steps.length >= 8} onClick={() => { setSteps([...steps, '']); setModels([...models, '']) }}><Icon icon={Plus} size="sm" />Add a task</Button>
        <span className="app-spacer" />
        <Button disabled={busy} onClick={() => void send(null)}>Cancel</Button>
        <Button variant="primary" disabled={busy || !kept.length} onClick={() => void send(kept)}>{changed ? 'Go with my changes' : 'Go'}</Button>
      </div>
    </section>
  )
}

/** Who did a task, in a few words (O20): the model when it was not the session's, who chose it, and a fresh context. */
function agentWords(t: CoreTask): string | null {
  const by: Record<string, string> = { person: 'chosen by you', pictures: 'it sees pictures', model: 'chosen by the model', rule: "by Demido's rule" }
  const parts = [t.model ? `on ${t.model}` : null, t.model && t.chosen_by && by[t.chosen_by] ? by[t.chosen_by] : null, t.fresh ? 'fresh context' : null].filter(Boolean)
  if (!parts.length && t.note) return 'note'
  return parts.length ? parts.join(' · ') : null
}

const TASK_SAID: Record<CoreTask['state'], [string, string]> = { pending: ['pending', 'Pending'], running: ['running', 'In progress'], done: ['done', 'Done'], failed: ['failed', 'Failed'], stopped: ['skipped', 'Stopped'] }

/** The tasks a piece of work was split into: a checklist, each task with what it gave and the tools it used. */
function TaskList({ tasks, changes, parent = null, again }: { tasks: CoreTask[]; changes: CoreChange[]; parent?: string | null; again?: (task: CoreTask, said: string) => void }) {
  const mine = tasks.filter((t) => t.parent_id === parent).sort((a, b) => a.position - b.position)
  // The task being done again (L33): what the person says was wrong, before it goes.
  const [redoing, setRedoing] = useState<string | null>(null)
  const [said, setSaid] = useState('')
  if (!mine.length) return null
  return (
    <ul className="d-tasks">
      {mine.map((t) => (
        <li key={t.id} className="d-task" data-state={TASK_SAID[t.state][0]}>
          <div className="d-task__row">
            <span className="d-glyph" role="img" aria-label={TASK_SAID[t.state][1]} />
            <span className="d-task__label">{t.title}</span>
            {agentWords(t) && <Tip label={t.note ?? agentWords(t)!}><span className="d-badge d-badge--outline">{agentWords(t)}</span></Tip>}
            {again && ['done', 'failed', 'stopped'].includes(t.state) && redoing !== t.id && (
              <Tip label="Do this task again, by itself: the ones before it stay"><Button variant="ghost" size="sm" iconOnly aria-label={`Do “${t.title}” again`} onClick={() => { setRedoing(t.id); setSaid('') }}><Icon icon={RotateCcw} size="sm" /></Button></Tip>
            )}
          </div>
          {again && redoing === t.id && (
            <form className="chat__task-again" onSubmit={(e) => { e.preventDefault(); again(t, said.trim()); setRedoing(null) }}>
              <input className="d-input" autoFocus aria-label="What was wrong with it" placeholder="What was wrong with it? (you may leave it empty)" value={said} onChange={(e) => setSaid(e.target.value)}
                onKeyDown={(e) => { if (e.key === 'Escape') setRedoing(null) }} />
              <Button size="sm" variant="primary" type="submit">Do it again</Button>
              <Button size="sm" variant="ghost" onClick={() => setRedoing(null)}>Cancel</Button>
            </form>
          )}
          {(t.result || t.steps.length > 0) && (
            <div className="chat__task-gave">
              {t.steps.map((step, i) => <ToolUse key={i} step={step} at={`${t.id}-${i}`} change={changes.find((c) => c.id === step.change)} session={t.session_id} />)}
              {t.result && <p className="d-type-small d-text-secondary" style={{ whiteSpace: 'pre-wrap' }}>{t.result}</p>}
            </div>
          )}
          <TaskList tasks={tasks} changes={changes} parent={t.id} again={again} />
        </li>
      ))}
    </ul>
  )
}

/** Pins a message so that it is given to the model word for word however short the conversation is made (L32), or lets
    it go. Shown pressed while pinned. */
function PinButton({ m }: { m: CoreMessage }) {
  return (
    <Tip label={m.pinned ? 'Pinned: kept word for word, however short the conversation is made. Press to let it go.' : 'Pin: keep it word for word, however short the conversation is made'}>
      <Button variant="ghost" size="sm" iconOnly aria-label={m.pinned ? 'Let go' : 'Pin'} pressed={m.pinned} onClick={() => void pinMessage(m.session_id, m.id, !m.pinned)}><Icon icon={m.pinned ? PinOff : Pin} size="sm" /></Button>
    </Tip>
  )
}

/** Reads an answer aloud with voice mode's voice (DECISIONS V11), and stops it. */
function ReadItAloud({ m }: { m: CoreMessage }) {
  const voice = useSetting<string>('voice.real', '2181')
  const [state, setState] = useState<'idle' | 'starting' | 'speaking'>('idle')
  const reading = useRef<ReadAloud | null>(null)
  useEffect(() => () => reading.current?.stop(), [])
  const start = () => {
    reading.current = new ReadAloud(m.id, voice, (s, why) => {
      if (s === 'failed') toast(`Not read aloud. ${why ?? ''}`, undefined, 'task-failed')
      setState(s === 'starting' ? 'starting' : s === 'speaking' ? 'speaking' : 'idle')
    })
    reading.current.start()
  }
  return state === 'idle'
    ? <Tip label="Read aloud"><Button variant="ghost" size="sm" iconOnly aria-label="Read aloud" onClick={start} onPointerEnter={() => getReadyToRead(voice)} onFocus={() => getReadyToRead(voice)}><Icon icon={Volume2} size="sm" /></Button></Tip>
    : <Tip label="Stop"><Button variant="ghost" size="sm" iconOnly pressed aria-label="Stop reading aloud" onClick={() => reading.current?.stop()}><Icon icon={state === 'starting' ? Loader : Square} size="sm" /></Button></Tip>
}

/** Keeps an answer, or its one block of code, as a file of the session's own: an artifact, as a model gives one. */
function KeepAsFile({ m }: { m: CoreMessage }) {
  const [open, setOpen] = useState(false)
  const proposed = asAFile(m.content)
  const [name, setName] = useState(proposed.name)
  const [problem, setProblem] = useState<string | null>(null)
  const keep = async () => {
    if (!name.trim()) return
    try {
      const kept = await keepAsFile(m.session_id, name.trim(), proposed.text, m.id)
      setOpen(false)
      openArtifact(m.session_id, kept.artifact.id, kept.n)
    } catch (e) {
      setProblem((e as Error).message)
    }
  }
  return (
    <>
      <Tip label="Keep as a file"><Button variant="ghost" size="sm" iconOnly aria-label="Keep as a file" onClick={() => { setName(proposed.name); setProblem(null); setOpen(true) }}><Icon icon={FilePlus} size="sm" /></Button></Tip>
      {open && (
        <Dialog open onOpenChange={(o) => !o && setOpen(false)} title="Keep as a file"
          text={proposed.text === m.content ? 'The whole answer. The same name again keeps a new version.' : 'Its block of code. The same name again keeps a new version.'}
          actions={<><Button onClick={() => setOpen(false)}>Cancel</Button><Button variant="primary" disabled={!name.trim()} onClick={() => void keep()}>Keep</Button></>}>
          <form className="app-stack" style={{ marginBlockStart: 'var(--d-space-16)' }} onSubmit={(e) => { e.preventDefault(); void keep() }}>
            <input className="d-input d-input--mono" aria-label="Its name" autoFocus value={name} onChange={(e) => setName(e.target.value)} />
            {problem && <Signal level="caution">{problem}</Signal>}
          </form>
        </Dialog>
      )}
    </>
  )
}

/** Asks before saying a message again when later messages would go with it. */
function AgainConfirm({ count, onYes, onNo }: { count: number; onYes: () => void; onNo: () => void }) {
  return (
    <Dialog open onOpenChange={(o) => !o && onNo()} title="Send it again from here?" text={`The ${count} messages after it go. Files the model changed stay as they are.`}
      actions={<><Button onClick={onNo}>Cancel</Button><Button variant="primary" onClick={onYes}>Send again</Button></>} />
  )
}

interface MessageProps {
  m: CoreMessage
  tasks: CoreTask[]
  changes: CoreChange[]
  asking?: PermissionRequest | null
  /** A plan of this answer waiting for the person's yes. */
  proposal?: PlanProposal | null
  folder: boolean
  /** Whether the session is being answered: nothing is said again meanwhile. */
  answering: boolean
  /** How many messages come after this one. */
  after: number
  /** The person's message this answer answers, to ask it again. */
  request?: CoreMessage
  onPage: (shot: Shot) => void
  /** A schedule's session: what each run changed is said under its answer (J15). */
  run?: boolean
}

function Mine({ m, answering, after }: { m: CoreMessage; answering: boolean; after: number }) {
  const [editing, setEditing] = useState(false)
  // What was changed in it and not sent is kept, as what is typed in the box is.
  const place = `edit/${m.session_id}/${m.id}`
  const [text, setText] = useDraft(place, m.content)
  const [asking, setAsking] = useState<string | null | undefined>(undefined)
  const mine = useRef<HTMLElement>(null)
  // Said again with its text (null: as it was), once the person agreed when later messages go with it.
  const go = (content: string | null) => {
    if (after > 1 && asking === undefined) return setAsking(content)
    setAsking(undefined)
    setEditing(false)
    void sayAgain(m.session_id, m.id, content ?? undefined).then((sent) => {
      if (content === null) return
      if (sent) dropDraft(place)
      else setEditing(true)
    })
  }
  if (editing)
    return (
      <article className="d-message" data-from="user">
        <form className="chat__edit" onSubmit={(e) => { e.preventDefault(); if (text.trim()) go(text.trim()) }}>
          <textarea className="d-composer__input" aria-label="Your message, edited" autoFocus value={text} onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => { if (isSend(e)) { e.preventDefault(); if (text.trim() && !answering) go(text.trim()) } else if (e.key === 'Escape' && !e.nativeEvent.isComposing) { e.preventDefault(); setEditing(false) } }} />
          <div className="chat__edit-bar">
            <Button size="sm" variant="ghost" onClick={() => { setEditing(false); dropDraft(place) }}>Cancel</Button>
            <Button size="sm" variant="primary" type="submit" disabled={!text.trim() || answering}>Send</Button>
          </div>
        </form>
        {asking !== undefined && <AgainConfirm count={after} onYes={() => go(asking)} onNo={() => setAsking(undefined)} />}
      </article>
    )
  return (
    <ContextMenu items={[
      { label: 'Copy', lead: <Icon icon={Copy} size="sm" />, onSelect: () => copy(selectedWithin(mine.current) || m.content) },
      { label: m.pinned ? 'Let go' : 'Pin: kept word for word', lead: <Icon icon={m.pinned ? PinOff : Pin} size="sm" />, onSelect: () => void pinMessage(m.session_id, m.id, !m.pinned) },
      { label: 'Edit', lead: <Icon icon={Pencil} size="sm" />, disabled: answering, onSelect: () => setEditing(true) },
      { label: 'Send again', lead: <Icon icon={RotateCcw} size="sm" />, disabled: answering, onSelect: () => go(null) },
    ]}>
    <article className="d-message" data-from="user" data-pinned={m.pinned ? '' : undefined} ref={mine}>
      {m.pictures && m.pictures.length > 0 && (
        <div className="chat__pictures chat__pictures--sent">
          {m.pictures.map((p) => <a key={p.id} className="chat__picture" href={pictureUrl(m.session_id, p.id)} target="_blank" rel="noreferrer"><img src={pictureUrl(m.session_id, p.id)} alt="A picture you gave" loading="lazy" /></a>)}
        </div>
      )}
      <Described m={m} />
      <div className="d-message__body">{m.content}</div>
      <div className="d-message__actions">
        <Tip label="Copy"><Button variant="ghost" size="sm" iconOnly aria-label="Copy" onClick={() => copy(m.content)}><Icon icon={Copy} size="sm" /></Button></Tip>
        <PinButton m={m} />
        <Tip label="Edit"><Button variant="ghost" size="sm" iconOnly aria-label="Edit" disabled={answering} onClick={() => setEditing(true)}><Icon icon={Pencil} size="sm" /></Button></Tip>
        <Tip label="Send again"><Button variant="ghost" size="sm" iconOnly aria-label="Send again" disabled={answering} onClick={() => go(null)}><Icon icon={RotateCcw} size="sm" /></Button></Tip>
      </div>
      {asking !== undefined && <AgainConfirm count={after} onYes={() => go(asking)} onNo={() => setAsking(undefined)} />}
    </article>
    </ContextMenu>
  )
}

/** Under a message whose pictures a model that sees described for a session's model that cannot see (DECISIONS L37):
    who described them, and their words, which open under it. While it looks: who is looking. */
function Described({ m }: { m: CoreMessage }) {
  const looking = useReal((s) => s.describing[m.id])
  const [open, setOpen] = useState(false)
  const described = (m.pictures ?? []).filter((p) => p.described)
  if (looking) return <p className="d-type-caption d-text-secondary chat__described"><Glyph name="task-running" busy /> {looking} is looking at the {(m.pictures?.length ?? 0) > 1 ? 'pictures' : 'picture'}…</p>
  if (!described.length) return null
  const by = [...new Set(described.map((p) => p.described!.by))].join(' and ')
  return (
    <div className="chat__described">
      <button type="button" className="d-type-caption d-text-secondary chat__described-toggle" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Icon icon={ImageIcon} size="sm" /> Described by {by}<span className="chat__described-chevron" data-open={open ? '' : undefined}><Icon icon={ChevronDown} size="sm" /></span>
      </button>
      {open && (
        <div className="app-stack chat__described-text">
          <span className="d-type-caption d-text-tertiary">The model of this session cannot see, so {by} looked at {described.length > 1 ? 'the pictures' : 'the picture'} and wrote what it saw. The model was given these words, marked as another model's and not yours.</span>
          {described.map((p, i) => <Prose key={p.id} text={(described.length > 1 ? `**Picture ${i + 1}.** ` : '') + p.described!.text} />)}
        </div>
      )}
    </div>
  )
}

/** One message. Drawn again only when something of it changes: while an answer is written, only that one is. */
const MessageView = memo(function MessageView({ m, tasks, changes, asking, proposal, folder, answering, after, request, onPage, run }: MessageProps) {
  // The words and the doings of an answer being written are read here, by that answer alone.
  const live = useReal((s) => s.writing[m.id])
  const doing = useReal((s) => s.working[m.id])
  const loading = useLocal((s) => s.list?.models.find((x) => x.id === m.model)?.state === 'loading')
  const at = useProviders(() => elsewhere(m.model))
  const phase = doing?.phase
  const [again, setAgain] = useState(false)
  const article = useRef<HTMLElement>(null)
  if (m.role === 'user') return <Mine m={m} answering={answering} after={after} />
  // A message from another session in the same folder, or Demido's note of what it changed (DECISIONS S5).
  if (m.role === 'session') {
    const [from, ...rest] = m.content.split('\n')
    return (
      <article className="d-message chat__from-session" data-from="session" aria-label={`From ${from}`}>
        <div className="app-row" style={{ gap: 'var(--d-space-8)' }}><span className="d-type-caption d-text-secondary">{from.startsWith("Demido's note") ? from : from}</span><span className="d-untrusted">another session · data</span></div>
        <div className="d-message__body" style={{ whiteSpace: 'pre-wrap' }}>{rest.join('\n')}</div>
      </article>
    )
  }
  const writing = m.state === 'answering'
  const text = writing ? (live?.text ?? '') : m.content
  const thought = writing ? (live?.thought ?? '') : (m.thought ?? '')
  // While it is being written, what it is doing comes as news; afterwards, from what is stored.
  const steps = ((writing ? doing?.steps : undefined) ?? m.steps ?? []).filter((s) => s.tool !== 'plan')
  const split = (writing ? doing?.tasks : undefined) ?? tasks
  const busy = steps.length > 0 || split.length > 0
  // The last page the model saw in this answer, as a card.
  const page = shotsOf([{ ...m, steps }]).at(-1)
  const t = m.timings
  const ask = () => { if (request) void sayAgain(m.session_id, request.id) }
  // The menu's entries press the same buttons as the row under the answer: one place does each thing.
  const pressIn = (label: string) => (article.current?.querySelector(`.chat__actions button[aria-label="${label}"]`) as HTMLButtonElement | null)?.click()
  const menu: MenuEntry[] = writing ? [] : [
    ...(m.content.trim() ? [{ label: 'Copy', lead: <Icon icon={Copy} size="sm" />, onSelect: () => copy(selectedWithin(article.current) || m.content) }] : []),
    ...(m.state === 'done' && m.content.trim() ? [{ label: m.pinned ? 'Let go' : 'Pin: kept word for word', lead: <Icon icon={m.pinned ? PinOff : Pin} size="sm" />, onSelect: () => void pinMessage(m.session_id, m.id, !m.pinned) }] : []),
    ...(request ? [{ label: 'Ask again', lead: <Icon icon={RotateCcw} size="sm" />, disabled: answering, onSelect: () => (after > 0 ? setAgain(true) : ask()) }] : []),
    ...(m.state === 'done' && m.content.trim() ? [
      { label: 'Read aloud', lead: <Icon icon={Volume2} size="sm" />, onSelect: () => pressIn('Read aloud') },
      { label: 'Keep as a file…', lead: <Icon icon={FilePlus} size="sm" />, onSelect: () => pressIn('Keep as a file') },
    ] : []),
  ]
  return (
    <ContextMenu items={menu}>
    <article className="d-message" data-from="assistant" data-pinned={m.pinned ? '' : undefined} ref={article}>
      <div className="d-message__body chat__blocks">
        {writing && !text && !thought && !busy && <p className="d-text-secondary"><Glyph name="model-loading" busy /> {phase ? phaseSaid(phase, modelName(m.model ?? '')) : at ? at : loading ? m.model : ''}</p>}
        {steps.map((step, i) => <ToolUse key={i} step={step} at={`${m.id}-${i}`} change={changes.find((c) => c.id === step.change)} session={m.session_id} program={byProgram(m.model)} />)}
        {page && <BrowserCard session={m.session_id} shot={page} onOpen={() => onPage(page)} />}
        {split.length > 0 && <TaskList tasks={split} changes={changes} again={!writing && !answering && after === 0 ? (t, said) => void taskAgain(m.session_id, t.id, said) : undefined} />}
        {writing && proposal && <PlanForYes key={proposal.asked_at} proposal={proposal} />}
        {writing && asking && <Asking request={asking} />}
        {thought && (
          // Open while it is being thought, so it can be watched. Folded away once the answer has begun.
          <details className="d-thinking" open={writing && !text ? true : undefined}>
            <summary>{writing && !text ? 'Thinking…' : 'Thought'}</summary>
            <pre>{thought}</pre>
          </details>
        )}
        {/* A provider's model cannot be told from outside to end its thought. */}
        {writing && thought && !text && !at && <div><Button size="sm" onClick={() => void answerNow(m.session_id)}>Answer now</Button></div>}
        {text && <Prose text={text} writing={writing} />}
        {/* Held up in the middle: a provider too busy to go on, a conversation being made shorter. */}
        {writing && (text || thought || busy) && phase && holdsUp(phase) && <p className="d-text-secondary"><Glyph name="model-loading" busy /> {phaseSaid(phase, modelName(m.model ?? ''))}</p>}
        {m.state === 'stopped' && <Signal level="note">{m.problem ?? 'Stopped.'}</Signal>}
        {/* Something Demido did about a whole answer: a chart the model was asked to write again. */}
        {m.state === 'done' && m.problem && <Signal level="note">{m.problem}</Signal>}
        {m.state === 'failed' && <Signal level="caution">{m.problem ?? 'The answer failed.'}</Signal>}
        {run && !writing && steps.length > 0 && <RunMade m={m} changes={changes} />}
      </div>
      {!writing && (
        <div className="d-message__actions chat__actions">
          {m.content.trim() && <Tip label="Copy"><Button variant="ghost" size="sm" iconOnly aria-label="Copy" onClick={() => copy(m.content)}><Icon icon={Copy} size="sm" /></Button></Tip>}
          {m.state === 'done' && m.content.trim() && <PinButton m={m} />}
          {request && <Tip label="Ask again"><Button variant="ghost" size="sm" iconOnly aria-label="Ask again" disabled={answering} onClick={() => (after > 0 ? setAgain(true) : ask())}><Icon icon={RotateCcw} size="sm" /></Button></Tip>}
          {m.state === 'done' && m.content.trim() && <><ReadItAloud m={m} /><KeepAsFile m={m} /></>}
          {t && t.written > 0 && (
            <Tip label={<>{m.model}<br />{t.written} tokens written{t.per_second > 0 ? `, ${Math.round(t.per_second)} a second` : ''}<br />Prompt: {t.read} read, {t.reused} reused{t.cost_usd !== undefined ? <><br />{dollars(t.cost_usd)}{byProgram(m.model) ? ` by ${at}'s own count` : t.cost_exact ? '' : ' (estimated)'}</> : null}</>}>
              <span className="chat__meta">{t.per_second > 0 ? `${Math.round(t.per_second)} t/s` : `${t.written} t`}{t.cost_usd !== undefined ? ` · ${dollars(t.cost_usd)}` : ''}</span>
            </Tip>
          )}
          {/* In a session with a folder, an answer about files that read no file is an answer from nowhere. Small models write those. */}
          {folder && m.state === 'done' && !busy && <Tip label="No file was read or changed for this answer."><span className="chat__meta chat__meta--flag"><Icon icon={Info} size="sm" /> no file read</span></Tip>}
        </div>
      )}
      {again && <AgainConfirm count={after + 1} onYes={() => { setAgain(false); ask() }} onNo={() => setAgain(false)} />}
    </article>
    </ContextMenu>
  )
})

const MADE_ICON: Record<string, LucideIcon> = {
  file: FilePen, folder: FolderCog, note: NotebookPen, mail: Mail, chat: MessageSquare, session: MessageSquare, schedule: CalendarClock,
  wallpaper: ImageIcon, theme: Palette, app: AppWindow, window: PanelsTopLeft, page: MousePointerClick, sign_ins: KeyRound,
}

/** What a run changed, said by Demido under its report (DECISIONS J15): from the tools' own record, whatever the
    answer says, each with Undo where it can be undone. Read again when a change is undone elsewhere. */
function RunMade({ m, changes }: { m: CoreMessage; changes: CoreChange[] }) {
  const [made, setMade] = useState<Made[] | null>(null)
  const undoneElsewhere = changes.filter((c) => c.message_id === m.id && c.undone_at).length
  useEffect(() => { madeBy(m.session_id, m.id).then(setMade, () => setMade(null)) }, [m.session_id, m.id, m.steps?.length, undoneElsewhere])
  if (!made || made.length === 0) return null
  return (
    <section className="chat__made" aria-label="What this run changed">
      <p className="chat__made-title">What this run changed <span className="d-text-tertiary">· said by Demido, from its tools</span></p>
      <ul>
        {made.map((x) => (
          <li key={x.n} className="chat__made-item" data-undone={x.undone ? '' : undefined}>
            <Icon icon={MADE_ICON[x.kind] ?? Info} size="sm" />
            <span className="chat__made-said">{x.said}</span>
            {x.undone
              ? <span className="d-text-tertiary">Undone</span>
              : x.can_undo
                ? <Button size="sm" variant="ghost" onClick={() => void undoMade(m.session_id, m.id, x.n).then((after) => { if (after) setMade(after) })}>Undo</Button>
                : <Tip label={`It cannot be undone: ${x.why_not ?? 'nothing of it is kept'}.`}><span className="d-text-tertiary">Cannot be undone</span></Tip>}
          </li>
        ))}
      </ul>
    </section>
  )
}

/** Where a session was made shorter: what is above is no longer given to the model word for word. */
function Cut({ account }: { account: { content: string; why: string; tokens_before: number } }) {
  return (
    <details className="chat__cut">
      <summary>Made shorter here{account.why === 'auto' ? ` at ${account.tokens_before.toLocaleString()} tokens` : account.why === 'overflow' ? ': the conversation no longer fitted the model' : ''}</summary>
      <p className="d-type-small d-text-secondary" style={{ whiteSpace: 'pre-wrap' }}>{account.content}</p>
    </details>
  )
}

/** A control of the session under the message box: an icon, a short value, and a menu. */
function Chip({ icon, label, title, tone, items, disabled }: { icon: LucideIcon; label: string; title: string; tone?: string; items: MenuEntry[]; disabled?: boolean }) {
  return (
    <Menu side="top" items={items} trigger={
      <button type="button" className="chat__chip" data-tone={tone} aria-label={`${title}: ${label}`} title={title} disabled={disabled}>
        <Icon icon={icon} size="sm" /><span className="chat__chip-label">{label}</span><Icon icon={ChevronDown} size="sm" />
      </button>
    } />
  )
}

/** The folder this session may work in, typed as a path: a folder on the computer the core runs on. */
export function FolderForm({ id, folder, sandbox, onDone }: { id: string; folder: string | null; sandbox?: { kind: string; why_not?: string | null; can_set_up?: boolean } | null; onDone?: () => void }) {
  const [path, setPath] = useState(folder ?? '')
  const shut = Boolean(sandbox && sandbox.kind !== 'none')
  return (
    <form className="chat__where" onSubmit={(e) => { e.preventDefault(); void changeSession(id, { folder: path.trim() }).then(() => onDone?.()) }}>
      <div className="app-row" style={{ gap: 'var(--d-space-6)' }}>
        <input className="d-input d-mono" style={{ flex: 1, minWidth: 0 }} aria-label="The folder, as a full path" placeholder="/home/you/project" value={path} onChange={(e) => setPath(e.target.value)} autoFocus spellCheck={false} />
        <Button variant="primary" size="sm" type="submit" disabled={!path.trim() || path.trim() === folder}>Use</Button>
        {folder && <Button size="sm" type="button" onClick={() => void changeSession(id, { folder: '' }).then(() => onDone?.())}>None</Button>}
      </div>
      <p className="chat__where-facts">
        <span><Icon icon={shut ? ShieldCheck : ShieldOff} size="sm" /> {shut ? `Programs in a sandbox (${sandbox?.kind})` : 'No sandbox: programs ask first'}</span>
        <span><Icon icon={RotateCcw} size="sm" /> Changes can be undone, but not in folders that programs fill again, such as node_modules</span>
      </p>
      {sandbox?.can_set_up && !shut && <SetUpSandbox id={id} />}
    </form>
  )
}

function FolderChip({ id, folder, sandbox, disabled }: { id: string; folder: string | null; sandbox?: { kind: string; why_not?: string | null; can_set_up?: boolean } | null; disabled?: boolean }) {
  const layer = useLayer()
  const [open, setOpen] = useState(false)
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger render={<button type="button" className="chat__chip" data-tone={folder ? 'set' : undefined} disabled={disabled} title="The session's folder" aria-label={`Folder: ${folder ?? 'none'}`} />}>
        <Icon icon={folder ? FolderOpen : Folder} size="sm" /><span className="chat__chip-label">{folder ? folderName(folder) : 'No folder'}</span><Icon icon={ChevronDown} size="sm" />
      </Popover.Trigger>
      <Popover.Portal container={layer}>
        <Popover.Positioner side="top" align="start" sideOffset={8} className="app-layer">
          <Popover.Popup className="d-menu app-pop chat__folder-pop">
            <FolderForm id={id} folder={folder} sandbox={sandbox} onDone={() => setOpen(false)} />
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  )
}

/** How full the session is, as a ring, and the way to make it shorter. */
function Room({ id, context, busy, canShorten }: { id: string; context: ContextUse; busy: boolean; canShorten: boolean }) {
  const shortening = useReal((s) => Boolean(s.shortening[id]))
  const full = Math.min(100, Math.round((context.used / context.limit) * 100))
  const k = (n: number) => (n >= 1000 ? `${(n / 1000).toFixed(1)}k` : String(n))
  if (shortening) return <Tip label="Making it shorter"><span className="chat__ring"><Glyph name="task-running" busy /></span></Tip>
  return (
    <Menu side="top" align="end" items={[
      { kind: 'label', label: `${k(context.used)} of ${k(context.limit)} tokens` },
      { label: 'Make shorter', hint: context.auto ? `by itself at ${k(context.compact_at)}` : undefined, disabled: busy || !canShorten, onSelect: () => void makeShorter(id) },
    ]} trigger={
      <button type="button" className="chat__ring" aria-label={`${full}% full`} title={`${full}% full`} style={{ '--ring': `${full * 3.6}deg` } as React.CSSProperties} data-full={full > 80 ? '' : undefined} />
    } />
  )
}

/** The message box of one session. What is in it (the words, the pictures, "Plan first") is kept under the session's
    name (data/drafts.ts), so it is there again after another session, a failed send or a page read again. */
function Composer({ id, model, answering, tools, program, children }: { id: string; model: string; answering: boolean; tools: boolean; program?: boolean; children: React.ReactNode }) {
  const [{ text, plan, pictures }, setSaid] = useDraft<Said>(placeOf(id), NOTHING)
  const setText = (next: string | ((was: string) => string)) => setSaid((s) => ({ ...s, text: typeof next === 'function' ? next(s.text) : next }))
  const setPictures = (next: (was: CorePicture[]) => CorePicture[]) => setSaid((s) => ({ ...s, pictures: next(s.pictures) }))
  const setPlan = (on: boolean) => setSaid((s) => ({ ...s, plan: on }))
  const input = useRef<HTMLTextAreaElement>(null)
  // Ready to be typed in, unless the person is in another window of the desktop.
  useEffect(() => { if (inFront(input.current)) input.current?.focus() }, [])
  // What the browser's marks put here was added to the words: the box is where the person goes on.
  const inserted = useInserted((s) => s[id])
  useEffect(() => { if (inserted) input.current?.focus() }, [inserted])
  // Dictation (DECISIONS V11): each finished sentence is put at the end of what is in the box; nothing is sent by it.
  const [dictating, setDictating] = useState<'off' | 'starting' | 'listening' | 'hearing' | 'waiting'>('off')
  const dictation = useRef<Dictation | null>(null)
  // The last sentence dictated, when tidying took words out of it (V16): "As said" puts it back word for word.
  const [tidied, setTidied] = useState<Dictated | null>(null)
  const asSaid = () => {
    if (!tidied) return
    setText((t) => { const at = t.lastIndexOf(tidied.text); return at < 0 ? t : t.slice(0, at) + tidied.said + t.slice(at + tidied.text.length) })
    setTidied(null)
  }
  useEffect(() => () => dictation.current?.stop(), [])
  const dictate = () => {
    if (dictation.current) { dictation.current.stop(); dictation.current = null; setDictating('off'); return }
    dictation.current = new Dictation(
      (heard) => {
        setText((t) => (t.trim() ? `${t.trimEnd()} ${heard.text}` : heard.text))
        setTidied(heard.cut.length > 0 ? heard : null)
      },
      (state, why) => {
        if (state === 'closed') { dictation.current = null; setDictating('off'); if (why) toast(`Dictation stopped. ${why}`, undefined, 'task-failed') } else setDictating(state)
      },
      id,
    )
    void dictation.current.start()
  }
  // Pictures for the next message (DECISIONS L27): kept in the core as they are added, sent with the message.
  const [adding, setAdding] = useState(0)
  const picker = useRef<HTMLInputElement>(null)
  const addPictures = async (files: File[]) => {
    for (const file of files.filter((f) => f.type.startsWith('image/'))) {
      setAdding((n) => n + 1)
      try { const kept = await keepPicture(id, file); setPictures((p) => [...p, kept]) } catch (e) { toast(`The picture was not added. ${(e as Error).message}`, undefined, 'task-failed') }
      setAdding((n) => n - 1)
    }
  }
  // What was sent while the model worked, waiting to be said (DECISIONS L25).
  const queued = useReal((s) => s.open[id]?.queued) ?? []
  const send = async () => {
    // As it is this moment, not as it was last drawn: a second press finds an empty box.
    const said = draftOf(placeOf(id), NOTHING)
    const mine = said.text.trim()
    if (!mine || adding) return
    dropDraft(placeOf(id))
    setTidied(null)
    // "Plan first" is for the one message it was pressed for. While the model works, the message waits for its answer.
    const sent = await (answering ? queueMessage : say)(id, mine, said.plan && tools, said.pictures.map((p) => p.id))
    // Back under this session's name, wherever the person is by now, before what they typed since.
    if (!sent) setDraft<Said>(placeOf(id), NOTHING, (now) => ({ text: back(said.text, now.text), plan: said.plan || now.plan, pictures: [...said.pictures, ...now.pictures] }))
  }
  // Taken back, unsent: its words, pictures and "Plan first" go back in the box.
  const takeOut = async (q: string) => {
    const taken = await takeBack(id, q)
    if (!taken) return
    setSaid((s) => ({ text: under(s.text, taken.content), plan: s.plan || taken.plan, pictures: [...s.pictures, ...taken.pictures.filter((x) => !s.pictures.some((y) => y.id === x)).map((x) => ({ id: x, mime: '', size: 0 }))] }))
    input.current?.focus()
  }
  return (
    <div className="chat__input">
      {queued.length > 0 && (
        <ul className="chat__queued" aria-label="Waiting to be sent">
          {queued.map((q) => (
            <li key={q.id} className="chat__queued-item" data-held={q.held || undefined}>
              <span className="chat__queued-text">{q.content}</span>
              <span className="chat__queued-when">
                {q.now ? 'Sending now…' : q.held ? 'Waiting for you' : answering ? 'After this answer' : 'Next'}
                {q.pictures.length > 0 ? ` · ${q.pictures.length === 1 ? '1 picture' : `${q.pictures.length} pictures`}` : ''}
              </span>
              {!q.now && <Tip label={answering ? 'Stop the answer where it is, and send this' : 'Send it'}><Button size="sm" variant="ghost" onClick={() => void sendNow(id, q.id)}>Send now</Button></Tip>}
              {!q.now && <Tip label="Put it back in the box, unsent"><Button size="sm" variant="ghost" onClick={() => void takeOut(q.id)}>Take back</Button></Tip>}
            </li>
          ))}
        </ul>
      )}
      <ServersBar id={id} />
      {pictures.length > 0 && <SightNotice model={model} count={pictures.length} />}
      <form className="d-composer" onSubmit={(e) => { e.preventDefault(); void send() }}
        onDragOver={(e) => { if ([...e.dataTransfer.types].some((t) => t === 'Files' || t === DRAGGED)) e.preventDefault() }}
        onDrop={(e) => {
          // A file of Files (DECISIONS I8): a picture is given with the message; any other goes into the session's
          // folder, and the message names it (not for a program, which keeps its own).
          if ([...e.dataTransfer.types].includes(DRAGGED)) {
            e.preventDefault()
            let what: Dragged
            try { what = JSON.parse(e.dataTransfer.getData(DRAGGED)) as Dragged } catch { return }
            if (what.kind === 'file' && what.shown_as === 'image') {
              void fetch(fileUrl(what.where, what.path)).then((r) => r.blob()).then((b) => addPictures([new File([b], what.name, { type: b.type })]), () => toast(`${what.name} could not be read.`, undefined, 'task-failed'))
              return
            }
            if (program) return
            const session = useReal.getState().list?.find((s) => s.id === id)
            if (!session?.folder) { toast('This session has no folder: give it one in its header, and files dropped here go into it.', undefined, 'task-failed'); return }
            void moveTo(what, id, what.name, true).then(
              (moved) => { setText((t) => `${t.trimEnd()}${t.trim() ? ' ' : ''}${moved.entry.path}`); toast(`${what.name} put in the session's folder.`, undefined, 'task-done') },
              (err: Error) => toast(`${what.name} was not put in the session's folder. ${err.message}`, undefined, 'task-failed'),
            )
            return
          }
          const files = [...e.dataTransfer.files].filter((f) => f.type.startsWith('image/'))
          if (files.length) { e.preventDefault(); void addPictures(files) }
        }}>
        {(pictures.length > 0 || adding > 0) && (
          <div className="chat__pictures" aria-label="Pictures to send">
            {pictures.map((p) => (
              <span key={p.id} className="chat__picture">
                <img src={pictureUrl(id, p.id)} alt="A picture to send" />
                <Tip label="Take it away"><Button variant="ghost" size="sm" iconOnly aria-label="Take the picture away" onClick={() => setPictures((all) => all.filter((x) => x.id !== p.id))}><Icon icon={X} size="sm" /></Button></Tip>
              </span>
            ))}
            {adding > 0 && <span className="chat__picture chat__picture--adding"><Glyph name="task-running" busy /></span>}
          </div>
        )}
        <textarea ref={input} className="d-composer__input" rows={1} placeholder="Ask something" aria-label="Message" value={text} onChange={(e) => setText(e.target.value)}
          onPaste={(e) => { const files = [...e.clipboardData.files].filter((f) => f.type.startsWith('image/')); if (files.length) { if (!e.clipboardData.getData('text/plain').trim()) e.preventDefault(); void addPictures(files) } }}
          onKeyDown={(e) => { if (isSend(e)) { e.preventDefault(); void send() } }} />
        <div className="d-composer__bar">
          {/* A program keeps its own conversation and plans its own way. */}
          {!program && (
            <Tip label={tools ? 'Plan first: the steps, then one at a time' : 'Tools are off'}>
              <Button variant="ghost" size="sm" iconOnly aria-label="Plan first" pressed={plan && tools} disabled={!tools} onClick={() => setPlan(!plan)}><Icon icon={ListChecks} size="sm" /></Button>
            </Tip>
          )}
          {/* Pictures go with the message, to a program too: Claude Code and OpenCode take them (DECISIONS L31). */}
          <Tip label="Add a picture: or paste or drop one here">
            <Button variant="ghost" size="sm" iconOnly aria-label="Add a picture" onClick={() => picker.current?.click()}><Icon icon={ImagePlus} size="sm" /></Button>
          </Tip>
          <input ref={picker} type="file" accept="image/png,image/jpeg,image/webp,image/gif" multiple hidden onChange={(e) => { void addPictures([...(e.target.files ?? [])]); e.target.value = '' }} />
          <span className="d-composer__spacer" />
          {tidied && text.includes(tidied.text) && <Tip label={`Taken out: ${tidied.cut.join(', ')}${tidied.by && tidied.by !== 'words' ? ` (tidied by ${tidied.by})` : ''}. Put the last sentence back as it was said.`}><Button variant="ghost" size="sm" onClick={asSaid}>As said</Button></Tip>}
          {dictating === 'waiting' && <Tip label="Write it down now"><Button variant="ghost" size="sm" onClick={() => dictation.current?.done()}>Done</Button></Tip>}
          <Tip label={dictating === 'off' ? 'Dictate' : 'Stop dictating'}>
            <Button variant="ghost" iconOnly pressed={dictating !== 'off'} aria-label={dictating === 'off' ? 'Dictate' : 'Stop dictating'} onClick={dictate}><Icon icon={dictating === 'off' ? Mic : dictating === 'starting' ? Loader : MicOff} size="sm" /></Button>
          </Tip>
          {answering && text.trim() && <Tip label="Send when this answer ends"><Button variant="ghost" iconOnly aria-label="Send when this answer ends" type="submit" disabled={adding > 0}><Icon icon={ArrowUp} /></Button></Tip>}
          {answering
            ? <Tip label="Stop"><Button variant="primary" iconOnly aria-label="Stop" onClick={() => void stopAnswer(id)}><Icon icon={Square} size="sm" /></Button></Tip>
            : <Tip label="Send"><Button variant="primary" iconOnly aria-label="Send" type="submit" disabled={!text.trim() || adding > 0}><Icon icon={ArrowUp} /></Button></Tip>}
        </div>
      </form>
      <div className="chat__controls">{children}</div>
    </div>
  )
}

/** Above the box, while pictures wait in it for a model that cannot see (DECISIONS L37): what will happen to them. A
    model that sees describes them and the session's model is given its words; the vision part made for the model is
    offered where there is one; with no model here that sees, the one Demido suggests is offered. */
function SightNotice({ model, count }: { model: string; count: number }) {
  const local = useLocal((s) => s.list?.models)
  const providers = useProviders((s) => s.providers)
  const changed = useSight((s) => s.changed)
  const lending = useSight((s) => s.lending[model])
  const downloads = useDownloads((s) => s.list)
  const navigate = useNavigate()
  const sees = seesOf(model, local)
  const [seers, setSeers] = useState<Seers | null>(null)
  const [offer, setOffer] = useState<SightState | null>(null)
  useEffect(() => {
    if (sees !== false) return
    let alive = true
    readSeers(model).then((r) => { if (alive) setSeers(r) }, () => {})
    if (!model.includes('/')) readSight(model).then((r) => { if (alive) setOffer(r) }, () => {})
    return () => { alive = false }
  }, [model, sees, changed, providers])
  if (sees !== false || !seers) return null
  const name = useProviders.getState().providers?.flatMap((p) => p.chosen).find((m) => m.id === model)?.name ?? model
  const seer = seers.chosen ?? seers.seers[0]?.id
  const part = offer?.offer && offer.found?.part
  const getting = seers.offer && downloads.find((d) => d.repo === seers.offer![0] && (d.state === 'waiting' || d.state === 'downloading'))
  const going = lending && (lending.state === 'downloading' || lending.state === 'trying')
  return (
    <div className="chat__sight" role="status">
      <Icon icon={ImageIcon} size="sm" />
      <span className="chat__sight-text">
        {seer
          ? <>{name} cannot see. <strong>{seer}</strong> looks at {count > 1 ? 'the pictures' : 'the picture'} first and writes what it sees, every text in it copied; {name} is given its words.</>
          : getting
            ? <>{name} cannot see. Downloading {seerName(seers.offer![0])} to describe pictures: {getting.total ? `${Math.round((getting.done / getting.total) * 100)}%` : 'starting'}. Until it is here, {name} is only told a picture is there.</>
            : <>{name} cannot see, and no model on this computer does: it is only told a picture is there.{seers.offer ? <> {seerName(seers.offer[0])} ({size(seers.offer[3])}) describes pictures well for models that cannot see.</> : null}</>}
        {going ? <> Its vision part is being {lending.state === 'trying' ? 'tried' : 'downloaded'}.</> : part ? <> Or {name} can see by itself, with the vision part made for {part.base.split('/').pop()} ({size(part.file.size)}).</> : null}
      </span>
      {!going && part && <Button size="sm" variant="ghost" onClick={() => navigate(`/models?model=${encodeURIComponent(model)}`)}>See it…</Button>}
      {!going && part && <Button size="sm" onClick={() => void lendSight(model)}>Lend it</Button>}
      {!seer && !getting && seers.offer && <Button size="sm" onClick={() => void getSeer(seers.offer!)}>Download it</Button>}
    </div>
  )
}

/** The pages shown to the person (show_page) already told of, by event. */
const toldShown = new Set<string>()

/** At the top of a schedule's session: what it does, when it runs next, and a run now. */
function ScheduleStrip({ id }: { id: string }) {
  const key = `schedule-strip/${id}`
  const { data: s, again } = useRead<{ schedule: Schedule; running: boolean }>(key, () => scheduleRuns(id))
  useEffect(() => {
    const offs = ['schedule.started', 'schedule.ran', 'schedule.changed'].map((k) => onCoreEvent(k, (e) => { if (e.subject === id) refresh(key) }))
    return () => offs.forEach((off) => off())
  }, [id, key])
  if (!s) return null
  const { schedule, running } = s
  const next = running ? 'running now' : schedule.state === 'on' && schedule.next_at ? `next ${whenFromNow(schedule.next_at)}` : schedule.state === 'paused' ? 'paused' : 'done'
  return (
    <div className="chat__schedule">
      <Icon icon={CalendarClock} size="sm" />
      <span className="chat__schedule-what">{schedule.watch ? schedule.watch_said : schedule.what}</span>
      <span className="d-text-tertiary">{schedule.when_said} · {next}</span>
      <span className="app-spacer" />
      <Button size="sm" disabled={running} onClick={() => void runSchedule(id).then(() => again())}>{running ? 'Running…' : 'Run now'}</Button>
    </div>
  )
}

/** Scrolls a conversation to what a search found in one of its messages, and marks it: the words themselves where the
    page can mark words, or else the message. Gives back how to take the mark away. */
function showFound(thread: HTMLElement, message: Element, hit: string): () => void {
  // Its own page: a session may be in a window taken out of Demido.
  const doc = message.ownerDocument
  const page = doc.defaultView as (Window & typeof globalThis) | null
  const words = doc.createTreeWalker(message, NodeFilter.SHOW_TEXT)
  let range: Range | null = null
  for (let node = words.nextNode(); hit && node && !range; node = words.nextNode()) {
    const i = (node.textContent ?? '').indexOf(hit)
    // Not in a part folded away, which has no place on the page.
    if (i >= 0 && node.parentElement?.getClientRects().length) { range = doc.createRange(); range.setStart(node, i); range.setEnd(node, i + hit.length) }
  }
  const place = (range ?? message).getBoundingClientRect()
  const view = thread.getBoundingClientRect()
  thread.scrollTo({ top: thread.scrollTop + place.top - view.top - view.height * (range ? 0.35 : 0.1) })
  const marks = range && page && 'highlights' in page.CSS ? page.CSS.highlights : null
  if (marks && range) marks.set('found', new page!.Highlight(range))
  else message.setAttribute('data-found', '')
  const clear = () => { marks?.delete('found'); message.removeAttribute('data-found') }
  const later = setTimeout(clear, 6000)
  return () => { clearTimeout(later); clear() }
}

/** What the model is told, word for word. */
function Told({ detail, onClose }: { detail: NonNullable<ReturnType<typeof useReal.getState>['open'][string]>; onClose: () => void }) {
  const program = byProgram(detail.session.model)
  return (
    <Dialog wide open onOpenChange={(o) => !o && onClose()} title="What the model is told" actions={<Button onClick={onClose}>Close</Button>}>
      <div className="app-stack" style={{ marginBlockStart: 'var(--d-space-12)' }}>
        <p className="d-list__label">{program ? `Added to ${elsewhere(detail.session.model)}'s own instructions` : 'Before the conversation'}</p>
        <pre className="d-code" style={{ whiteSpace: 'pre-wrap' }}><code>{program ? detail.instructions.split('\n\n').slice(1).join('\n\n') : detail.instructions}</code></pre>
        {!program && detail.tools_told && <>
          <p className="d-list__label">Before each answer, to choose a tool</p>
          <pre className="d-code" style={{ whiteSpace: 'pre-wrap' }}><code>{detail.tools_told}</code></pre>
        </>}
      </div>
    </Dialog>
  )
}

const NO_TASKS: CoreTask[] = []
const NO_CHANGES: CoreChange[] = []

function Chat() {
  const { id = '' } = useParams()
  const known = useReal((s) => s.list?.some((x) => x.id === id))
  // Only a session the list knows is asked for: the address may still name one that is gone.
  const detail = useOpenSession(known ? id : null)
  const listed = useReal((s) => s.list !== null)
  const unread = useReal((s) => s.unread[id])
  const models = useLocal((s) => s.list?.models) ?? []
  const providers = useProviders((s) => s.providers)
  const remote = chosenModels(providers)
  const navigate = useNavigate()
  const thread = useRef<HTMLDivElement>(null)
  const stuck = useRef(true)
  const [away, setAway] = useState(false)
  const lastTop = useRef(0)
  // When the person last moved it themselves: the wheel, a finger, a key, or the pointer held on the scroll bar.
  const meant = useRef(0)
  const means = () => { meant.current = Date.now() }
  const onScroll = () => {
    const el = thread.current
    if (!el) return
    const bottom = el.scrollHeight - el.scrollTop - el.clientHeight < 48
    // Let go of the end only when they scroll up. What is there also grows and shrinks by itself (a chart drawn in
    // place of its text), and the browser then moves the page to keep its place.
    if (bottom) stuck.current = true
    else if (el.scrollTop < lastTop.current - 1 && Date.now() - meant.current < 1000) stuck.current = false
    lastTop.current = el.scrollTop
    const left = !bottom && !stuck.current
    if (away !== left) setAway(left)
  }
  const toLatest = () => { const el = thread.current; if (el) { stuck.current = true; el.scrollTo({ top: el.scrollHeight, behavior: 'smooth' }) } }
  const [told, setTold] = useState(false)
  const [sure, setSure] = useState(false)
  const [renamingThis, setRenamingThis] = useState(false)
  const [tagging, setTagging] = useState(false)
  useEffect(() => { const t = detail?.session.title; if (t) document.title = `${t} · Demido Studio` }, [detail?.session.title])
  // What is open beside the conversation, whether it takes the whole view, and the page chosen in the browser.
  const [panel, setPanel] = useState<'browser' | 'files' | null>(null)
  // A panel leaves the way it came: it stays a moment, sliding out, before the conversation takes its place.
  const [shownPanel, panelLeaving] = useLeaving(panel, 180)
  // Escape closes the panel beside the conversation, when nothing else (a menu, a dialog, a field) wants it.
  const whole = useRef<HTMLDivElement>(null)
  useKeysHere(whole, panel !== null, (e) => {
    if (e.key !== 'Escape' || inField(e) || whole.current?.ownerDocument.querySelector('[role="menu"], [role="dialog"], [role="alertdialog"]')) return
    e.preventDefault()
    setPanel(null)
  })
  // The page to go back to when the browser opens on nothing: the one a card was opened from, or the last.
  const [resumeAt, setResumeAt] = useState<string | undefined>(undefined)
  const characters = useCharacters((s) => s.list)
  // The models a plan's tasks may be given to (DECISIONS O18), for the session's own choice of one (O20).
  const [roster, setRoster] = useState<AgentMember[]>([])
  useEffect(() => { agentRoster().then(setRoster, () => {}) }, [])
  useEffect(() => watchCharacters(), [])
  const liveThread = useLiveList()
  const [wide, setWide] = useState(false)
  // An artifact opened from anywhere opens in its session's files.
  const focus = useFilesFocus((s) => s.focus)
  const [artifact, setArtifact] = useState<{ id: string; n: number } | null>(null)
  useEffect(() => {
    if (focus && focus.session === id) { setArtifact({ id: focus.artifact, n: focus.n }); setPanel('files'); useFilesFocus.getState().clear() }
  }, [focus, id])
  useEffect(() => { setTold(false); setSure(false); setPanel(null); setWide(false); setArtifact(null); setResumeAt(undefined) }, [id])
  // A page the model opened for the person (show_page, DECISIONS Z21) is put in front of them, beside the conversation.
  useEffect(() => onCoreEvent('browser.shown', (e) => {
    if (e.subject !== id) return
    setPanel('browser')
    let host = String(e.data.address ?? '')
    try { host = new URL(host).host } catch { /* as written */ }
    // Told once, however many windows show the session.
    if (toldShown.has(e.id)) return
    toldShown.add(e.id)
    toast(`The model opened ${host || 'a page'} for you, in this session's browser.`, undefined, 'task-done')
  }), [id])
  // A page the model met asks the person to sign in (DECISIONS Z19): Demido puts it in front of them, beside the
  // conversation, and says why, whatever the model then writes.
  useEffect(() => onCoreEvent('browser.sign_in_asked', (e) => {
    if (e.subject !== id) return
    setPanel('browser')
    if (toldShown.has(e.id)) return
    toldShown.add(e.id)
    const site = String(e.data.site ?? 'A site')
    const set = String(e.data.set ?? '')
    // With an action it stays longer: a sign-in is the person's to do.
    toast(set === 'Private'
      ? `${site} asks you to sign in. Its page is open beside the conversation: sign in there, for this session only, then tell the model.`
      : `${site} asks you to sign in. Its page is open beside the conversation: sign in there, then tell the model. It is kept in "${set}" for next time.`,
    { label: 'Show it', run: () => setPanel('browser') }, 'task-done')
  }), [id])
  const count = detail?.messages.length ?? 0
  // Followed only while the person is at the bottom: scrolled up to read, they stay where they are, and a pill
  // takes them back down.
  useEffect(() => {
    const el = thread.current
    if (el && stuck.current) el.scrollTop = el.scrollHeight
  }, [count, id])
  // And as what is there grows: the answer being written, a chart drawn or a picture that arrives after its words.
  const here = Boolean(detail)
  useEffect(() => {
    const el = thread.current, inside = el?.firstElementChild
    if (!el || !inside) return
    const seen = new ResizeObserver(() => { if (stuck.current) el.scrollTop = el.scrollHeight })
    seen.observe(inside)
    return () => seen.disconnect()
  }, [id, here])
  useEffect(() => { stuck.current = true; setAway(false); const el = thread.current; if (el) el.scrollTop = el.scrollHeight }, [id])
  // Opened from a search, at a message and what was found in it: brought into view and marked for a moment.
  const asked = useLocation().state as { at?: string; hit?: string; asked?: number } | null
  const loaded = Boolean(detail)
  useEffect(() => {
    const el = thread.current
    const at = asked?.at && el?.querySelector(`[data-message="${CSS.escape(asked.at)}"]`)
    if (!el || !at) return
    stuck.current = false
    setAway(true)
    return showFound(el, at, asked.hit ?? '')
  }, [asked?.at, asked?.asked, asked?.hit, loaded, id])
  const openPage = useCallback((shot: Shot) => { setResumeAt(shot.address || undefined); setPanel('browser') }, [])
  const said = detail?.messages
  const [tasks, changes] = [detail?.tasks, detail?.changes ?? NO_CHANGES]
  // What each message is given, worked out once for a reading, so that a message whose part did not change is left as it is.
  const tasksOf = useMemo(() => Map.groupBy(tasks ?? [], (t) => t.message_id), [tasks])
  const requestOf = useMemo(() => {
    const of = new Map<string, CoreMessage>()
    let last: CoreMessage | undefined
    for (const m of said ?? []) {
      if (m.role === 'user') last = m
      else if (m.role === 'assistant' && last) of.set(m.id, last)
    }
    return of
  }, [said])
  if (listed && !known && !detail) return <Navigate to="/sessions" replace />
  if (!detail) {
    return (
      <section className="chat" aria-label="Conversation">
        {unread && <div className="chat__thread"><div className="chat__col"><Signal level="caution" actions={<Button size="sm" onClick={() => void readSession(id)}>Try again</Button>}>This conversation could not be read. {unread}</Signal></div></div>}
      </section>
    )
  }
  const { session, messages } = detail
  const character = characters?.find((c) => c.id === session.character_id) ?? null
  const answering = messages.some((m) => m.state === 'answering')
  const level: Level = session.permission ?? 'balanced'
  // The account in force, and the last message it stands for.
  const account = detail.summaries.at(-1)
  const covered = account?.upto_seq ?? 0
  const at = elsewhere(session.model)
  // A model that always thinks cannot be told not to: "off" asks for the least.
  const always = remote.find((r) => r.id === session.model)?.always_thinks ?? false
  const program = byProgram(session.model)
  // The accounts at its model's provider: with more than one, the session picks which it goes through.
  const accounts = (at && providers?.find((p) => p.id === session.model.split('/')[0])?.accounts) || []
  const inUse = accounts.find((a) => a.id === session.account) ?? accounts.find((a) => a.is_default)
  const offLabel = program ? 'Default' : always ? 'Least' : 'Off'
  const internet = Boolean(detail.tools_told?.includes('search_web'))
  const shots = shotsOf(messages)
  const toggle = (p: 'browser' | 'files') => { setPanel(panel === p ? null : p); setWide(false) }

  const modelState = (m: string) => models.find((x) => x.id === m)?.state
  const modelItems: MenuEntry[] = [
    ...(models.length ? [{ kind: 'label' as const, label: 'On this computer' }] : []),
    ...models.map((m) => ({ label: m.id, lead: <Glyph name={m.state === 'loaded' ? 'model-loaded' : m.state === 'loading' ? 'model-loading' : 'model-unloaded'} busy={m.state === 'loading'} tone={m.state === 'loaded' ? 'live' as const : undefined} />, checked: m.id === session.model, onSelect: () => void changeSession(id, { model: m.id }) })),
    ...(remote.length ? [{ kind: 'label' as const, label: 'Elsewhere' }] : []),
    ...remote.map((r) => ({ label: r.name, hint: `${elsewhere(r.id)}${r.free ? ' · free' : ''}`, checked: r.id === session.model, onSelect: () => void changeSession(id, { model: r.id }) })),
    ...(accounts.length > 1 ? [{ kind: 'sep' as const }, { kind: 'label' as const, label: 'Account' }, ...accounts.map((a) => ({ label: a.label, hint: a.is_default ? 'default' : undefined, checked: a.id === inUse?.id, onSelect: () => void changeSession(id, { account: a.id }) }))] : []),
  ]
  const modelLabel = remote.find((r) => r.id === session.model)?.name ?? session.model
  const thinking = detail.thinking_choices ?? []
  const thinkLabel = session.thinking === 'off' ? offLabel : session.thinking === 'on' ? 'On' : session.thinking

  return (
    <div className="sess" ref={whole} data-panel={shownPanel ?? undefined} data-wide={shownPanel && wide ? '' : undefined}>
      <section className="chat" aria-label="Conversation">
        <header className="chat__head">
          <h1 className="chat__title" onDoubleClick={() => setRenamingThis(true)} title="Double-click to rename">{session.title}</h1>
          {character && <Tip label={character.about || 'The character this session is'}><span className="d-badge d-badge--outline">{character.picture ? <span className="d-avatar d-avatar--sm" style={{ '--_s': '1rem' } as React.CSSProperties}><img src={pictureOf(character) ?? ''} alt="" /></span> : <Icon icon={UserRound} size="sm" />} {character.name}</span></Tip>}
          {!session.schedule_id && (session.tags?.length ?? 0) > 0 && <Tip label="Tags"><button type="button" className="sess__tags chat__tags" aria-label={`Tags: ${session.tags!.join(', ')}. Change them`} onClick={() => setTagging(true)}>{session.tags!.slice(0, 3).map((t) => <span key={t} className="d-badge d-badge--outline">{t}</span>)}</button></Tip>}
          {session.schedule_id && <Tip label="A schedule's session: it runs on its own, with every tool, and asks nothing."><span className="d-badge d-badge--outline"><Icon icon={CalendarClock} size="sm" /> Runs on its own</span></Tip>}
          <span className="app-spacer" />
          {!session.schedule_id && <Tip label="Voice mode, in this session"><Button variant="ghost" size="sm" iconOnly aria-label="Voice mode" onClick={() => navigate(`/voice/talk?session=${encodeURIComponent(session.id)}`)}><Icon icon={AudioLines} size="sm" /></Button></Tip>}
          <Tip label="Browser"><Button variant="ghost" size="sm" iconOnly aria-label="Browser" pressed={panel === 'browser'} onClick={() => toggle('browser')}><Icon icon={Globe} size="sm" />{shots.length > 0 && <span className="chat__dot" />}</Button></Tip>
          <Tip label={session.folder ? folderName(session.folder) : 'Files'}><Button variant="ghost" size="sm" iconOnly aria-label="Files" pressed={panel === 'files'} onClick={() => toggle('files')}><Icon icon={session.folder ? FolderOpen : Folder} size="sm" /></Button></Tip>
          <Menu align="end" trigger={<Button variant="ghost" size="sm" iconOnly aria-label="More"><Icon icon={MoreHorizontal} size="sm" /></Button>} items={[
            { label: 'Rename…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => setRenamingThis(true) },
            { label: 'Tags…', lead: <Icon icon={Tags} size="sm" />, onSelect: () => setTagging(true) },
            ...(messages.length >= 2 && !session.schedule_id ? [{ label: 'Let a model name it', lead: <Icon icon={Sparkles} size="sm" />, disabled: answering, onSelect: () => void nameSession(session.id) }] : []),
            { label: 'What the model is told', lead: <Icon icon={Brain} size="sm" />, onSelect: () => setTold(true) },
            { kind: 'sep' },
            { label: 'Delete the session', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setSure(true) },
          ]} />
        </header>
        <div className="chat__thread" ref={thread} onScroll={onScroll} onWheel={means} onTouchMove={means} onKeyDown={means} onPointerDown={() => { meant.current = Infinity }} onPointerUp={means} onPointerCancel={means}>
          <div className="chat__col" ref={liveThread}>
            {session.schedule_id && <ScheduleStrip id={session.schedule_id} />}
            {!messages.length && (
              <div className="chat__welcome">
                <span dangerouslySetInnerHTML={{ __html: logo }} />
                <h2 className="d-type-title-2">What do you want to know?</h2>
                <div className="chat__facts">
                  <Tip label={at ? `Runs at ${at}: what you write is sent there` : 'Runs on this computer'}><span className="chat__fact"><Glyph name={modelState(session.model) === 'loaded' ? 'model-loaded' : 'model-unloaded'} tone={modelState(session.model) === 'loaded' ? 'live' : undefined} /> {modelLabel}{at ? ` · ${at}` : ''}</span></Tip>
                  <span className="chat__fact" data-off={session.folder ? undefined : ''}><Icon icon={session.folder ? FolderOpen : Folder} size="sm" /> {session.folder ? folderName(session.folder) : 'No folder'}</span>
                  {!program && <span className="chat__fact" data-off={internet ? undefined : ''}><Icon icon={internet ? Wifi : WifiOff} size="sm" /> {internet ? 'Internet' : 'No internet'}</span>}
                  {session.folder && <span className="chat__fact" data-off={detail.sandbox && detail.sandbox.kind !== 'none' ? undefined : ''}><Icon icon={detail.sandbox && detail.sandbox.kind !== 'none' ? ShieldCheck : ShieldOff} size="sm" /> {detail.sandbox && detail.sandbox.kind !== 'none' ? 'Sandbox' : 'No sandbox'}</span>}
                  {!program && !detail.tools_told && <span className="chat__fact" data-off=""><Icon icon={ListChecks} size="sm" /> Tools off</span>}
                </div>
              </div>
            )}
            {messages.map((m, i) => (
              <div key={m.id} data-message={m.id} className="chat__blocks" style={m.seq <= covered ? { opacity: 0.55 } : undefined}>
                {account && m.seq === covered + 1 && <Cut account={account} />}
                <MessageView m={m} tasks={tasksOf.get(m.id) ?? NO_TASKS} changes={changes}
                  asking={detail.asking && detail.asking.message_id === m.id ? detail.asking : null} proposal={detail.plan && detail.plan.message_id === m.id ? detail.plan : null} folder={Boolean(session.folder)} answering={answering}
                  after={messages.length - i - 1} request={requestOf.get(m.id)} onPage={openPage} run={Boolean(session.schedule_id)} />
              </div>
            ))}
            {account && covered >= (messages.at(-1)?.seq ?? 0) && <Cut account={account} />}
            {unread && <Signal level="caution" actions={<Button size="sm" onClick={() => void readSession(id)}>Try again</Button>}>This may not be the newest of this conversation. {unread}</Signal>}
            <div className="chat__latest" data-shown={away ? '' : undefined}>
              <button type="button" className="chat__latest-pill" tabIndex={away ? 0 : -1} aria-hidden={away ? undefined : true} onClick={toLatest}><Icon icon={ArrowDown} size="sm" />Latest</button>
            </div>
          </div>
        </div>
        <Composer key={id} id={id} model={session.model} answering={answering} tools={Boolean(detail.tools_told)} program={program}>
          <FolderChip id={id} folder={session.folder ?? null} sandbox={detail.sandbox} disabled={answering} />
          <Chip icon={at ? Globe : Brain} title="Model" label={modelLabel} items={modelItems} tone={modelState(session.model) === 'loaded' ? 'live' : undefined} />
          {!session.schedule_id && <Chip icon={UserRound} title="Character" label={character?.name ?? 'No character'} tone={character ? 'set' : undefined} items={[
            { label: 'None', checked: !character, onSelect: () => void changeSession(id, { character: '' }) },
            ...(characters ?? []).map((c) => ({ label: c.name, hint: c.about ? c.about.slice(0, 40) : undefined, checked: c.id === character?.id, onSelect: () => void changeSession(id, { character: c.id }) })),
            { kind: 'sep' as const },
            { label: characters?.length ? 'Characters…' : 'Make a character…', lead: <Icon icon={UserRound} size="sm" />, onSelect: () => navigate('/characters') },
          ]} />}
          {!session.schedule_id && !program && roster.length > 1 && <Chip icon={Network} title="Agents: the model for this session's tasks done apart" label={session.agent_model ? `Agents: ${session.agent_model}` : 'Agents'} tone={session.agent_model ? 'set' : undefined} items={[
            { kind: 'label' as const, label: 'Tasks done apart' },
            { label: 'Chosen for each task', checked: !session.agent_model, onSelect: () => void changeSession(id, { agent_model: '' }) },
            ...roster.map((m) => ({ label: m.id, hint: m.label.split('.')[0], checked: m.id === session.agent_model, onSelect: () => void changeSession(id, { agent_model: m.id }) })),
            { kind: 'sep' as const },
            { label: 'Agents in Settings…', onSelect: () => showSettings(navigate, 'agents') },
          ]} />}
          {thinking.length > 0 && <Chip icon={Brain} title={always ? 'Thinking (it always thinks)' : 'Thinking'} label={`Think: ${thinkLabel}`} tone={session.thinking !== 'off' ? 'set' : undefined}
            items={[{ label: offLabel, checked: session.thinking === 'off', onSelect: () => void changeSession(id, { thinking: 'off' }) }, ...thinking.map((c) => ({ label: c === 'on' ? 'On' : c, checked: session.thinking === c, onSelect: () => void changeSession(id, { thinking: c }) }))]} />}
          {!session.schedule_id && <Chip icon={LEVELS[level].icon} title={LEVELS[level].text} label={LEVELS[level].label} tone={`level-${level}`}
            items={(Object.keys(LEVELS) as Level[]).map((l) => ({ label: LEVELS[l].label, hint: LEVELS[l].hint, lead: <Icon icon={LEVELS[l].icon} size="sm" />, checked: l === level, onSelect: () => void changeSession(id, { permission: l }) }))} />}
          <span className="app-spacer" />
          {!program && <Room id={id} context={detail.context} busy={answering} canShorten={messages.filter((m) => m.seq > covered).length >= 4} />}
        </Composer>
      </section>
      {shownPanel === 'browser' && <LiveBrowser leaving={panelLeaving} resume={resumeAt ?? shots.at(-1)?.address} session={id} wide={wide} onWide={() => setWide(!wide)} onClose={() => setPanel(null)} />}
      {shownPanel === 'files' && <FolderPanel leaving={panelLeaving} session={id} folder={session.folder ?? null} focus={artifact} wide={wide} onWide={() => setWide(!wide)} onClose={() => setPanel(null)}
        empty={<><p>No folder.</p><FolderForm id={id} folder={null} sandbox={detail.sandbox} /></>} />}
      {told && <Told detail={detail} onClose={() => setTold(false)} />}
      {tagging && <TagsDialog session={session} onClose={() => setTagging(false)} />}
      {renamingThis && <RenameSession id={id} title={session.title} onClose={() => setRenamingThis(false)} />}
      {sure && <Dialog open onOpenChange={(o) => !o && setSure(false)} title="Delete this session?" text="Everything said in it goes. Files in its folder stay."
        actions={<><Button onClick={() => setSure(false)}>Keep</Button><Button variant="danger" onClick={async () => { setSure(false); await deleteSession(id); navigate('/sessions') }}>Delete</Button></>} />}
    </div>
  )
}

function NoSession() {
  const list = useReal((s) => s.list)
  const navigate = useNavigate()
  const { plan, error, again } = useSetupPlan()
  const elsewhere = chosenModels(useProviders((s) => s.providers)).length > 0
  if (list?.length) return <Navigate to={`/sessions/${list[0].id}`} replace />
  // Until the plan is read (it asks Hugging Face for the first model's sizes), a quiet line, not "No session yet"
  // for a second before Getting started. If it cannot be read, the usual empty screen.
  if (!plan && !error && !elsewhere) {
    return (
      <section className="chat" aria-label="Getting started">
        <div className="chat__thread"><div className="chat__col"><div className="start"><p className="start__looking">Looking at this computer…</p></div></div></div>
      </section>
    )
  }
  // A first run: nothing can answer yet, so what is missing comes first (F31). A model elsewhere answers too.
  if (plan && !plan.ready && !elsewhere) {
    return (
      <section className="chat" aria-label="Getting started">
        <div className="chat__thread"><div className="chat__col"><GettingStarted plan={plan} again={again} /></div></div>
      </section>
    )
  }
  return (
    <section className="chat" aria-label="Conversation">
      <div className="chat__thread"><div className="chat__col">
        <div className="chat__welcome">
          <span dangerouslySetInnerHTML={{ __html: logo }} />
          <h2 className="d-type-title-2">No session yet</h2>
          <div className="chat__ideas"><Button variant="primary" disabled={!list} onClick={async () => { const id = await newSession(firstModel()); if (id) navigate(`/sessions/${id}`) }}><Icon icon={Plus} size="sm" />New session</Button></div>
        </div>
      </div></div>
    </section>
  )
}

export function Sessions() {
  return (
    <div className="app-split">
      <Routes>
        <Route path="*" element={<List />} />
      </Routes>
      <Routes>
        <Route path=":id" element={<Chat />} />
        <Route path="*" element={<NoSession />} />
      </Routes>
    </div>
  )
}

export const feature: Feature = { id: 'sessions', title: 'Sessions', icon: MessageSquare, group: 'work', order: 0, path: 'sessions', Page: Sessions }
