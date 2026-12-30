/* Sessions: the conversations the core keeps, and saying something in one.

   The core runs every turn. This store hands over what was written, and then follows the core's news: the
   answer's words as they arrive (`message.delta`, told several times a second), and its end. Because it
   follows the news and not its own requests, an answer started somewhere else (the command line, another
   window) appears here too, as it is written. */
import { phaseOf, type PhaseNow } from './phase'
import { useEffect } from 'react'
import { create } from 'zustand'
import { announce, firstSentence } from './announce'
import { coreGet, coreSend, isGone, onCoreEvent, onMissed } from './core'
import { draftNames, dropDraft } from './drafts'
import { dropDraftsOf } from './session-files'
import { LiveText, type Writing } from './live'
import { inOrder, outdated } from './read'
import { toast } from './toasts'

/** `cost_usd`: what the answer cost at a provider, with everything asked for it; absent for a model on this computer. `cost_exact`: the provider's own figure, or Demido's count from tokens and prices. */
export interface CoreTimings { reused: number; read: number; written: number; per_second: number; took_ms: number; cost_usd?: number; cost_exact?: boolean }
/** One use of a tool. `waiting`: for the person's yes. `refused`: the request could not be used, or the person said no; nothing ran.
    `change`: the id of the change it made to a file, for undoing it. */
export interface CoreStep { tool: string; args: Record<string, unknown>; result: string; state: 'running' | 'waiting' | 'done' | 'failed' | 'refused'; took_ms: number; change?: string | null; output?: string | null; artifact?: { id: string; name: string; n: number } | null; model_chose?: 'go' | 'ask' | null; picture?: string | null; page?: { address: string; title: string } | null; /** How it is undone, when it changed something outside the folder: an app, a schedule, the wallpaper… */ undo?: Record<string, unknown> | null; undone_at?: number | null }
export type Level = 'cautious' | 'balanced' | 'smart' | 'autonomous'
/** A use of a tool that is waiting for the person's yes. Every word of it is made by the core from the request, none by the model. */
/** A plan waiting for the person's yes (DECISIONS L26): its tasks, to Go with as they are left, or cancel. */
export interface PlanProposal { session_id: string; message_id: string; steps: string[]; asked_at: number }

export interface PermissionRequest { id: string; session_id: string; message_id: string; tool: string; args: Record<string, unknown>; reach: 'nothing' | 'reads' | 'changes' | 'runs' | 'network' | 'mail' | 'chats' | 'sends' | 'schedules' | 'looks' | 'apps' | 'signins' | 'outside'; what: string; why: string; once_only?: boolean; asked_at: number }
/** A change a tool made to a file in the session's folder. `created`: the change made the file, so undoing removes it.
    `whole_folder`: it is everything a program did; the folder was saved before the program ran, and undoing puts the whole folder back. */
export interface CoreChange { id: string; session_id: string; message_id: string; path: string; created: boolean; whole_folder?: boolean; undone_at: number | null; created_at: number; diff_stat?: string | null }
/** The sandbox the core's computer has for the programs a model runs. `kind` is `none` when it has none, and `why_not` says why. */
export interface Sandbox { kind: string; program: string | null; why_not: string | null; can_set_up?: boolean }
/** One task of work that was split into steps. `parent_id` is set for a sub-task. */
/** `kind`, `model`, `chosen_by`, `fresh`, `note`: who did a task of a plan, and how (DECISIONS O16 to O23). */
export interface CoreTask { id: string; session_id: string; message_id: string; parent_id: string | null; position: number; title: string; state: 'pending' | 'running' | 'done' | 'failed' | 'stopped'; result: string | null; steps: CoreStep[]; kind?: 'copying' | 'thinking' | null; model?: string | null; chosen_by?: 'person' | 'pictures' | 'model' | 'rule' | 'session' | null; fresh?: boolean; note?: string | null; created_at: number; updated_at: number }
/** A model agents may use (O18), as a model is told it. */
export interface AgentMember { id: string; label: string; takes_images: boolean; loaded: boolean; elsewhere: boolean }
export const agentRoster = () => coreGet<AgentMember[]>('/agents/roster')
/** A picture a person gave with a message (DECISIONS L27). `described`: what a model that sees wrote of it, for a session's
    model that cannot see (L37). */
