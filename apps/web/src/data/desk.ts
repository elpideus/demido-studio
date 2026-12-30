/* What the desktop itself shows (DECISIONS I27, I28): what Demido is doing now, what waits for the person, what to go
   on with; and the quick talk with Demido from anywhere on the desktop, which is a session like any other. */
import { askAbout, askModel, readsThings, type Thing } from './about'
import { phaseOf, type PhaseNow } from './phase'
import { create } from 'zustand'
import { coreGet, onCoreEvent, onMissed } from './core'
import { back, draftOf, dropDraft, setDraft, under } from './drafts'
import { firstModel, nobodyAnswers } from './model-choices'
import { newSession, queueMessage, readSession, say, stopAnswer, useReal, type CoreStep } from './real-sessions'
import { useSettings } from './settings'
import { toast } from './toasts'

export interface Working { session: string; title: string; model: string; waits: boolean }
export interface Need { kind: 'permission' | 'plan' | 'mail' | 'chat'; of: string; chat: string | null; service: string | null; /** The account a mail or a chat is in, by its name. */ account?: string | null; /** The newest message of a mail, to open that very one. */ folder?: string | null; uid?: number | null; title: string; text: string; count: number; at: number }
export interface Recent { session: string; title: string; at: number; answering: boolean }
export interface DeskNow { working: Working[]; needs: Need[]; needs_in_all: number; unread: Record<string, number>; recent: Recent[] }

/** `now`: null until the core has answered. `doing`: what each session being answered does this moment, by its id. */
export const useNow = create<{ now: DeskNow | null; failed: boolean; doing: Record<string, CoreStep>; phase: Record<string, PhaseNow> }>(() => ({ now: null, failed: false, doing: {}, phase: {} }))

async function read() {
  try {
    const now = await coreGet<DeskNow>('/desk')
    const { doing, phase } = useNow.getState()
    const alive = <T,>(of: Record<string, T>) => Object.fromEntries(Object.entries(of).filter(([id]) => now.working.some((w) => w.session === id)))
    useNow.setState({ now, failed: false, doing: alive(doing), phase: alive(phase) })
  } catch { useNow.setState({ failed: true }) }
}
let later: ReturnType<typeof setTimeout> | null = null
/** Read again, once for many pieces of news that come together. */
const again = () => { later ??= setTimeout(() => { later = null; void read() }, 250) }

let watching = false
export function watchNow() {
  if (watching) return
  const start = () => {
    if (watching || !Object.keys(useSettings.getState().core).length) return
    watching = true
    void read()
    for (const kind of [
      'session.created', 'session.deleted', 'session.changed', 'message.added', 'message.again', 'message.done', 'message.stopped', 'message.failed',
      'permission.asked', 'permission.answered', 'plan.proposed', 'plan.answered', 'linked.message', 'linked.sent', 'linked.chats', 'linked.changed', 'linked.linked', 'linked.removed', 'email.marked', 'email.moved', 'email.deleted', 'email.came', 'email.counted', 'email.snoozed', 'email.back', 'email.ruled', 'email.account.removed',
    ]) onCoreEvent(kind, again)
    onMissed(again)
    onCoreEvent('message.steps', (e) => {
      const steps = (e.data.steps ?? []) as CoreStep[]
      const step = [...steps].reverse().find((s) => s.state === 'running' || s.state === 'waiting') ?? steps[steps.length - 1]
      if (e.subject && step) useNow.setState((s) => ({ doing: { ...s.doing, [e.subject!]: step } }))
    })
    onCoreEvent('message.phase', (e) => {
      const phase = phaseOf(e.data)
      if (e.subject && phase) useNow.setState((s) => ({ phase: { ...s.phase, [e.subject!]: phase } }))
    })
    document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'visible') again() })
    // What no news tells of (a day that turned): looked at again now and then, from what the core already has.
    setInterval(() => { if (document.visibilityState === 'visible') again() }, 60_000)
  }
  useSettings.subscribe(start)
  start()
}

/* ───────── the quick talk ───────── */

/** `model`: who answers the next new talk, where the person chose for that one. `session`: the session this talk is, once something was said. `open`: whether its answer is shown. `along`: what the
    person takes along with the next question, a press of theirs (DECISIONS I46). */
export const useTalk = create<{ session: string | null; model: string | null; open: boolean; sending: boolean; along: Thing | null }>(() => ({ session: null, model: null, open: false, sending: false, along: null }))
/** The name what is being written to Demido is kept under (drafts.ts): the same words wherever the box is (the dock's
    window, the bar, the panel, the home screen), until they are sent. */
export const ASKED = 'ask-demido'

/** Says something to Demido, in the talk that is open or in a new session: these words (the launcher's), or what is in
    the box, which is empty from then on. What could not be sent is back in the box; with no model to answer it is not sent,
    and the talk says what to do first. */
export async function ask(words?: string): Promise<void> {
  const text = (words ?? draftOf(ASKED, '')).trim()
  if (!text) return
  if (useTalk.getState().sending) {
    if (words !== undefined) setDraft(ASKED, '', (s) => under(s, text))
    return
  }
  if (nobodyAnswers()) {
    if (words !== undefined) setDraft(ASKED, '', (s) => under(s, text))
    useTalk.setState({ open: true })
    return
  }
  if (words === undefined) dropDraft(ASKED)
  useTalk.setState({ sending: true, open: true })
  let sent = false
  try {
    const { along, model } = useTalk.getState()
    if (along && words === undefined) {
      // A question about something is a talk of its own: the core makes it, with the thing shown to its model.
      try {
        const about = await askAbout(along.about, text, model && readsThings(model) ? model : askModel())
        useTalk.setState({ session: about, along: null, model: null })
        sent = true
      } catch (e) { toast(`Not asked. ${(e as Error).message}`, undefined, 'task-failed') }
      return
    }
    let id = useTalk.getState().session
    if (id && !useReal.getState().list?.some((s) => s.id === id)) id = null
    id ??= await newSession(model ?? firstModel())
    if (!id) return
    useTalk.setState({ session: id, model: null })
    if (!useReal.getState().open[id]) await readSession(id)
    // While an answer is written, what is said next waits for its end.
    sent = await (useReal.getState().open[id]?.answering ? queueMessage : say)(id, text)
  } finally {
    useTalk.setState({ sending: false })
    if (!sent) setDraft(ASKED, '', (since) => back(text, since))
  }
}
export const stopTalk = () => { const id = useTalk.getState().session; if (id) void stopAnswer(id) }
/** A talk of its own from here on; the one before stays in Sessions. */
export const newTalk = () => useTalk.setState({ session: null, along: null, model: null })
