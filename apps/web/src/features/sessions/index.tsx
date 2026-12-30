/* Sessions: conversations with a model on this computer, or one chosen elsewhere, kept and run by the core.

   The conversation leads. What the session works with sits where it is used: the model, its thinking, the
   permission level and the folder under the message box; the browser and the folder open beside the
   conversation (panels.tsx), from the header and from the card of each page the model opened. Each message has
   its own actions under it: copy, and for the person's own, edit and send again. */
import { memo, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react'
import { Prose } from '@/ui/prose'
import { Tags, ScrollText, AppWindow, FilePen, FolderCog, Image as ImageIcon, ImageOff, KeyRound, Mail, MousePointerClick, NotebookPen, Palette, PanelsTopLeft, Pin, PinOff, ArrowDown, CalendarClock, MessageSquare, ChevronDown, Copy, FilePlus, Folder, FolderOpen, Globe, Info, ListChecks, Loader, Pencil, Plus, RotateCcw, ShieldCheck, ShieldOff, Square, Trash2, Volume2, Wifi, WifiOff, type LucideIcon, Sparkles } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { ReadAloud, getReadyToRead } from '@/data/voice'
import { Navigate, useLocation, useNavigate, useParams } from 'react-router'
import { useLocal } from '@/data/local-models'
import { holdsUp, phaseSaid } from '@/data/phase'
import { dollars, modelName, useChosenModels } from '@/data/providers'
import { changeSession, answerNow, answerPermission, madeBy, undoMade, type Made, nameSession, pinMessage, taskAgain, useOpenSession, answerPlan, pictureUrl, changeDiff, deleteSession, newSession, readSession, sayAgain, undoChange, useReal, type CoreChange, type CoreMessage, type CoreStep, type CoreTask, type PermissionRequest, type PlanProposal, agentRoster, type AgentMember } from '@/data/real-sessions'
import { Button, Dialog, Glyph, Icon, Signal, StepRow, Tip, type MenuEntry, useLeaving, useLiveList, ContextMenu, selectedWithin } from '@/ui'
import { count, plural, shortSize } from '@/ui/format'
import { Face } from '@/ui/list'
import { FrameContext, Main, Screen } from '@/ui/screen'
import { inField, isSend, useKeysHere } from '@/ui/keys'
import { asAFile, keepAsFile, openArtifact, useFilesFocus } from '@/data/artifacts'
import { onCoreEvent } from '@/data/core'
import { dropDraft, useDraft } from '@/data/drafts'
import { refresh, useRead } from '@/data/read'
import { useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { runSchedule, scheduleRuns, whenFromNow, type Schedule } from '@/data/schedules'
import { BrowserCard, FolderPanel, shotsOf, type Shot } from './panels'
import { List, RenameSession, TagsDialog, copy } from './list'
import { Composer, FolderForm } from './composer'
import { byProgram, elsewhere, goesTo, useElsewhere } from './controls'
import { SessionDetails } from './details'
import { parted } from '@/data/own-words'
import { flat, shownPath, stepsSaid, told } from './said'
import { LiveBrowser } from './live-browser'
import { firstModel } from '@/data/model-choices'
import { GettingStarted, useSetupPlan } from './start'
import { pictureOf, useCharacters, watchCharacters } from '@/data/characters'
import logo from '@brand/logo/demido-symbol-small.svg?raw'
import { AuditShown, type Audit } from '@/desktop/audit'
import { useShow } from '@/desktop/views'
import { iconOf, useApps, watchApps } from '@/data/apps'
import { useOpenApp } from '@/features/apps/open'
import { Begin } from '@/features/characters/begin'


const folderName = (folder: string) => folder.split(/[\\/]/).filter(Boolean).at(-1) ?? folder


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

/** The app a step made or changed, by the name it has. */
const appOf = (step: CoreStep) => { const name = step.tool.endsWith('make_app') || step.tool.endsWith('change_app') ? step.args?.app_name ?? step.args?.name ?? step.args?.app : null; return typeof name === 'string' && step.state === 'done' ? name : null }

/** Opens the app a step made, where it is still there: the newest of that name. */
function OpenApp({ name }: { name: string }) {
  useEffect(() => watchApps(), [])
  const app = useApps((s) => s.list)?.filter((a) => a.name === name || a.own_name === name || a.id === name).sort((a, b) => b.added_at - a.added_at)[0]
  const { open } = useOpenApp()
  return app ? <Button variant="ghost" size="sm" aria-label={`Open ${app.name}`} onClick={() => open(app)}>Open</Button> : null
}

/** One use of a tool: what was asked for and what came back. Opened, it shows the request as the model made it.
    A use that changed a file can be undone from here, and shows what it changed. */
/** What a finished step gave, at a glance: a page's site, a short answer as it is, or how long a long one is. The
    whole of it is one press away, under the step. */
function glance(step: CoreStep): string {
  if (step.page?.address) { try { return new URL(step.page.address).host } catch { return '' } }
  const said = (step.result ?? '').trim()
  // What a file that was given, or an app that was made, is called is said already, and it opens beside.
  if (!said || step.artifact || appOf(step)) return ''
  // "Changed recipes/cake.md." after "Changed recipes/cake.md" says nothing.
  const { words, about } = told(step)
  if (about && said.replace(/\.$/, '') === `${words} ${about}`) return ''
  if (!said.includes('\n') && said.length <= 48) return said
  const lines = said.split('\n').length
  return lines > 1 ? `${count(lines)} lines` : flat(said, 40)
}

/** The steps of an answer. A long run of them is one line that opens: what was done, how many, how long. What changed a file
    or gave one stays in view, with its Undo; while the answer is being written so do the last few. */
function Steps({ steps, m, changes, writing }: { steps: CoreStep[]; m: CoreMessage; changes: CoreChange[]; writing: boolean }) {
  const [open, setOpen] = useState(false)
  const all = steps.map((step, i) => ({ step, i }))
  const row = ({ step, i }: { step: CoreStep; i: number }) => <ToolUse key={i} step={step} at={`${m.id}-${i}`} onUndo={() => void undoMade(m.session_id, m.id, i)} change={changes.find((c) => c.id === step.change)} session={m.session_id} program={byProgram(m.model)} />
  const stays = ({ step, i }: { step: CoreStep; i: number }) => Boolean(step.change || step.artifact || step.undo) || step.state === 'running' || step.state === 'waiting' || (writing && i >= steps.length - 3)
  const folded = all.filter((s) => !stays(s))
  if (folded.length < 3) return all.map(row)
  const took = folded.reduce((ms, { step }) => ms + (step.took_ms || 0), 0) / 1000
  const failed = folded.filter(({ step }) => step.state === 'failed' || step.state === 'refused').length
  return (
    <>
      <details className="d-step chat__steps" data-state="done" open={open} onToggle={(e) => { if (e.target === e.currentTarget) setOpen(e.currentTarget.open) }}>
        <summary>
          <span className="d-glyph" role="img" aria-label="Done" />
          <span className="d-step__what">{stepsSaid(folded.map((s) => s.step))}</span>
          <span className="d-step__meta">{plural(folded.length, 'step')}{took >= 1 ? ` · ${took < 90 ? `${Math.round(took)} s` : `${Math.round(took / 60)} min`}` : ''}{failed ? ` · ${failed} failed` : ''}</span>
        </summary>
        {open && <div className="chat__steps-in">{folded.map(row)}</div>}
      </details>
      {all.filter(stays).map(row)}
    </>
  )
}

/** What undoing a step does, that changed something outside the folder. */
function undoing({ undo }: CoreStep): string {
  if (undo?.app) return undo.made ? 'Takes the app away again.' : 'Goes back to the version before.'
  if (undo?.schedule) return 'Deletes the schedule.'
  if (undo?.desk) return 'Puts your windows back as they were.'
  return 'Puts it back as it was.'
}

/** `onUndo`: undoes what it did outside the folder; a task's own steps have none. */
function ToolUse({ step, at, change, session, program, onUndo }: { step: CoreStep; at: string; onUndo?: () => void; change?: CoreChange; session: string; program?: boolean }) {
  const { words, about } = told(step)
  const denied = step.state === 'refused' && step.result === 'the person said no'
  const refused = step.state === 'refused' && !denied
  return (
    <div className="chat__use">
      <div className="chat__step">
        <StepRow step={{
          id: at,
          state: step.state === 'running' ? 'running' : step.state === 'waiting' ? 'needs-input' : step.state === 'done' ? 'done' : 'failed',
          what: refused ? (program ? `Not allowed: ${words}` : `Asked for ${step.tool} in a way that cannot be used`) : denied ? `You said no to ${words}` : words,
          code: refused && !program ? undefined : flat(about, 80) || undefined,
          meta: step.state === 'done' ? glance(step) : step.state === 'running' ? '' : step.state === 'waiting' ? 'waiting for you' : step.state === 'refused' ? 'not run' : glance(step) || 'failed',
          request: JSON.stringify({ tool: step.tool, args: step.args }, null, 1),
          output: step.state === 'running' || step.state === 'waiting' ? undefined : step.result,
        }} />
        {step.artifact && step.state === 'done' && <Button variant="ghost" size="sm" onClick={() => { if (step.artifact) openArtifact(session, step.artifact.id, step.artifact.n) }}>Open</Button>}
        {appOf(step) && <OpenApp name={appOf(step)!} />}
        {step.tool === 'make_schedule' && step.state === 'done' && <Button variant="ghost" size="sm" onClick={() => { window.location.hash = '#/schedules' }}>Schedules</Button>}
        {step.output && <Tip label="Everything it printed"><a className="d-button d-button--ghost d-button--sm" href={`/api/v1/sessions/${session}/outputs/${step.output}`} target="_blank" rel="noopener">Output</a></Tip>}
        {step.model_chose === 'go' && <Tip label="At Smart the model chose not to ask you, both ways round."><span className="d-type-caption d-text-tertiary">model's call</span></Tip>}
        {change && (change.undone_at
          ? <span className="d-type-caption d-text-tertiary">Undone</span>
          : <Tip label={change.whole_folder ? 'Puts the whole folder back as it was before this command ran.' : change.created ? `Removes ${shownPath(change.path)}: this created it.` : `Puts ${shownPath(change.path)} back as it was.`}><Button variant="ghost" size="sm" onClick={() => void undoChange(change.session_id, change.id)}>Undo</Button></Tip>)}
        {!change && step.undo && onUndo && step.state === 'done' && (step.undone_at
          ? <span className="d-type-caption d-text-tertiary">Undone</span>
          : <Tip label={undoing(step)}><Button variant="ghost" size="sm" onClick={onUndo}>Undo</Button></Tip>)}
      </div>
      {change?.diff_stat && <ChangeShown change={change} />}
    </div>
  )
}

/** What the person is shown of an app a model would make or change: what it would be granted, its page, the review. */
function AppAsked({ args }: { args: Record<string, unknown> }) {
  const asks = Array.isArray(args.needs_said) ? (args.needs_said as string[]) : []
  const Own = iconOf(String(args.icon ?? ''))
  return (
    <div className="apps__asked">
      <div className="apps__who"><span className="apps__icon"><Own /></span><strong>{String(args.app_name ?? args.name ?? 'An app')}</strong></div>
      {asks.length ? <><p className="d-permission__why">Saying yes lets it:</p><ul className="apps__needs">{asks.map((a) => <li key={a}>{a}</li>)}</ul></> : <p className="d-permission__why">It asks for nothing more of Demido's.</p>}
      {typeof args.page === 'string' && <details className="d-disclosure"><summary>Its page ({shortSize(args.page.length)})</summary><div className="d-disclosure__body"><pre className="d-code apps__page"><code>{args.page}</code></pre></div></details>}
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
    case 'outside': return 'Has a server on the internet do something'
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
    reading.current = new ReadAloud({ message: m.id }, voice, (s, why) => {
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
          <form onSubmit={(e) => { e.preventDefault(); void keep() }}>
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
    <Dialog open onOpenChange={(o) => !o && onNo()} title="Send it again from here?" text={`${count === 1 ? 'The message after it goes' : `The ${count} messages after it go`}. Files the model changed stay as they are.`}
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

/** A picture that was given. One that cannot be shown says so. */
function SentPicture({ src }: { src: string }) {
  const [broken, setBroken] = useState(false)
  if (broken) return <span className="chat__picture" data-broken=""><Icon icon={ImageOff} /><span className="d-type-caption">Cannot be shown</span></span>
  return <a className="chat__picture" href={src} target="_blank" rel="noreferrer"><img src={src} alt="A picture you gave" loading="lazy" onError={() => setBroken(true)} /></a>
}

function Mine({ m, answering, after }: { m: CoreMessage; answering: boolean; after: number }) {
  const [editing, setEditing] = useState(false)
  // What was changed in it and not sent is kept, as what is typed in the box is.
  const place = `edit/${m.session_id}/${m.id}`
  // What Demido put round the words (which file they are about, what was pointed at) is not the person's: said apart.
  const { before, own, after: added } = useMemo(() => parted(m.content), [m.content])
  const [text, setText] = useDraft(place, own)
  const [asking, setAsking] = useState<string | null | undefined>(undefined)
  const mine = useRef<HTMLElement>(null)
  // Said again with its text (null: as it was), once the person agreed when later messages go with it.
  const go = (content: string | null) => {
    if (after > 1 && asking === undefined) return setAsking(content)
    setAsking(undefined)
    setEditing(false)
    void sayAgain(m.session_id, m.id, content === null ? undefined : before + content + added).then((sent) => {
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
      { label: 'Copy', lead: <Icon icon={Copy} size="sm" />, onSelect: () => copy(selectedWithin(mine.current) || own) },
      { label: m.pinned ? 'Let go' : 'Pin: kept word for word', lead: <Icon icon={m.pinned ? PinOff : Pin} size="sm" />, onSelect: () => void pinMessage(m.session_id, m.id, !m.pinned) },
      { label: 'Edit', lead: <Icon icon={Pencil} size="sm" />, disabled: answering, onSelect: () => setEditing(true) },
      { label: 'Send again', lead: <Icon icon={RotateCcw} size="sm" />, disabled: answering, onSelect: () => go(null) },
    ]}>
    <article className="d-message" data-from="user" data-pinned={m.pinned ? '' : undefined} ref={mine}>
      {m.pictures && m.pictures.length > 0 && (
        <div className="chat__pictures chat__pictures--sent">
          {m.pictures.map((p) => <SentPicture key={p.id} src={pictureUrl(m.session_id, p.id)} />)}
        </div>
      )}
      <Described m={m} />
      <Added words={[before, added]} />
      <div className="d-message__body" dir="auto">{own}</div>
      <div className="d-message__actions">
        <Tip label="Copy"><Button variant="ghost" size="sm" iconOnly aria-label="Copy" onClick={() => copy(own)}><Icon icon={Copy} size="sm" /></Button></Tip>
        <PinButton m={m} />
        <Tip label="Edit"><Button variant="ghost" size="sm" iconOnly aria-label="Edit" disabled={answering} onClick={() => setEditing(true)}><Icon icon={Pencil} size="sm" /></Button></Tip>
        <Tip label="Send again"><Button variant="ghost" size="sm" iconOnly aria-label="Send again" disabled={answering} onClick={() => go(null)}><Icon icon={RotateCcw} size="sm" /></Button></Tip>
      </div>
      {asking !== undefined && <AgainConfirm count={after} onYes={() => go(asking)} onNo={() => setAsking(undefined)} />}
    </article>
    </ContextMenu>
  )
}

/** Above a message, what Demido told the model with the person's words: it can always be read, and is not in the way. */
function Added({ words }: { words: string[] }) {
  const [open, setOpen] = useState(false)
  const said = words.map((w) => w.trim().replace(/^\((?:Demido's note: )?|\)$/g, '')).filter(Boolean)
  if (!said.length) return null
  return (
    <div className="chat__described">
      <button type="button" className="d-type-caption d-text-secondary chat__described-toggle" aria-expanded={open} onClick={() => setOpen(!open)}>
        What Demido added for the model<span className="chat__described-chevron" data-open={open ? '' : undefined}><Icon icon={ChevronDown} size="sm" /></span>
      </button>
      {open && <div className="app-stack chat__described-text">{said.map((s) => <p key={s} className="d-type-caption chat__added" dir="auto">{s}</p>)}</div>}
    </div>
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
  const at = useElsewhere(m.model)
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
        <Steps steps={steps} m={m} changes={changes} writing={writing} />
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
          {t && (t.written > 0 || (t.cost_usd ?? 0) > 0) && (
            <Tip label={<>{m.model}<br />{t.written} tokens written{t.per_second > 0 ? `, ${Math.round(t.per_second)} a second` : ''}<br />Prompt: {t.read} read, {t.reused} reused{t.cost_usd !== undefined ? <><br />{dollars(t.cost_usd)}{byProgram(m.model) ? ` by ${at}'s own count` : t.cost_exact ? '' : ' (estimated)'}</> : null}</>}>
              <span className="chat__meta">{[t.per_second > 0 ? `${Math.round(t.per_second)} t/s` : t.written > 0 ? `${t.written} t` : null, t.cost_usd !== undefined ? dollars(t.cost_usd) : null].filter(Boolean).join(' · ')}</span>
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
  wallpaper: ImageIcon, theme: Palette, app: AppWindow, window: PanelsTopLeft, desktop: PanelsTopLeft, page: MousePointerClick, sign_ins: KeyRound,
}

/** What a run changed, said by Demido under its report (DECISIONS J15): from the tools' own record, whatever the
    answer says, each with Undo where it can be undone. Read again when a change is undone elsewhere. */
function RunMade({ m, changes }: { m: CoreMessage; changes: CoreChange[] }) {
  const [made, setMade] = useState<Made[] | null>(null)
  const undoneElsewhere = changes.filter((c) => c.message_id === m.id && c.undone_at).length + (m.steps?.filter((s) => s.undone_at).length ?? 0)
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
      <summary>Made shorter here{account.why === 'auto' ? ` at ${count(account.tokens_before)} tokens` : account.why === 'overflow' ? ': the conversation no longer fitted the model' : ''}</summary>
      <p className="d-type-small d-text-secondary" style={{ whiteSpace: 'pre-wrap' }}>{account.content}</p>
    </details>
  )
}

/** The pages shown to the person (show_page) already told of, by event. */
const toldShown = new Set<string>()

/** At the top of a schedule's session: what it does, when it runs next, and a run now. */
function ScheduleStrip({ id }: { id: string }) {
  const key = `schedule-strip/${id}`
  const { data: s, again } = useRead<{ schedule: Schedule; running: boolean }>(key, () => scheduleRuns(id))
  useEffect(() => {
    const offs = ['schedule.started', 'schedule.ran', 'schedule.waiting', 'schedule.changed', 'schedule.skipped', 'schedule.unskipped'].map((k) => onCoreEvent(k, (e) => { if (e.subject === id) refresh(key) }))
    return () => offs.forEach((off) => off())
  }, [id, key])
  if (!s) return null
  const { schedule, running } = s
  const next = running ? 'running now' : schedule.state === 'on' && schedule.waits_since ? `waiting. ${schedule.waits_for ?? ''}` : schedule.state === 'on' && schedule.next_at ? `next ${whenFromNow(schedule.next_at)}` : schedule.state === 'paused' ? 'paused' : 'done'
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

/** What the model is told, word for word, in a window of its own: to read beside the conversation. */
function Told({ detail, onClose }: { detail: NonNullable<ReturnType<typeof useReal.getState>['open'][string]>; onClose: () => void }) {
  const program = byProgram(detail.session.model)
  const show = useShow()
  const body = (
    <div className="look-file" tabIndex={0} role="document" aria-label="What the model is told">
      <div className="d-field"><p className="d-field__label">{program ? `Added to ${elsewhere(detail.session.model)}'s own instructions` : 'Before the conversation'}</p><pre className="d-code" style={{ whiteSpace: 'pre-wrap' }}><code>{program ? detail.instructions.split('\n\n').slice(1).join('\n\n') : detail.instructions}</code></pre></div>
      {!program && detail.tools_told && <div className="d-field"><p className="d-field__label">Before each answer, to choose a tool</p><pre className="d-code" style={{ whiteSpace: 'pre-wrap' }}><code>{detail.tools_told}</code></pre></div>}
    </div>
  )
  useEffect(() => { show({ kind: 'text', title: `What the model is told in “${detail.session.title}”`, icon: ScrollText, body }, `told ${detail.session.id}`); onClose() }, [])
  return null
}

const NO_TASKS: CoreTask[] = []
const NO_CHANGES: CoreChange[] = []

/** What is open beside a conversation, and what is asked about it: known to the conversation and to its details. */
interface Beside {
  panel: 'browser' | 'files' | null
  show: (panel: 'browser' | 'files' | null) => void
  /** The page to go back to when the browser opens on nothing: the one a card was opened from, or the last. */
  page: string | undefined
  open: (shot: Shot) => void
  asked: 'rename' | 'tags' | 'told' | 'folder' | 'delete' | null
  ask: (what: Beside['asked']) => void
}

function Chat({ id, beside }: { id: string; beside: Beside }) {
  const { panel, show: setPanel, page: resumeAt, open: openPage, asked: asking, ask } = beside
  const known = useReal((s) => s.list?.some((x) => x.id === id))
  // Only a session the list knows is asked for: the address may still name one that is gone.
  const detail = useOpenSession(known ? id : null)
  const listed = useReal((s) => s.list !== null)
  const listedAs = useReal((s) => s.list?.find((x) => x.id === id)?.title)
  const unread = useReal((s) => s.unread[id])
  const models = useLocal((s) => s.list?.models) ?? []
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
  // On the desktop the page is named after the window in front, which may be another one.
  const inWindow = Boolean(useContext(FrameContext))
  useEffect(() => { const t = detail?.session.title; if (t && !inWindow) document.title = `${t} · Demido Studio` }, [detail?.session.title, inWindow])
  // A panel leaves the way it came: it stays a moment, sliding out, before the conversation takes its place.
  const [shownPanel, panelLeaving] = useLeaving(panel, 180)
  // Escape closes the panel beside the conversation, when nothing else (a menu, a dialog, a field) wants it.
  const whole = useRef<HTMLDivElement>(null)
  useKeysHere(whole, panel !== null, (e) => {
    if (e.key !== 'Escape' || inField(e) || whole.current?.ownerDocument.querySelector('[role="menu"], [role="dialog"], [role="alertdialog"]')) return
    e.preventDefault()
    setPanel(null)
  })
  const characters = useCharacters((s) => s.list)
  useEffect(() => watchCharacters(), [])
  const liveThread = useLiveList()
  const [wide, setWide] = useState(false)
  // An artifact opened from anywhere opens in its session's files.
  const focus = useFilesFocus((s) => s.focus)
  const [artifact, setArtifact] = useState<{ id: string; n: number } | null>(null)
  useEffect(() => {
    if (focus && focus.session === id) { setArtifact({ id: focus.artifact, n: focus.n }); setPanel('files'); useFilesFocus.getState().clear() }
  }, [focus, id, setPanel])
  useEffect(() => { setWide(false); setArtifact(null) }, [id])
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
  }), [id, setPanel])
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
  }), [id, setPanel])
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
      <Main title={listedAs ?? 'Sessions'} flush>
        <section className="chat" aria-label="Conversation">
          {unread && <div className="chat__thread"><div className="chat__col"><Signal level="caution" actions={<Button size="sm" onClick={() => void readSession(id)}>Try again</Button>}>This conversation could not be read. {unread}</Signal></div></div>}
        </section>
      </Main>
    )
  }
  const { session, messages } = detail
  const character = characters?.find((c) => c.id === session.character_id) ?? null
  const answering = messages.some((m) => m.state === 'answering')
  // The account in force, and the last message it stands for.
  const account = detail.summaries.at(-1)
  const covered = account?.upto_seq ?? 0
  const at = elsewhere(session.model)
  const program = byProgram(session.model)
  const internet = Boolean(detail.tools_told?.includes('search_web'))
  const shots = shotsOf(messages)
  const toggle = (p: 'browser' | 'files') => { setPanel(panel === p ? null : p); setWide(false) }
  const shut = () => ask(null)

  const modelState = (m: string) => models.find((x) => x.id === m)?.state
  const modelLabel = modelName(session.model)
  const canShorten = messages.filter((m) => m.seq > covered).length >= 4

  return (
    <Main title={session.title} flush
      menu={[
        { label: session.pinned ? 'Unpin' : 'Pin to the top of the list', lead: <Icon icon={session.pinned ? PinOff : Pin} size="sm" />, onSelect: () => void changeSession(session.id, { pinned: !session.pinned }) },
        { label: 'Rename…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => ask('rename') },
        { label: 'Tags…', lead: <Icon icon={Tags} size="sm" />, onSelect: () => ask('tags') },
        ...(messages.length >= 2 && !session.schedule_id ? [{ label: 'Let a model name it', lead: <Icon icon={Sparkles} size="sm" />, disabled: answering, onSelect: () => void nameSession(session.id) }] : []),
        { label: 'What the model is told', lead: <Icon icon={ScrollText} size="sm" />, onSelect: () => ask('told') },
        { kind: 'sep' },
        { label: 'Delete the session…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => ask('delete') },
      ]}
      lead={character && <Tip label={`${character.name}${character.about ? `: ${character.about}` : ''}`} side="bottom"><span className="sess__who"><Face size="sm" name={character.name} seed={character.id} picture={pictureOf(character)} /></span></Tip>}
      sub={session.schedule_id ? 'Runs on its own, by a schedule'
        : session.tags?.length ? <button type="button" className="sess__tags" aria-label={`Tags: ${session.tags.join(', ')}. Change them`} onClick={() => ask('tags')}>{session.tags.join(' · ')}</button> : undefined}
      actions={<>
        <Tip label={panel === 'browser' ? 'Close the browser' : 'Browser, beside the conversation'} side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="Browser" pressed={panel === 'browser'} onClick={() => toggle('browser')}><Icon icon={Globe} />{shots.length > 0 && panel !== 'browser' && <span className="chat__dot" />}</Button></Tip>
        <Tip label={session.folder ?? 'Files, beside the conversation'} side="bottom"><Button variant="ghost" size="sm" iconOnly={!session.folder} className="sess__folder" aria-label={session.folder ? `Files: ${folderName(session.folder)}` : 'Files'} pressed={panel === 'files'} onClick={() => toggle('files')}><Icon icon={session.folder ? FolderOpen : Folder} />{session.folder && <span className="sess__folder-name">{folderName(session.folder)}</span>}</Button></Tip>
      </>}>
    <div className="sess" ref={whole} data-panel={shownPanel ?? undefined} data-wide={shownPanel && wide ? '' : undefined}>
      <section className="chat" aria-label="Conversation">
        <div className="chat__thread" ref={thread} onScroll={onScroll} onWheel={means} onTouchMove={means} onKeyDown={means} onPointerDown={() => { meant.current = Infinity }} onPointerUp={means} onPointerCancel={means}>
          <div className="chat__col" ref={liveThread}>
            {session.schedule_id && <ScheduleStrip id={session.schedule_id} />}
            {!messages.length && (
              <div className="chat__welcome">
                {character ? <Begin character={character} session={session.id} /> : <><span dangerouslySetInnerHTML={{ __html: logo }} /><h2 className="d-type-title-2">What do you want to know?</h2></>}
                <div className="chat__facts">
                  <Tip label={goesTo(session.model)}><span className="chat__fact"><Glyph name={modelState(session.model) === 'loaded' ? 'model-loaded' : 'model-unloaded'} tone={modelState(session.model) === 'loaded' ? 'live' : undefined} /> {modelLabel}{at ? ` · ${at}` : ''}</span></Tip>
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
        <Composer key={id} detail={detail} answering={answering} canShorten={canShorten} onFolder={() => ask('folder')} />
      </section>
      {shownPanel === 'browser' && <LiveBrowser leaving={panelLeaving} resume={resumeAt ?? shots.at(-1)?.address} session={id} wide={wide} onWide={() => setWide(!wide)} onClose={() => setPanel(null)} />}
      {shownPanel === 'files' && <FolderPanel leaving={panelLeaving} session={id} folder={session.folder ?? null} focus={artifact} wide={wide} onWide={() => setWide(!wide)} onClose={() => setPanel(null)}
        empty={<><p>No folder.</p><FolderForm id={id} folder={null} sandbox={detail.sandbox} /></>} />}
      {asking === 'told' && <Told detail={detail} onClose={shut} />}
      {asking === 'tags' && <TagsDialog session={session} onClose={shut} />}
      {asking === 'rename' && <RenameSession id={id} title={session.title} onClose={shut} />}
      {asking === 'folder' && <Dialog open onOpenChange={(o) => !o && shut()} title="The session's folder" text="The model may read and change files in it, and run programs there." actions={<Button onClick={shut}>Close</Button>}><FolderForm id={id} folder={session.folder ?? null} sandbox={detail.sandbox} onDone={shut} /></Dialog>}
      {asking === 'delete' && <Dialog open onOpenChange={(o) => !o && shut()} title="Delete this session?" text="Everything said in it goes. Files in its folder stay."
        actions={<><Button onClick={shut}>Keep</Button><Button variant="danger" onClick={async () => { shut(); await deleteSession(id); navigate('/sessions') }}>Delete</Button></>} />}
    </div>
    </Main>
  )
}

function NoSession() {
  const list = useReal((s) => s.list)
  const navigate = useNavigate()
  const { plan, error, again } = useSetupPlan()
  const elsewhere = useChosenModels().length > 0
  // The first is opened by itself: a narrow window still shows the list (`FIRST`).
  if (list?.length) return <Navigate to={`/sessions/${list[0].id}`} replace state={FIRST} />
  // Until the plan is read (it asks Hugging Face for the first model's sizes), a quiet line, not "No session yet"
  // for a second before Getting started. If it cannot be read, the usual empty screen.
  if (!plan && !error && !elsewhere) {
    return (
      <Main title="Getting started" flush><section className="chat" aria-label="Getting started">
        <div className="chat__thread"><div className="chat__col"><div className="start"><p className="start__looking">Looking at this computer…</p></div></div></div>
      </section></Main>
    )
  }
  // A first run: nothing can answer yet, so what is missing comes first (F31). A model elsewhere answers too.
  if (plan && !plan.ready && !elsewhere) {
    return (
      <Main title="Getting started" flush><section className="chat" aria-label="Getting started">
        <div className="chat__thread"><div className="chat__col"><GettingStarted plan={plan} again={again} /></div></div>
      </section></Main>
    )
  }
  return (
    <Main title="Sessions" flush><section className="chat" aria-label="Conversation">
      <div className="chat__thread"><div className="chat__col">
        <div className="chat__welcome">
          <span dangerouslySetInnerHTML={{ __html: logo }} />
          <h2 className="d-type-title-2">No session yet</h2>
          <div className="chat__ideas"><Button variant="primary" disabled={!list} onClick={async () => { const id = await newSession(firstModel()); if (id) navigate(`/sessions/${id}`) }}><Icon icon={Plus} size="sm" />New session</Button></div>
        </div>
      </div></div>
    </section></Main>
  )
}

const FIRST = { first: true }

export function Sessions() {
  const { '*': rest = '' } = useParams()
  const id = rest.split('/')[0] || null
  const byItself = Boolean((useLocation().state as { first?: boolean } | null)?.first)
  // What stands beside the conversation belongs to one session: with another, nothing of it is left.
  const [now, setNow] = useState<{ of: string | null } & Pick<Beside, 'panel' | 'page' | 'asked'>>({ of: id, panel: null, page: undefined, asked: null })
  const here = now.of === id ? now : { of: id, panel: null, page: undefined, asked: null }
  const put = useCallback((what: Partial<Pick<Beside, 'panel' | 'page' | 'asked'>>) => setNow((was) => ({ ...(was.of === id ? was : { of: id, panel: null, page: undefined, asked: null }), ...what })), [id])
  const show = useCallback<Beside['show']>((panel) => put({ panel }), [put])
  const open = useCallback<Beside['open']>((shot) => put({ panel: 'browser', page: shot.address || undefined }), [put])
  const ask = useCallback<Beside['ask']>((asked) => put({ asked }), [put])
  const known = useReal((s) => Boolean(id && s.open[id]))
  return (
    <Screen name="sessions" place={byItself ? undefined : id ?? undefined} start={id && !byItself ? 'main' : 'list'}
      details={id && known && !here.panel ? <SessionDetails id={id} onFiles={() => show('files')} onFolder={() => ask('folder')} onPage={open} onTold={() => ask('told')} /> : undefined}>
      <List />
      {id ? <Chat id={id} beside={{ panel: here.panel, page: here.page, asked: here.asked, show, open, ask }} /> : <NoSession />}
    </Screen>
  )
}

export const feature: Feature = { id: 'sessions', title: 'Sessions', icon: MessageSquare, group: 'work', order: 0, path: 'sessions', Page: Sessions }
