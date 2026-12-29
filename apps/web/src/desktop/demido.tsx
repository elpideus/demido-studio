/* Demido on the desktop itself (DECISIONS I27): the mark that says how it is, the box to ask in, the answer, and what it
   is doing now. The three layouts put the same parts in different places: at the top of the dock, in the middle of the
   bar, or in a panel at the side. */
import { useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { Popover } from '@base-ui/react/popover'
import { create } from 'zustand'
import { AppWindow, AudioLines, ChartCandlestick, ChevronDown, ChevronUp, CircleStop, CornerDownLeft, FileText, Globe, Mail, MessageCircle, Mic, PanelRightClose, PictureInPicture2, Plus, X } from 'lucide-react'
import { useThingIn, type About, type Thing } from '@/data/about'
import { ask, ASKED, newTalk, stopTalk, useNow, useTalk, type Need, type Working } from '@/data/desk'
import { setDraft, useDraft } from '@/data/drafts'
import { HoldContext } from '@/data/holds'
import { ownWords } from '@/data/own-words'
import { useLocal } from '@/data/local-models'
import { holdsUp, phaseSaid } from '@/data/phase'
import { nobodyAnswers } from '@/data/model-choices'
import { modelName, useProviders } from '@/data/providers'
import { stopAnswer, useOpenSession, useReal } from '@/data/real-sessions'
import { useSetting, useSettings } from '@/data/settings'
import { toast } from '@/data/toasts'
import { Dictation } from '@/data/voice'
import { Asking, PlanForYes } from '@/features/sessions'
import { SERVICES } from '@/features/messages/services'
import { stepSaid } from '@/features/sessions/said'
import { useStanding } from '@/features/sessions/standing'
import { Button, Glyph, Icon, Tip } from '@/ui'
import { isSend } from '@/ui/keys'
import { Prose } from '@/ui/prose'
import { clock } from '@/ui/format'
import logo from '@brand/logo/demido-symbol-small.svg?raw'
import { CLASSIC } from './asked'
import { GoContext, hideTalk, pressTalk, showTalk, useAsking } from './asking'
import { gap, isTalk, open, useDesk } from './store'
import { useLayout, useSlim } from './themes'
import { useCloseHere, useHasWindows } from './views'
import { Who } from './who'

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

const enc = encodeURIComponent
/** Where a question, a mail or a chat is, as a window's address: that very message, that very chat (DECISIONS I40). */
export function pathOf(n: Need): string {
  if (n.kind === 'mail') return n.folder && n.uid ? `/email/${enc(n.of)}/${enc(n.folder)}?m=${enc(`${n.of}/${n.folder}/${n.uid}`)}` : '/email'
  if (n.kind === 'chat') return `/messages/${n.service}${n.chat ? `?account=${enc(n.of)}&chat=${enc(n.chat)}` : ''}`
  return `/sessions/${n.of}`
}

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
export function useNoModel() {
  useLocal((s) => s.list)
  useProviders((s) => s.providers)
  return nobodyAnswers()
}
export function NoModel() {
  const go = useContext(GoContext)
  if (!useNoModel()) return null
  return <button type="button" className="me-need" onClick={() => { hideTalk(); go('/models') }}><span className="me-need__lead"><Glyph name="model-unloaded" /></span><span className="me-need__text"><b>Choose a model first</b><small>Demido needs one to answer. There are small ones for any computer.</small></span></button>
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

const LEAD: Record<About['kind'], typeof Mail> = { mail: Mail, chat: MessageCircle, file: FileText, page: Globe, chart: ChartCandlestick }
const KIND: Record<About['kind'], string> = { mail: 'the mail', chat: 'the chat', file: 'the file', page: 'the page', chart: 'the chart' }
/** What the person has in front, offered to go along with the question; once they took it, shown until it is sent or
    taken away. Nothing goes along that is not shown here. */
function Along({ quiet, onDone }: { quiet: boolean; onDone: () => void }) {
  const along = useTalk((s) => s.along)
  const inside = useAsking((s) => s.inside)
  const windows = useHasWindows()
  const front = useDesk((s) => s.wins.filter((w) => !w.minimized && !w.out && !isTalk(w)).sort((a, b) => b.z - a.z)[0]?.id)
  const thing = useThingIn(windows ? (inside ?? front) : CLASSIC)
  const take = (t: Thing | null) => { useTalk.setState({ along: t }); onDone() }
  if (along) {
    return (
      <span className="me-along" data-on="" role="group" aria-label={`Goes along: ${KIND[along.about.kind]} ${along.title}`}>
        <Icon icon={LEAD[along.about.kind]} size="sm" /><span>{along.title}</span>
        <Button variant="ghost" size="sm" iconOnly aria-label={`Leave ${KIND[along.about.kind]} out`} onClick={() => take(null)}><Icon icon={X} size="sm" /></Button>
      </span>
    )
  }
  if (!thing || quiet) return null
  return (
    <Tip label="The model reads it with your question, in a new talk">
      <button type="button" className="me-along" onClick={() => take(thing)}><Icon icon={Plus} size="sm" /><span>With {KIND[thing.about.kind]}: {thing.title}</span></button>
    </Tip>
  )
}

export function AskBox({ lead, focus, place }: { lead?: ReactNode; focus?: boolean; place: 'dock' | 'bar' | 'panel' | 'home' }) {
  const [text, setText] = useDraft(ASKED, '')
  const sending = useTalk((s) => s.sending)
  const session = useTalk((s) => s.session)
  const shown = useTalk((s) => s.open)
  const answering = useReal((s) => (session ? s.open[session]?.answering : false))
  const heard = useDictation()
  const go = useContext(GoContext)
  const inWindow = useContext(HoldContext) !== null
  const closeHere = useCloseHere()
  const empty = useDeskEmpty()
  const box = useRef<HTMLTextAreaElement>(null)
  // In use: the bar and the panel are always there, and offer what is in front only then.
  const [here, setHere] = useState(false)
  // Its menu has the keyboard while it is open, and the box is still in use.
  const [picking, setPicking] = useState(false)
  const inUse = here || picking || Boolean(text.trim())
  // Opened by the key for asking by voice: the first box that is there listens.
  const voice = useAsking((s) => s.voice)
  useEffect(() => {
    if (!voice || place === 'home' || !useAsking.getState().voice) return
    useAsking.setState({ voice: false })
    if (!heard.on) heard.toggle()
  }, [voice]) // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { if (focus) box.current?.focus() }, [focus])
  // One line until there are more words, as many as five. Measured as high as its words it is not scrolled any more: what
  // was in sight, the line being typed, is again afterwards.
  useLayoutEffect(() => {
    const el = box.current
    if (!el) return
    const at = el.scrollTop
    el.style.height = 'auto'
    el.style.height = `${Math.min(el.scrollHeight, 5 * parseFloat(getComputedStyle(el).lineHeight || '20'))}px`
    el.scrollTop = at
  }, [text])
  const form = (
    <form className="me-askbox" data-place={place} onSubmit={(e) => { e.preventDefault(); void ask() }}>
      {lead}
      <textarea ref={box} rows={1} value={text} aria-label="Ask Demido" placeholder={session && shown ? 'Ask more' : place === 'home' ? 'Search, or ask Demido' : 'Ask Demido, or give it a task'} data-askbox
        onChange={(e) => setText(e.target.value)}
        onFocus={() => { if (place === 'bar') showTalk(); else if (place === 'panel' && !useTalk.getState().open) useTalk.setState({ open: true }) }}
        onKeyDown={(e) => {
          if (isSend(e)) { e.preventDefault(); void ask() }
          if (e.key === 'Escape' && !e.nativeEvent.isComposing) { e.preventDefault(); if (inWindow) closeHere(); else { hideTalk(); e.currentTarget.blur() } }
        }} />
      {answering && shown && <Tip label="Stop"><Button variant="ghost" size="sm" iconOnly aria-label="Stop" onClick={stopTalk}><Icon icon={CircleStop} size="sm" /></Button></Tip>}
      {text.trim() && <Tip label={answering && shown ? 'Send after this answer (Enter)' : 'Send (Enter)'}><Button variant="ghost" size="sm" iconOnly type="submit" disabled={sending} aria-label="Send"><Icon icon={CornerDownLeft} size="sm" /></Button></Tip>}
      <Tip label={heard.on ? 'Stop dictating' : 'Dictate'}><Button variant="ghost" size="sm" iconOnly pressed={heard.on} aria-label={heard.on ? 'Stop dictating' : 'Dictate'} onClick={heard.toggle}><Icon icon={Mic} size="sm" /></Button></Tip>
      <Tip label="Talk with Demido"><Button variant="ghost" size="sm" iconOnly aria-label="Talk with Demido" onClick={() => go('/voice/talk')}><Icon icon={AudioLines} size="sm" /></Button></Tip>
    </form>
  )
  return (
    <div className="me-asking" data-place={place} onFocus={() => setHere(true)} onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) setHere(false) }}>
      <div className="me-with">
        {/* On the home screen, with no window over it, nothing is offered; what was taken before is said there too. */}
        {(place !== 'home' || empty) && <Along quiet={place === 'home' || (place !== 'dock' && !inUse)} onDone={() => box.current?.focus()} />}
        {(place === 'dock' || (place !== 'home' && inUse)) && <Who box={box} onOpenChange={setPicking} />}
      </div>
      {form}
    </div>
  )
}