export interface CorePicture { id: string; mime: string; size: number; described?: { by: string; text: string; at: number } | null }
export interface CoreMessage { id: string; session_id: string; seq: number; role: 'user' | 'assistant' | 'session'; content: string; thought: string | null; state: 'done' | 'answering' | 'stopped' | 'failed'; problem: string | null; model: string | null; timings: CoreTimings | null; steps: CoreStep[]; pictures?: CorePicture[]; created_at: number; pinned?: boolean }
/** `thinking`: off, on, or one of the model's own levels. */
/** `account`: the account at its model's provider it goes through; null or missing, the provider's default. */
export interface CoreSession { id: string; title: string; tags?: string[]; group_id?: string | null; pinned?: boolean; title_by?: 'first' | 'model' | 'person' | 'given' | null; model: string; thinking: string; folder?: string | null; permission?: Level; account?: string | null; created_at: number; updated_at: number; messages: number; artifacts?: number; schedule_id?: string | null; character_id?: string | null; agent_model?: string | null; last?: LastSaid | null }
/** The last message of a session, in one short line; why it failed, for one that failed before a word of it came. */
export interface LastSaid { role: CoreMessage['role']; state: CoreMessage['state']; text: string }
/** A group of the person's (DECISIONS S1). `open`: its sessions are shown under it. */
export interface CoreGroup { id: string; name: string; open: boolean; position: number }
/** A session a search found (DECISIONS S12): by its name, tags or group (`by_name`), or by what was said in it. */
export interface FoundSession { session: string; by_name: boolean; said: { message: string; seq: number; role: CoreMessage['role']; before: string; hit: string; after: string }[]; messages: number }
/** Naming the older sessions: how far it is, or (not running) how many a model has not named yet. */
export interface Naming { running: boolean; done: number; of: number }
/** An account of the older part of a session. The model is given it in place of the messages up to `upto_seq`. */
export interface CoreSummary { id: string; session_id: string; upto_seq: number; content: string; why: 'asked' | 'auto' | 'overflow'; tokens_before: number; created_at: number }
/** How much of what the model can hold a session is using, in tokens. */
export interface ContextUse { used: number; limit: number; compact_at: number; auto: boolean }
/** `thinking_choices`: what thinking can be set to besides off. Empty: the model does not think. null: not known until it has been loaded once. */
/** `tasks` and `tools_told` are missing when the core is older than this window: a window may be newer than the server it talks to. */
/** What the person sent while the model worked (DECISIONS L25), waiting to be said. `now`: asked for at once, the
    answer is being stopped for it. `held`: the answer before it was stopped or failed, so it waits for the person. */
export interface CoreQueued { id: string; session_id: string; content: string; plan: boolean; pictures: string[]; now: boolean; held: boolean; created_at: number }
export interface SessionDetail { session: CoreSession; messages: CoreMessage[]; instructions: string; answering: boolean; thinking_choices: string[] | null; summaries: CoreSummary[]; context: ContextUse; tasks?: CoreTask[]; tools_told?: string | null; asking?: PermissionRequest | null; plan?: PlanProposal | null; need_not_ask?: string[]; changes?: CoreChange[]; sandbox?: Sandbox; queued?: CoreQueued[] }

interface Real {
  /** `null` until the core has answered. */
  list: CoreSession[] | null
  groups: CoreGroup[]
  naming: Naming
  /** The sessions that were opened, with everything said in them. */
  open: Record<string, SessionDetail>
  /** The open sessions whose last reading failed, and why. What was read before is still shown. */
  unread: Record<string, string>
  /** The answers being written right now, by message id: the words that have arrived so far. */
  writing: Record<string, Writing>
  /** What the answers being written have done so far, by message id: the tools used, the tasks and how they stand. */
  working: Record<string, { steps?: CoreStep[]; tasks?: CoreTask[]; phase?: PhaseNow }>
  /** The sessions whose older part is being written up right now. */
  shortening: Record<string, boolean>
  /** Messages whose pictures a model that sees is describing right now (L37), by message id: that model. */
  describing: Record<string, string>
  error: string | null
}

