/* Demido on the desktop itself (DECISIONS I27): the mark that says how it is, the box to ask in, the answer, and what it
   is doing now. The three layouts put the same parts in different places: at the top of the dock, in the middle of the
   bar, or in a panel at the side. */
import { useEffect, useLayoutEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from 'react'
import { create } from 'zustand'
import { AppWindow, AudioLines, CornerDownLeft, Mail, MessageCircle, Mic, PanelRightClose, Plus, Square, X } from 'lucide-react'
import { ask, ASKED, newTalk, stopTalk, useNow, useTalk, type Need, type Working } from '@/data/desk'
import { setDraft, useDraft } from '@/data/drafts'
import { useLocal } from '@/data/local-models'
import { holdsUp, phaseSaid } from '@/data/phase'
import { chosenModels, modelName, useProviders } from '@/data/providers'
import { stopAnswer, useOpenSession, useReal } from '@/data/real-sessions'
import { useSettings } from '@/data/settings'
import { toast } from '@/data/toasts'
import { Dictation } from '@/data/voice'
import { Asking, PlanForYes, stepSaid } from '@/features/sessions'
import { Button, Glyph, Icon, Tip } from '@/ui'
import { isSend } from '@/ui/keys'
import { Prose } from '@/ui/prose'
import logo from '@brand/logo/demido-symbol-small.svg?raw'
import { open, useDesk } from './store'
import { useSlim } from './themes'

/** Whether the panel of the side layout is shown. Kept in this browser. */
const panel = create<{ shown: boolean; over: boolean }>(() => ({ shown: localStorage.getItem('demido.panel') !== 'off', over: false }))
export function usePanel(): boolean {
  const s = panel()
  return useSlim() ? s.over : s.shown
}
/** Beside the windows it stays as it was put; over them, on a slim screen, it is there while it is used. */
export function showPanel(shown: boolean) {
  if (window.matchMedia('(max-width: 64rem)').matches) return panel.setState({ over: shown })
  localStorage.setItem('demido.panel', shown ? 'on' : 'off')
  panel.setState({ shown })
}

/** Where a question, a mail or a chat is, as a window's address. */
export const pathOf = (n: Need) => (n.kind === 'mail' ? '/email' : n.kind === 'chat' ? `/messages/${n.service}` : `/sessions/${n.of}`)

/** How Demido is, for its mark: listening, waiting for the person, working, or ready. */
export function useMood(): 'ready' | 'working' | 'waiting' {
  const now = useNow((s) => s.now)
  // The talk's own question is known at once; those of other sessions with the next word from the core.
  const talk = useTalk((s) => s.session)
  const asks = useReal((s) => Boolean(talk && (s.open[talk]?.asking || s.open[talk]?.plan)))
  if (asks || now?.needs.some((n) => n.kind === 'permission' || n.kind === 'plan')) return 'waiting'
  return now?.working.length ? 'working' : 'ready'
}
export const MOOD = { ready: 'Ready', working: 'Working', waiting: 'Waiting for you' }

export function Orb({ size = '2.25rem' }: { size?: string }) {
  const mood = useMood()
  return <span className="me-orb" data-mood={mood} style={{ '--orb': size } as React.CSSProperties} aria-hidden="true"><i /><span dangerouslySetInnerHTML={{ __html: logo }} /></span>
}

/** With no model here and none chosen elsewhere there is nobody to answer: said before the person writes, with the way on. */
function useNoModel() {
  const none = useLocal((s) => s.list !== null && s.list.models.length === 0)
  const elsewhere = useProviders((s) => s.providers === null || chosenModels(s.providers).length > 0)
  return none && !elsewhere
}
function NoModel() {
  if (!useNoModel()) return null
  return <button type="button" className="me-need" onClick={() => { useTalk.setState({ open: false }); open('/models') }}><span className="me-need__lead"><Glyph name="model-unloaded" /></span><span className="me-need__text"><b>Choose a model first</b><small>Demido needs one to answer. There are small ones for any computer.</small></span></button>
}

/* ───────── the box to ask in ───────── */

/** Dictation into the box: each finished sentence is put at the end of what is there; nothing is sent by it. */
function useDictation() {
  const [on, setOn] = useState(false)
  const at = useRef<Dictation | null>(null)
  useEffect(() => () => at.current?.stop(), [])
  const toggle = () => {
    if (at.current) { at.current.stop(); at.current = null; setOn(false); return }
    setOn(true)
    at.current = new Dictation(
      (heard) => setDraft(ASKED, '', (was) => (was.trim() ? `${was.trimEnd()} ${heard.text}` : heard.text)),
      (state, why) => { if (state === 'closed') { at.current = null; setOn(false); if (why) toast(`Dictation stopped. ${why}`, undefined, 'task-failed') } },
    )
    void at.current.start()
  }
  return { on, toggle }
}

export function AskBox({ lead, focus, place }: { lead?: ReactNode; focus?: boolean; place: 'dock' | 'bar' | 'panel' | 'home' }) {
  const [text, setText] = useDraft(ASKED, '')
  const sending = useTalk((s) => s.sending)
  const session = useTalk((s) => s.session)
  const shown = useTalk((s) => s.open)
  const answering = useReal((s) => (session ? s.open[session]?.answering : false))
  const heard = useDictation()
  const box = useRef<HTMLTextAreaElement>(null)
  useEffect(() => { if (focus) box.current?.focus() }, [focus])
  // One line until there are more words, as many as five.
  useLayoutEffect(() => {
    const el = box.current
    if (!el) return
    el.style.height = 'auto'
    el.style.height = `${Math.min(el.scrollHeight, 5 * parseFloat(getComputedStyle(el).lineHeight || '20'))}px`
  }, [text])
  return (
    <form className="me-askbox" data-place={place} onSubmit={(e) => { e.preventDefault(); void ask() }}>
      {lead}
      <textarea ref={box} rows={1} value={text} aria-label="Ask Demido" placeholder={session && shown ? 'Ask more' : 'Ask Demido, or give it a task'} data-askbox
        onChange={(e) => setText(e.target.value)}
        onFocus={() => { if (place !== 'home' && !useTalk.getState().open) useTalk.setState({ open: true }) }}
        onKeyDown={(e) => {
          if (isSend(e)) { e.preventDefault(); void ask() }
          if (e.key === 'Escape' && !e.nativeEvent.isComposing) { e.preventDefault(); useTalk.setState({ open: false }); e.currentTarget.blur() }
        }} />
      {answering && shown && <Tip label="Stop"><Button variant="ghost" size="sm" iconOnly aria-label="Stop" onClick={stopTalk}><Icon icon={Square} size="sm" /></Button></Tip>}
      {text.trim() && <Tip label={answering && shown ? 'Send after this answer (Enter)' : 'Send (Enter)'}><Button variant="ghost" size="sm" iconOnly type="submit" disabled={sending} aria-label="Send"><Icon icon={CornerDownLeft} size="sm" /></Button></Tip>}
      <Tip label={heard.on ? 'Stop dictating' : 'Dictate'}><Button variant="ghost" size="sm" iconOnly pressed={heard.on} aria-label={heard.on ? 'Stop dictating' : 'Dictate'} onClick={heard.toggle}><Icon icon={Mic} size="sm" /></Button></Tip>
      <Tip label="Talk with Demido"><Button variant="ghost" size="sm" iconOnly aria-label="Talk with Demido" onClick={() => open('/voice/talk')}><Icon icon={AudioLines} size="sm" /></Button></Tip>
    </form>
  )
}

/* ───────── the answer ───────── */

/** The last thing said and its answer as it is written, with a question to answer if there is one. */
export function Talk() {
  const session = useTalk((s) => s.session)
  const at = useOpenSession(session)
  const end = useRef<HTMLDivElement>(null)
  const question = useRef<HTMLDivElement>(null)
  const answer = at?.messages.filter((m) => m.role === 'assistant').at(-1)
  const writing = useReal((s) => (answer ? s.writing[answer.id] : undefined))
  const working = useReal((s) => (answer ? s.working[answer.id] : undefined))
  const words = answer ? (answer.state === 'answering' ? (writing?.text ?? '') : answer.content) : ''
  const steps = answer ? (working?.steps ?? answer.steps ?? []) : []
  const step = [...steps].reverse().find((s) => s.state === 'running') ?? steps.at(-1)
  useEffect(() => { end.current?.scrollIntoView({ block: 'nearest' }) }, [words.length])
  // A question is read from its start; its buttons stay in sight (`me-talk .d-permission__actions`).
  useEffect(() => { question.current?.scrollIntoView({ block: 'start' }) }, [at?.asking, at?.plan])
  if (!at || !answer) return null
  const asked = at.messages.filter((m) => m.role === 'user').at(-1)
  return (
    <div className="me-talk">
      {asked && <p className="me-talk__you">{asked.content}</p>}
      {step && <p className="me-talk__step"><Glyph name={step.state === 'running' ? 'task-running' : step.state === 'failed' ? 'task-failed' : 'task-done'} busy={step.state === 'running'} tone={step.state === 'running' ? 'live' : undefined} />{stepSaid(step)}</p>}
      {words ? <Prose text={words} writing={answer.state === 'answering'} /> : answer.state === 'answering' && (!step || holdsUp(working?.phase)) && <p className="me-talk__step"><Glyph name="task-running" busy tone="live" />{working?.phase ? phaseSaid(working.phase, modelName(answer.model ?? at.session.model)) : 'Thinking'}</p>}
      {answer.state === 'failed' && <p className="me-talk__step"><Glyph name="task-failed" tone="danger" />{answer.problem ?? 'The answer stopped.'}</p>}
      {(at.asking || at.plan) && <div ref={question}>{at.asking && <Asking request={at.asking} />}{at.plan && <PlanForYes proposal={at.plan} />}</div>}
      {at.queued?.map((q) => <p key={q.id} className="me-talk__you" data-waits="">{q.content}<small>{q.now ? 'Sending now…' : q.held ? 'Waiting for you, in the session' : at.answering ? 'After this answer' : 'Next'}</small></p>)}
      <div ref={end} />
    </div>
  )
}
function TalkActs({ onClose }: { onClose?: () => void }) {
  const session = useTalk((s) => s.session)
  return (
    <>
      {session && <Tip label="A new talk. This one stays in Sessions"><Button variant="ghost" size="sm" iconOnly aria-label="A new talk" onClick={newTalk}><Icon icon={Plus} size="sm" /></Button></Tip>}
      {session && <Tip label="Open it as a session"><Button variant="ghost" size="sm" iconOnly aria-label="Open it as a session" onClick={() => { open(`/sessions/${session}`); useTalk.setState({ open: false }) }}><Icon icon={AppWindow} size="sm" /></Button></Tip>}
      {onClose && <Tip label="Close (Esc)"><Button variant="ghost" size="sm" iconOnly aria-label="Close" onClick={onClose}><Icon icon={X} size="sm" /></Button></Tip>}
    </>
  )
}

/* ───────── what it is doing ───────── */

function DoingRow({ w }: { w: Working }) {
  const step = useNow((s) => s.doing[w.session])
  const phase = useNow((s) => s.phase[w.session])
  const name = useProviders((s) => modelName(w.model, s.providers))
  return (
    <div className="me-doing">
      <button type="button" className="me-doing__open" onClick={() => open(`/sessions/${w.session}`)}>
        <Glyph name={w.waits ? 'task-needs-input' : 'task-running'} busy={!w.waits} tone={w.waits ? 'caution' : 'live'} />
        <span><b>{w.title}</b><small>{w.waits ? 'Waits for your answer' : phase && (holdsUp(phase) || (!step && phase.phase !== 'asking')) ? phaseSaid(phase, name) : step ? stepSaid(step) : `${name} is answering`}</small></span>
      </button>
      <Tip label="Stop"><Button variant="ghost" size="sm" iconOnly aria-label={`Stop ${w.title}`} onClick={() => void stopAnswer(w.session)}><Icon icon={Square} size="sm" /></Button></Tip>
    </div>
  )
}
/** What Demido does now, but not the talk already on show. */
export function Doing({ most = 3 }: { most?: number }) {
  const now = useNow((s) => s.now)
  const talk = useTalk((s) => (s.open ? s.session : null))
  const list = (now?.working ?? []).filter((w) => w.session !== talk)
  if (!list.length) return null
  return <div className="me-doings">{list.slice(0, most).map((w) => <DoingRow key={w.session} w={w} />)}{list.length > most && <button type="button" className="me-doing__more" onClick={() => open('/sessions')}>And {list.length - most} more</button>}</div>
}
export function NeedRow({ n }: { n: Need }) {
  const lead = n.kind === 'mail' ? <Icon icon={Mail} size="sm" /> : n.kind === 'chat' ? <Icon icon={MessageCircle} size="sm" /> : <Glyph name="task-needs-input" tone="caution" />
  return (
    <button type="button" className="me-need" onClick={() => open(pathOf(n))}>
      <span className="me-need__lead">{lead}</span>
      <span className="me-need__text"><b>{n.title}</b><small>{n.kind === 'mail' && n.count > 1 ? `${n.text}, and ${n.count - 1} more` : n.text || (n.kind === 'chat' ? 'A message' : '')}</small></span>
      {n.kind === 'chat' && n.count > 1 && <span className="me-need__n">{n.count > 99 ? '99+' : n.count}</span>}
    </button>
  )
}

/* ───────── the three places ───────── */

/** In the bar layout: whether there is nothing to show over the bar, neither a talk nor that a model is missing. */
function useIdleBar() {
  const none = useNoModel()
  return !useTalk((s) => s.session) && !none
}

/** The small window of the dock layout, and the answer over the bar in the bar layout. It is moved by its head, as every
    window is, and stays where it is put. */
export function AskWindow({ layout, box: withBox }: { layout: 'dock' | 'bar'; box: boolean }) {
  const shown = useTalk((s) => s.open)
  const session = useTalk((s) => s.session)
  const box = useRef<HTMLElement>(null)
  const [at, setAt] = useState<{ x: number; y: number } | null>(null)
  useEffect(() => setAt(null), [layout])
  // In the bar layout the box is the bar's own: the window is only for an answer.
  const idle = useIdleBar()
  if (!shown || (!withBox && idle)) return null
  const hide = () => useTalk.setState({ open: false })
  const drag = (e: ReactPointerEvent<HTMLElement>) => {
    if (e.button !== 0 || (e.target as Element).closest('button')) return
    e.preventDefault()
    const bar = e.currentTarget, r = box.current!.getBoundingClientRect(), dx = e.clientX - r.left, dy = e.clientY - r.top
    bar.setPointerCapture(e.pointerId)
    const move = (ev: PointerEvent) => setAt({ x: Math.min(Math.max(0, ev.clientX - dx), window.innerWidth - r.width), y: Math.min(Math.max(0, ev.clientY - dy), window.innerHeight - 48) })
    const up = () => { bar.removeEventListener('pointermove', move); bar.removeEventListener('lostpointercapture', up) }
    bar.addEventListener('pointermove', move)
    bar.addEventListener('lostpointercapture', up)
  }
  return (
    <section ref={box} className="me-askwin" data-layout={layout} data-moved={at ? '' : undefined} style={at ? { left: at.x, top: at.y } : undefined} aria-label="Demido" onKeyDown={(e) => { if (e.key === 'Escape' && !e.nativeEvent.isComposing) hide() }}>
      <header className="me-askwin__head" onPointerDown={drag}><b>Demido</b><span className="app-spacer" /><TalkActs onClose={hide} /></header>
      {session && <div className="me-askwin__body"><Talk /></div>}
      {!withBox && <NoModel />}
      {withBox && <><NoModel /><Doing /></>}
      {withBox && <AskBox place="dock" focus />}
    </section>
  )
}

/** Demido's mark at the top of the dock: opens and closes the small window. */
export function DockMark({ side }: { side: 'top' | 'right' | 'bottom' | 'left' }) {
  const shown = useTalk((s) => s.open)
  const mood = useMood()
  return (
    <Tip side={side} label={`Ask Demido (Ctrl+J) · ${MOOD[mood]}`}>
      <button type="button" className="dock__me" aria-label={`Ask Demido. ${MOOD[mood]}`} aria-expanded={shown} onClick={() => useTalk.setState({ open: !shown })}><Orb /></button>
    </Tip>
  )
}

/** The side layout's panel: how Demido is, what it does, what waits, and the talk. */
export function Panel({ home }: { home: boolean }) {
  const now = useNow((s) => s.now)
  const mood = useMood()
  const talking = useTalk((s) => Boolean(s.session && s.open))
  const slim = useSlim()
  const empty = useDeskEmpty()
  // The home screen says what waits for the person already.
  const needs = home && empty ? [] : (now?.needs ?? [])
  return (
    <aside className="me-panel" aria-label="Demido" onKeyDown={(e) => { if (e.key === 'Escape' && slim) showPanel(false) }}>
      <header className="me-panel__head" data-small={talking ? '' : undefined}><Orb size={talking ? '2.25rem' : '4.5rem'} /><b>{MOOD[mood]}</b><span className="me-panel__acts"><TalkActs /><Tip label="Hide the panel"><Button variant="ghost" size="sm" iconOnly aria-label="Hide the panel" onClick={() => showPanel(false)}><Icon icon={PanelRightClose} size="sm" /></Button></Tip></span></header>
      <div className="me-panel__body">
        {Boolean(now?.working.length) && <Doing />}
        {needs.length > 0 && <section><h2 className="desk-label">Needs you<span>{now!.needs_in_all}</span></h2>{needs.slice(0, talking ? 2 : 6).map((n) => <NeedRow key={`${n.kind}${n.of}${n.chat ?? ''}`} n={n} />)}</section>}
        {talking && <Talk />}
        <NoModel />
      </div>
      <AskBox place="panel" />
    </aside>
  )
}
/** Whether no window is on the desktop: the home screen is then all there is to see. */
export function useDeskEmpty() { return useShownWindows() === 0 }
function useShownWindows() { return useDesk((s) => s.wins.filter((w) => !w.minimized && !w.out).length) }

/** The time, for the side layout's bar on top. */
export function Clock() {
  const [now, setNow] = useState(() => new Date())
  useEffect(() => { const t = window.setInterval(() => setNow(new Date()), 5_000); return () => window.clearInterval(t) }, [])
  return <time className="desk-clock" dateTime={now.toISOString()}>{now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</time>
}
/** Whether the core has answered and let this browser in: until then there is nobody to ask. */
export const useHasCore = () => useSettings((s) => Object.keys(s.core).length > 0)