/* ───────── the answer ───────── */

/** The last thing said and its answer as it is written, with a question to answer if there is one. `before`: and what was
    said before it. */
const BEFORE = 24
export function Talk({ before }: { before?: boolean }) {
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
  const past = before ? at.messages.slice(0, asked ? at.messages.indexOf(asked) : 0).filter((m) => (m.role === 'user' || m.role === 'assistant') && m.content).slice(-BEFORE) : []
  return (
    <div className="me-talk">
      {past.length > 0 && <div className="me-talk__before">{past.map((m) => (m.role === 'user' ? <p key={m.id} className="me-talk__you">{ownWords(m.content)}</p> : <Prose key={m.id} text={m.content} />))}</div>}
      {asked && <p className="me-talk__you">{ownWords(asked.content)}</p>}
      {step && <p className="me-talk__step"><Glyph name={step.state === 'running' ? 'task-running' : step.state === 'failed' ? 'task-failed' : 'task-done'} busy={step.state === 'running'} tone={step.state === 'running' ? 'live' : undefined} />{stepSaid(step)}</p>}
      {words ? <Prose text={words} writing={answer.state === 'answering'} /> : answer.state === 'answering' && (!step || holdsUp(working?.phase)) && <p className="me-talk__step"><Glyph name="task-running" busy tone="live" />{working?.phase ? phaseSaid(working.phase, modelName(answer.model ?? at.session.model)) : 'Thinking'}</p>}
      {answer.state === 'failed' && <p className="me-talk__step"><Glyph name="task-failed" tone="danger" />{answer.problem ?? 'The answer stopped.'}</p>}
      {(at.asking || at.plan) && <div ref={question}>{at.asking && <Asking request={at.asking} />}{at.plan && <PlanForYes proposal={at.plan} />}</div>}
      {at.queued?.map((q) => <p key={q.id} className="me-talk__you" data-waits="">{q.content}<small>{q.now ? 'Sending now…' : q.held ? 'Waiting for you, in the session' : at.answering ? 'After this answer' : 'Next'}</small></p>)}
      <div ref={end} />
    </div>
  )
}
export function TalkActs({ onClose }: { onClose?: () => void }) {
  const session = useTalk((s) => s.session)
  const go = useContext(GoContext)
  return (
    <>
      {session && <Tip label="A new talk. This one stays in Sessions"><Button variant="ghost" size="sm" iconOnly aria-label="A new talk" onClick={newTalk}><Icon icon={Plus} size="sm" /></Button></Tip>}
      {session && <Tip label="Open it as a session"><Button variant="ghost" size="sm" iconOnly aria-label="Open it as a session" onClick={() => { go(`/sessions/${session}`); hideTalk(); useAsking.setState({ apart: false }) }}><Icon icon={AppWindow} size="sm" /></Button></Tip>}
      {onClose && <Tip label="Close (Esc)"><Button variant="ghost" size="sm" iconOnly aria-label="Close" onClick={onClose}><Icon icon={X} size="sm" /></Button></Tip>}
    </>
  )
}