export const useReal = create<Real>(() => ({ list: null, groups: [], naming: { running: false, done: 0, of: 0 }, open: {}, unread: {}, writing: {}, working: {}, shortening: {}, describing: {}, error: null }))
const set = useReal.setState
const get = useReal.getState

export function readSessions(): Promise<void> {
  return inOrder('sessions', () => coreGet<CoreSession[]>('/sessions'), (list) => {
    // A session that is open has its name, its tags and its group from here too: a model may have given them since.
    const open = { ...get().open }
    for (const s of list) if (open[s.id]) open[s.id] = { ...open[s.id], session: { ...open[s.id].session, title: s.title, tags: s.tags, group_id: s.group_id, pinned: s.pinned, title_by: s.title_by } }
    set({ list, open, error: null })
  }, (e) => set({ error: e.message }))
}

/** The groups, and how naming the older sessions stands. A core older than this window has neither. */
async function readGroups() {
  await inOrder('sessions/groups', () => Promise.all([coreGet<CoreGroup[]>('/sessions/groups').catch(() => get().groups), coreGet<Naming>('/sessions/naming').catch(() => get().naming)]),
    ([groups, naming]) => set({ groups, naming }), () => {})
}

/** The sessions a search finds. `inside`: what was said is read too, which is slower. */
export const findSessions = (q: string, inside: boolean) => coreGet<FoundSession[]>(`/sessions/search?q=${encodeURIComponent(q)}&inside=${inside}`)

export async function newGroup(name: string): Promise<CoreGroup | null> {
  try {
    const made = await coreSend<CoreGroup>('POST', '/sessions/groups', { name })
    await readGroups()
    return made
  } catch (e) {
    toast(`No group was made. ${(e as Error).message}`, undefined, 'task-failed')
    return null
  }
}

export async function changeGroup(id: string, change: { name?: string; open?: boolean; position?: number }) {
  // Folding answers the press at once; the core is told after.
  if (change.open !== undefined) set({ groups: get().groups.map((g) => (g.id === id ? { ...g, open: change.open! } : g)) })
  await coreSend('PATCH', `/sessions/groups/${id}`, change).catch((e: Error) => toast(`Not changed. ${e.message}`, undefined, 'task-failed'))
  await readGroups()
}

/** Deletes a group; its sessions stay. With a way back: the group made again, with the sessions it had. */
export async function deleteGroup(id: string) {
  const group = get().groups.find((g) => g.id === id)
  const its = (get().list ?? []).filter((s) => s.group_id === id).map((s) => s.id)
  try {
    await coreSend('DELETE', `/sessions/groups/${id}`)
  } catch (e) {
    toast(`Not deleted. ${(e as Error).message}`, undefined, 'task-failed')
    return
  }
  await Promise.all([readSessions(), readGroups()])
  if (group) toast(`Deleted the group “${group.name}”. Its sessions stay.`, { label: 'Undo', run: () => void (async () => {
    const made = await newGroup(group.name)
    if (!made) return
    await changeGroup(made.id, { position: group.position })
    for (const s of its) await coreSend('PATCH', `/sessions/${s}`, { group: made.id }).catch(() => {})
    await readSessions()
  })() })
}

/** Has a model give a session a title and tags now, in place of those it has. */
export async function nameSession(id: string) {
  const before = get().list?.find((s) => s.id === id)
  try {
    const s = await coreSend<CoreSession>('POST', `/sessions/${id}/name`)
    await readSessions()
    toast(`Named “${s.title}”.`, before ? { label: 'Undo', run: () => void changeSession(id, { title: before.title, tags: before.tags ?? [] }) } : undefined, 'task-done')
  } catch (e) {
    toast(`Not named. ${(e as Error).message}`, undefined, 'task-failed')
  }
}

/** Has a model on this computer name and tag the older sessions, in the background; told as it goes. */
export async function nameOlder() {
  try {
    set({ naming: await coreSend<Naming>('POST', '/sessions/naming') })
  } catch (e) {
    toast((e as Error).message, undefined, 'task-failed')
  }
}
export async function stopNamingOlder() {
  await coreSend<Naming>('DELETE', '/sessions/naming').then((naming) => set({ naming }), (e: Error) => toast(e.message, undefined, 'task-failed'))
}

/** What a session's reading and its news are kept in order under. */
const orderOf = (id: string) => `session:${id}`

/** Changes an open session here, before the core's own word of it comes. */
function change(id: string, how: (at: SessionDetail) => SessionDetail) {
  outdated(orderOf(id))
  const at = get().open[id]
  if (at) set({ open: { ...get().open, [id]: how(at) } })
}

/** The new reading, with everything that did not change left as the very same value: what is drawn from it is then left
    alone too. A long conversation is read again at each turn of it, and nearly all of it is as it was. */
function keepSame(was: SessionDetail | undefined, now: SessionDetail): SessionDetail {
  if (!was) return now
  const same = <T,>(a: T, b: T) => (JSON.stringify(a) === JSON.stringify(b) ? a : b)
  const before = new Map(was.messages.map((m) => [m.id, m]))
  const kept = { ...now, messages: now.messages.map((m) => { const old = before.get(m.id); return old ? same(old, m) : m }) }
  for (const k of ['session', 'tasks', 'changes', 'summaries', 'queued', 'asking', 'plan', 'sandbox', 'context', 'thinking_choices'] as const) Object.assign(kept, { [k]: same(was[k], now[k]) })
  return kept
}

/** The answers being written, put together from the core's news of them. Read again when a piece is missing. */
const live = new LiveText((session) => void readSession(session))
/** The pieces that came since the screen was last drawn. A model writes faster than a screen shows. */
const pieces = new Map<string, Writing>()
/** The whole of an answer is drawn for each piece of it, so a long one is drawn less often. */
const drawEvery = (written: number) => Math.min(250, 33 + written / 200)
let drawn = 0
let drawing: ReturnType<typeof setTimeout> | null = null
/** Not by the page's own frames: a session moved out into a window of its own is seen while the page it is run from
    is hidden, and a hidden page has none. */
function drawPieces() {
  if (drawing) clearTimeout(drawing)
  drawing = null
  drawn = Date.now()
  if (!pieces.size) return
  set({ writing: { ...get().writing, ...Object.fromEntries(pieces) } })
  pieces.clear()
}
/** After news was missed, what an answer was last seen doing is old: the stored session says it. */
const missedWork = new Set<string>()

export function readSession(id: string): Promise<void> {
  return inOrder(orderOf(id), () => coreGet<SessionDetail>(`/sessions/${id}`), (detail) => {
    // Words that arrived for a message that is stored whole by now are no longer needed.
    const [writing, working, unread] = [{ ...get().writing }, { ...get().working }, { ...get().unread }]
    for (const m of detail.messages) {
      if (m.state !== 'answering') { live.done(m.id); pieces.delete(m.id); delete writing[m.id] }
      if (m.state !== 'answering' || missedWork.has(id)) delete working[m.id]
    }
    missedWork.delete(id)
    delete unread[id]
    const so_far = live.read((m) => pieces.get(m) ?? writing[m], detail)
    if (so_far) { pieces.delete(so_far.message); writing[so_far.message] = so_far.writing }
    const phase = phaseOf((detail as { writing?: unknown }).writing)
    if (so_far && phase) working[so_far.message] = { ...working[so_far.message], phase }
    set({ open: { ...get().open, [id]: keepSame(get().open[id], detail) }, writing, working, unread })
  }, (e) => {
    if (isGone(e)) { forgetSession(id); return }
    // It is there, and could not be read just now: what is on the screen stays, and the screen says that it may be old.
    set({ unread: { ...get().unread, [id]: e.message } })
  })
}

/** It was deleted, here or somewhere else. */
function forgetSession(id: string) {
  const [open, unread] = [{ ...get().open }, { ...get().unread }]
  delete open[id]
  delete unread[id]
  set({ open, unread })
  for (const name of [`session/${id}`, ...draftNames(`edit/${id}/`)]) dropDraft(name)
  dropDraftsOf(id)
}