/* ───────── what it is doing ───────── */

export function DoingRow({ w }: { w: Working }) {
  const at = useStanding(w.session, w.model)
  const go = useContext(GoContext)
  const model = useProviders((s) => modelName(w.model, s.providers))
  return (
    <div className="me-doing">
      <button type="button" className="me-doing__open" onClick={() => go(`/sessions/${w.session}`)}>
        <Glyph name={at.sign} busy={at.busy} tone={at.tone} />
        <span><b>{w.title}</b><small>{at.said.startsWith(model) ? at.said : `${model} · ${at.said}`}</small></span>
      </button>
      <Tip label="Stop"><Button variant="ghost" size="sm" iconOnly aria-label={`Stop ${w.title}`} onClick={() => void stopAnswer(w.session)}><Icon icon={CircleStop} size="sm" /></Button></Tip>
    </div>
  )
}
/** What Demido does now, but for what is on show already with its own stop: the talk, and the session in front. */
export function useDoing(): Working[] {
  const now = useNow((s) => s.now)
  const talk = useTalk((s) => (s.open ? s.session : null))
  const away = useDesk((s) => s.wins.some((w) => isTalk(w) && w.minimized))
  const front = useDesk((s) => s.wins.filter((w) => !w.minimized && !w.out && !isTalk(w)).sort((a, b) => b.z - a.z)[0]?.path)
  return (now?.working ?? []).filter((w) => (away || w.session !== talk) && front?.split(/[?]/)[0] !== `/sessions/${w.session}`)
}
/** `line`: all on one line, for a bar: how many more there are stands at the end of it. */
export function Doing({ most = 3, line }: { most?: number; line?: boolean }) {
  const list = useDoing()
  if (!list.length) return null
  return (
    <div className="me-doings" data-line={line ? '' : undefined}>
      {list.slice(0, most).map((w) => <DoingRow key={w.session} w={w} />)}
      {list.length > most && (
        <Popover.Root>
          <Popover.Trigger className="me-doing__more" aria-label={line ? `And ${list.length - most} more` : undefined}>{line ? `+${list.length - most}` : `And ${list.length - most} more`}</Popover.Trigger>
          <Popover.Portal><Popover.Positioner side="top" align="start" sideOffset={10} className="app-layer"><Popover.Popup className="d-menu app-pop"><Popover.Title className="desk-label">At work now</Popover.Title><div className="me-doings me-doings--all">{list.map((w) => <DoingRow key={w.session} w={w} />)}</div></Popover.Popup></Popover.Positioner></Popover.Portal>
        </Popover.Root>
      )}
    </div>
  )
}