/** How many places show each session right now. */
const shown = new Map<string, number>()
/** A session shown on the screen: read as it opens, and again after news was missed. */
export function useOpenSession(id: string | null): SessionDetail | undefined {
  useEffect(() => {
    if (!id) return
    shown.set(id, (shown.get(id) ?? 0) + 1)
    void readSession(id)
    return () => {
      const by = shown.get(id)! - 1
      if (by) shown.set(id, by)
      else shown.delete(id)
    }
  }, [id])
  return useReal((s) => (id ? s.open[id] : undefined))
}

/** Starts a session and returns its id, or null with the reason shown. */
export async function newSession(model?: string, character?: string): Promise<string | null> {
  try {
    const made = await coreSend<CoreSession>('POST', '/sessions', { ...(model ? { model } : {}), ...(character ? { character } : {}) })
    await readSessions()
    return made.id
  } catch (e) {
    toast(`No session was started. ${(e as Error).message}`, undefined, 'task-failed')
    return null
  }
}

/** Says something in a session. The answer follows as news. Returns false, with the reason shown, when it was refused.
    `plan`: the model first lists the steps of the request, and then does them one at a time, as tasks. */
export async function say(id: string, content: string, plan = false, pictures: string[] = []): Promise<boolean> {
  try {
    // Said from the window, where the person is there to say yes to a plan.
    const turn = await coreSend<{ said: CoreMessage; answer: CoreMessage }>('POST', `/sessions/${id}/messages`, { content, plan, watched: true, pictures })
    // Shown at once, without waiting for the news to come round.
    change(id, (at) => (at.messages.some((m) => m.id === turn.said.id) ? at : { ...at, answering: true, messages: [...at.messages, turn.said, turn.answer] }))
    return true
  } catch (e) {
    toast(`Not sent. ${(e as Error).message}`, undefined, 'task-failed')
    return false
  }
}

/** Sends something while the model works (DECISIONS L25): it waits under the answer and is said when the answer comes
    to its end. Returns false, with the reason shown, when it was refused. */
export async function queueMessage(id: string, content: string, plan = false, pictures: string[] = []): Promise<boolean> {
  try {
    const kept = await coreSend<CoreQueued>('POST', `/sessions/${id}/queued`, { content, plan, pictures })
    change(id, (at) => ((at.queued ?? []).some((q) => q.id === kept.id) ? at : { ...at, queued: [...(at.queued ?? []), kept] }))
    return true
  } catch (e) {
    toast(`Not sent. ${(e as Error).message}`, undefined, 'task-failed')
    return false
  }
}

/** Sends one that waits at once: the answer being written stops where it is, and this is said next. */
export async function sendNow(id: string, queued: string) {
  await coreSend('POST', `/sessions/${id}/queued/${queued}/now`).catch((e: Error) => toast(`Not sent. ${e.message}`, undefined, 'task-failed'))
}

/** Takes one that waits back, unsent: its words are given back, to put in the box again. */
export async function takeBack(id: string, queued: string): Promise<CoreQueued | null> {
  try {
    return await coreSend<CoreQueued>('DELETE', `/sessions/${id}/queued/${queued}`)
  } catch (e) {
    toast(`It could not be taken back. ${(e as Error).message}`, undefined, 'task-failed')
    return null
  }
}

/** Says one of the person's messages again, as it was or edited: it and everything after it go first. */
export async function sayAgain(id: string, message: string, content?: string): Promise<boolean> {
  try {
    await coreSend('POST', `/sessions/${id}/messages/${message}/again`, { content })
    await readSession(id)
    return true
  } catch (e) {
    toast(`Not sent. ${(e as Error).message}`, undefined, 'task-failed')
    return false
  }
}

export async function stopAnswer(id: string) {
  await coreSend('POST', `/sessions/${id}/stop`).catch((e: Error) => toast(e.message, undefined, 'task-failed'))
}

/** Makes a session shorter for the model: the older part is replaced by a short account. The messages stay. */
export async function makeShorter(id: string) {
  set({ shortening: { ...get().shortening, [id]: true } })
  try {
    await coreSend('POST', `/sessions/${id}/compact`)
  } catch (e) {
    toast(`Not made shorter. ${(e as Error).message}`, undefined, 'task-failed')
  }
  const shortening = { ...get().shortening }
  delete shortening[id]
  set({ shortening })
  await readSession(id)
}

/** Ends the thought the model is in, so that it goes on to its answer. */
export async function answerNow(id: string) {
  await coreSend('POST', `/sessions/${id}/answer-now`).catch((e: Error) => toast(e.message, undefined, 'task-failed'))
}

/** The person's answer to a use of a tool that is waiting: yes this once, yes for the rest of the session, or no. */
/** Keeps a picture for the next message of a session (DECISIONS L27): a PNG, JPEG, WebP or GIF of at most 5 MB.
    Throws with the core's own words when it refuses. */
export async function keepPicture(id: string, file: Blob): Promise<CorePicture> {
  const res = await fetch(`/api/v1/sessions/${encodeURIComponent(id)}/pictures`, { method: 'POST', headers: { accept: 'application/json', 'content-type': 'application/octet-stream' }, body: file })
  const answer = await res.json().catch(() => null)
  if (!res.ok) throw new Error(answer?.error?.message ?? `The core answered ${res.status}.`)
  return answer as CorePicture
}

/** Where a picture given with a message of a session is served. */
export const pictureUrl = (session: string, picture: string) => `/api/v1/sessions/${encodeURIComponent(session)}/pictures/${encodeURIComponent(picture)}`

/** Answers the plan waiting in a session: Go with its tasks as they are left, or (`null`) cancel the answer. */
export async function answerPlan(id: string, steps: string[] | null, models?: (string | null)[]): Promise<boolean> {
  try {
    await coreSend('POST', `/sessions/${id}/plan`, { steps, models })
    await readSession(id)
    return true
  } catch (e) {
    toast((e as Error).message, undefined, 'task-failed')
    return false
  }
}

export async function answerPermission(id: string, request: string, said: 'once' | 'session' | 'no') {
  try {
    await coreSend('POST', `/sessions/${id}/permissions/${request}`, { said })
  } catch (e) {
    toast((e as Error).message, undefined, 'task-failed')
  }
  await readSession(id)
}

/** Undoes a change a tool made to a file: what the file held before is put back. */
/** What a change changed, as a unified diff. Throws with the core's own words when it is not kept. */
/** Does one task of the last answer again, by itself, with what the person says was wrong (DECISIONS L33); the answer
    is then written anew, and comes as news. */
export async function taskAgain(id: string, task: string, said: string): Promise<boolean> {
  try {
    await coreSend('POST', `/sessions/${id}/tasks/${task}/again`, { said })
    await readSession(id)
    return true
  } catch (e) {
    toast(`Not done again. ${(e as Error).message}`, undefined, 'task-failed')
    return false
  }
}

/** Pins a message, or lets it go (DECISIONS L32): a pinned one is given to the model word for word, however short
    the conversation is made. */
export async function pinMessage(id: string, message: string, pinned: boolean): Promise<boolean> {
  try {
    const m = await coreSend<CoreMessage>('PUT', `/sessions/${id}/messages/${message}/pin`, { pinned })
    change(id, (at) => ({ ...at, messages: at.messages.map((x) => (x.id === m.id ? { ...x, pinned: m.pinned } : x)) }))
    return true
  } catch (e) {
    toast(`Not ${pinned ? 'pinned' : 'let go'}. ${(e as Error).message}`, undefined, 'task-failed')
    return false
  }
}

export async function changeDiff(id: string, change: string): Promise<string> {
  const res = await fetch(`/api/v1/sessions/${id}/changes/${change}/diff`)
  if (!res.ok) throw new Error((await res.json().catch(() => null))?.error?.message ?? `The core answered ${res.status}.`)
  return res.text()
}

/** One thing an answer changed outside the conversation, said by Demido (DECISIONS J15). `n`: its step, which Undo names. */
export interface Made { n: number; kind: string; said: string; can_undo: boolean; undone: boolean; why_not?: string }
export const madeBy = (session: string, message: string) => coreGet<Made[]>(`/sessions/${encodeURIComponent(session)}/messages/${encodeURIComponent(message)}/made`)
/** Undoes one of them; the list as it is after, or nothing when it could not be undone (a toast says why). */
export async function undoMade(session: string, message: string, n: number): Promise<Made[] | null> {
  try {
    const after = await coreSend<Made[]>('POST', `/sessions/${encodeURIComponent(session)}/messages/${encodeURIComponent(message)}/made/${n}/undo`)
    const done = after.find((x) => x.n === n)
    toast(done ? `Undone: ${done.said}.` : 'Undone.', undefined, 'task-done')
    void readSession(session)
    return after
  } catch (e) {
    toast(`Not undone. ${(e as Error).message}`, undefined, 'task-failed')
    return null
  }
}