/** Only what lasts: an answer that is there in a moment brings nothing up and takes nothing down. */
function useLasts(on: boolean, ms: number) {
  const [lasts, setLasts] = useState(false)
  useEffect(() => {
    if (!on) return setLasts(false)
    const t = setTimeout(() => setLasts(true), ms)
    return () => clearTimeout(t)
  }, [on, ms])
  return on && lasts
}
const SHUT = 'demido.doing'
/** What Demido does, in a corner of the desktop, for the layouts with no part of their own that always shows it. It can be
    made small, and stays so: how many things there are is still said. It lies over no window: where one is, Demido's mark
    says how many there are, and its window lists them. That window open, or the home screen in sight, they are there already. */
export function NowCard({ home }: { home: boolean }) {
  const list = useDoing()
  const [shut, setShut] = useState(() => localStorage.getItem(SHUT) === 'small')
  const { side } = useLayout()
  const rem = useSetting<number>('appearance.textSize', 100) / 100 * 16
  const high = (shut ? 2 : 2.5 + 3.75 * Math.min(list.length, 3) + (list.length > 3 ? 1.75 : 0)) * rem, wide = (shut ? 16 : 20) * rem
  const under = useDesk((s) => s.wins.some((w) => !w.minimized && !w.out && w.y + w.h > s.area.h - high - 2 * gap() && (side === 'right' ? w.x + w.w > s.area.w - wide - 2 * gap() : w.x < wide + 2 * gap())))
  const lasts = useLasts(list.length > 0, 800)
  const talks = useTalk((s) => s.open)
  const bare = useDeskEmpty()
  if (!lasts || under || talks || (home && bare)) return null
  const waits = list.some((w) => w.waits)
  const fold = () => { setShut(!shut); localStorage.setItem(SHUT, shut ? '' : 'small') }
  return (
    <section className="me-now" aria-label="What Demido is doing" data-shut={shut ? '' : undefined}>
      {!shut && <Doing />}
      <button type="button" className="me-now__fold" aria-expanded={!shut} onClick={fold}>
        <Glyph name={waits ? 'task-needs-input' : 'task-running'} busy={!waits} tone={waits ? 'caution' : 'live'} />{list.length === 1 ? 'One thing at work' : `${list.length} things at work`}{waits ? ', waiting for you' : ''}<Icon icon={shut ? ChevronUp : ChevronDown} size="sm" />
      </button>
    </section>
  )
}
/** What waits for the person, the first few. Two that would read the same say which account each is in, or which app where
    the accounts are called the same. */