export async function undoChange(id: string, change: string) {
  try {
    const undone = await coreSend<CoreChange>('POST', `/sessions/${id}/changes/${change}/undo`)
    toast(undone.whole_folder ? 'Put the folder back as it was before that command.' : undone.created ? `Removed ${undone.path}: the change had created it.` : `Put ${undone.path} back as it was.`)
  } catch (e) {
    toast(`Not undone. ${(e as Error).message}`, undefined, 'task-failed')
  }
  await readSession(id)
}

/** `folder`: a full path on the computer the core runs on; an empty text takes the folder away. `account`: an
    account's id at the model's provider; an empty text, the provider's default. */
export async function changeSession(id: string, change: { title?: string; model?: string; thinking?: string; folder?: string; permission?: Level; account?: string; character?: string; agent_model?: string; tags?: string[]; group?: string; pinned?: boolean }) {
  try {
    await coreSend('PATCH', `/sessions/${id}`, change)
    await Promise.all([readSessions(), readSession(id)])
  } catch (e) {
    toast(`Not changed. ${(e as Error).message}`, undefined, 'task-failed')
  }
}

/** Sets up the sandbox where the person can (Windows: Windows asks for an administrator first, on the core's
    computer), then reads the session again to show it. */
export async function setUpSandbox(id: string): Promise<Sandbox | null> {
  try {
    const made = await coreSend<Sandbox>('POST', '/sandbox/set-up')
    await readSession(id)
    toast(made.kind !== 'none' ? 'The sandbox is set up: programs now run in it.' : made.why_not ?? 'The sandbox could not be set up.', undefined, made.kind !== 'none' ? 'task-done' : 'task-failed')
    return made
  } catch (e) {
    toast(`Not set up. ${(e as Error).message}`, undefined, 'task-failed')
    return null
  }
}

export async function deleteSession(id: string) {
  try {
    await coreSend('DELETE', `/sessions/${id}`)
    forgetSession(id)
    outdated('sessions')
    await readSessions()
  } catch (e) {
    toast(`Not deleted. ${(e as Error).message}`, undefined, 'task-failed')
  }
}

/** An answer on the screen came to its end: said to who listens to the window instead of looking at it. */
function sayEnded(kind: string, session: string, message: string) {
  if (!shown.has(session)) return
  const m = get().open[session]?.messages.find((x) => x.id === message)
  if (kind === 'message.done') announce(`Answer ready. ${firstSentence(m?.content ?? '')}`.trim())
  else if (kind === 'message.failed') announce(`The answer failed. ${m?.problem ?? ''}`.trim())
  else announce('The answer stopped.')
}