export function Needs({ of, most, inAll = 0 }: { of: Need[]; most: number; /** How many there are, where the rest is to be told. */ inAll?: number }) {
  const said = (n: Need) => `${n.kind}\n${n.title}\n${n.text}`
  const rest = inAll - Math.min(most, of.length)
  const rows = of.slice(0, most).map((n) => {
    const same = of.filter((x) => said(x) === said(n)), app = SERVICES.find((s) => s.id === n.service)?.name
    const among = same.length < 2 ? null : same.filter((x) => x.account === n.account).length > 1 && app ? app : n.account
    return <NeedRow key={`${n.kind}${n.of}${n.chat ?? ''}`} n={n} among={among} />
  })
  return <>{rows}{rest > 0 && <p className="me-rest">{rest} more in your chats, your mail and your sessions</p>}</>
}
function NeedRow({ n, among }: { n: Need; among?: string | null }) {
  const lead = n.kind === 'mail' ? <Icon icon={Mail} size="sm" /> : n.kind === 'chat' ? <Icon icon={SERVICES.find((s) => s.id === n.service)?.icon ?? MessageCircle} size="sm" /> : <Glyph name="task-needs-input" tone="caution" />
  return (
    <button type="button" className="me-need" onClick={() => open(pathOf(n))}>
      <span className="me-need__lead">{lead}</span>
      <span className="me-need__text"><b>{n.title}</b><small>{among && `${among} · `}{n.kind === 'mail' && n.count > 1 ? `${n.text}, and ${n.count - 1} more` : n.text || (n.kind === 'chat' ? 'A message' : '')}</small></span>
      {n.kind === 'chat' && n.count > 1 && <span className="me-need__n">{n.count > 99 ? '99+' : n.count}</span>}
    </button>
  )
}

/* ───────── the three places ───────── */

/** Demido's mark at the top of the dock: opens and closes the small window. */
export function DockMark({ side }: { side: 'top' | 'right' | 'bottom' | 'left' }) {
  const shown = useTalk((s) => s.open)
  const mood = useMood()
  const doing = useDoing().length, n = useLasts(doing > 0, 800) ? doing : 0
  const how = n ? `${n === 1 ? 'One thing' : `${n} things`} at work${mood === 'waiting' ? ', waiting for you' : ''}` : MOOD[mood]
  return (
    <Tip side={side} label={`Ask Demido (Ctrl+J) · ${how}`}>
      <button type="button" className="dock__me" aria-label={`Ask Demido. ${how}`} aria-expanded={shown} onClick={pressTalk}><Orb />{n > 0 && <span className="dock__n">{n > 99 ? '99+' : n}</span>}</button>
    </Tip>
  )
}

/** The side layout's panel: how Demido is, what it does, what waits, and the talk. */
export function Panel({ home }: { home: boolean }) {
  const now = useNow((s) => s.now)
  const mood = useMood()
  const apart = useAsking((s) => s.apart)
  const talking = useTalk((s) => Boolean(s.session && s.open)) && !apart
  const slim = useSlim()
  const empty = useDeskEmpty()
  // The home screen says what waits for the person already.
  const needs = home && empty ? [] : (now?.needs ?? [])
  return (
    <aside className="me-panel" aria-label="Demido" onKeyDown={(e) => { if (e.key === 'Escape' && slim) showPanel(false) }}>
      <header className="me-panel__head" data-small={talking ? '' : undefined}><Orb size={talking ? '2.25rem' : '4.5rem'} /><b>{MOOD[mood]}</b><span className="me-panel__acts"><TalkActs />{!apart && <Tip label="The talk in a window of its own"><Button variant="ghost" size="sm" iconOnly aria-label="The talk in a window of its own" onClick={() => useAsking.setState({ apart: true })}><Icon icon={PictureInPicture2} size="sm" /></Button></Tip>}<Tip label="Hide the panel"><Button variant="ghost" size="sm" iconOnly aria-label="Hide the panel" onClick={() => showPanel(false)}><Icon icon={PanelRightClose} size="sm" /></Button></Tip></span></header>
      <div className="me-panel__body">
        {Boolean(now?.working.length) && <Doing />}
        {needs.length > 0 && <section><h2 className="desk-label">Needs you<span>{now!.needs_in_all}</span></h2><Needs of={needs} most={talking ? 2 : 6} inAll={now!.needs_in_all} /></section>}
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
  return <time className="desk-clock" dateTime={now.toISOString()}>{clock(now.getTime())}</time>
}
/** Whether the core has answered and let this browser in: until then there is nobody to ask. */
export const useHasCore = () => useSettings((s) => Object.keys(s.core).length > 0)