let started = false
/** Called once, when a core is found. */
export function startSessions() {
  if (started) return
  started = true
  void readSessions()
  void readGroups()
  onCoreEvent('session.groups', () => void readGroups())
  onCoreEvent('sessions.naming', (e) => {
    if (e.data.running) { set({ naming: { running: true, done: Number(e.data.done), of: Number(e.data.of) } }); return }
    if (e.data.problem) toast(`Naming the older sessions stopped. ${String(e.data.problem)}`, undefined, 'task-failed')
    void readGroups()
  })
  for (const kind of ['session.created', 'session.deleted', 'session.changed', 'session.artifact_kept']) onCoreEvent(kind, () => void readSessions())
  onCoreEvent('message.delta', (e) => {
    const id = String(e.data.message)
    pieces.set(id, live.add(pieces.get(id) ?? get().writing[id], id, e.subject, e.data))
    const since = Date.now() - drawn
    const every = drawEvery(pieces.get(id)!.text.length)
    if (since >= every) drawPieces()
    else drawing ??= setTimeout(drawPieces, every - since)
  })
  // What an answer is doing before it is written: the tools it uses, and its tasks as they are done.
  onCoreEvent('message.steps', (e) => {
    const id = String(e.data.message)
    set({ working: { ...get().working, [id]: { ...get().working[id], steps: e.data.steps as CoreStep[] } } })
  })
  // What an answer cost, once its provider said it: put right where it stands.
  onCoreEvent('message.cost', (e) => {
    const at = e.subject ? get().open[e.subject] : undefined
    if (!e.subject || !at) return
    const [id, cost] = [String(e.data.message), { cost_usd: Number(e.data.cost_usd), cost_exact: e.data.cost_exact === true }]
    change(e.subject, (now) => ({ ...now, messages: now.messages.map((m) => (m.id === id && m.timings ? { ...m, timings: { ...m.timings, ...cost } } : m)) }))
  })
  onCoreEvent('message.phase', (e) => {
    const [id, phase] = [String(e.data.message), phaseOf(e.data)]
    if (phase) set({ working: { ...get().working, [id]: { ...get().working[id], phase } } })
  })
  onCoreEvent('message.tasks', (e) => {
    const id = String(e.data.message)
    set({ working: { ...get().working, [id]: { ...get().working[id], tasks: e.data.tasks as CoreTask[] } } })
  })
  // A use of a tool is waiting for the person, or was answered; a change was undone.
  onCoreEvent('permission.asked', (e) => {
    if (e.subject) change(e.subject, (at) => ({ ...at, asking: e.data as unknown as PermissionRequest }))
  })
  // What waits to be said changed: sent, taken back, held, or a new one.
  onCoreEvent('message.queued', (e) => {
    if (e.subject) change(e.subject, (at) => ({ ...at, queued: e.data.queued as CoreQueued[] }))
  })
  onCoreEvent('message.queue_failed', (e) => toast(`A message waiting to be sent could not be sent. ${String(e.data.problem ?? '')} It waits for you.`, undefined, 'task-failed'))
  for (const kind of ['permission.answered', 'plan.proposed', 'plan.answered', 'change.undone', 'session.message']) onCoreEvent(kind, (e) => { if (e.subject && get().open[e.subject]) void readSession(e.subject) })
  // Something was said, or an answer ended: the stored conversation is the truth again.
  // The older part of a session is being written up (by itself, before an answer, or because someone asked).
  onCoreEvent('session.compacting', (e) => { if (e.subject) set({ shortening: { ...get().shortening, [e.subject]: true } }) })
  onCoreEvent('session.compacted', (e) => {
    if (!e.subject) return
    const shortening = { ...get().shortening }
    delete shortening[e.subject]
    set({ shortening })
    if (get().open[e.subject]) void readSession(e.subject)
  })
  // A picture described for a model that cannot see (L37): who is looking at it, then their words on the message.
  onCoreEvent('message.describing', (e) => {
    if (e.data.message && e.data.by) set({ describing: { ...get().describing, [String(e.data.message)]: String(e.data.by) } })
  })
  onCoreEvent('message.described', (e) => {
    const describing = { ...get().describing }
    delete describing[String(e.data.message)]
    set({ describing })
    if (e.data.problem) toast(`The picture was not described. ${String(e.data.problem)}`, undefined, 'task-failed')
    if (e.subject && get().open[e.subject]) void readSession(e.subject)
  })
  for (const kind of ['message.added', 'message.again', 'message.done', 'message.stopped', 'message.failed'])
    onCoreEvent(kind, (e) => {
      void readSessions()
      if (e.subject && get().open[e.subject]) void readSession(e.subject).then(() => { if (kind !== 'message.added' && kind !== 'message.again') sayEnded(kind, e.subject!, String(e.data.message)) })
    })
  // News was missed. The sessions on the screen are read again; of the others nothing old is kept.
  onMissed(() => {
    void readSessions()
    void readGroups()
    const open = { ...get().open }
    for (const id of Object.keys(open)) {
      if (!shown.has(id)) { delete open[id]; continue }
      missedWork.add(id)
      void readSession(id)
    }
    set({ open, shortening: {}, describing: {} })
  })
}
