/* The core behind the window: `demido serve`, on this computer or another. Every screen shows what the core has, and
   this file is the one place that talks to it.

   The API is described by the core itself at /api/v1/openapi.json. What a screen shows of the core's is read
   through data/read.ts, which keeps the answers in order. */
import { useEffect } from 'react'
import { create } from 'zustand'
import { MISSED } from './live'

export interface CoreGpu { vendor: string; name: string; vram_gb: number | null; vram_used_gb: number | null; shares_memory: boolean; driver: string | null; cuda: string | null; found_by: string }
export interface CoreBuild { id: string; name: string; file: string; why: string }
export interface CoreSystem {
  os: { name: string; version: string; kernel: string; arch: string; family: string }
  cpu: { model: string; threads: number; cores: number | null; features: string[] }
  memory: { total_gb: number; available_gb: number }
  gpus: CoreGpu[]
  runtime: { runtime: string; source: string; recommended: CoreBuild; others: CoreBuild[] }
}

/** How a setting is drawn and what it takes. The core declares it (core/crates/demido-core/src/settings.rs). */
export type CoreKind =
  | { type: 'switch' }
  | { type: 'select'; options: { value: string; label: string }[] }
  | { type: 'slider'; min: number; max: number; step: number; unit: string }
  | { type: 'text'; secret: boolean; code: boolean }
  | { type: 'colour' }
export interface CoreSettingDef { id: string; section: string; label: string; desc: string; details: string | null; kind: CoreKind; default: unknown; built: boolean }
export interface CoreSetting { def: CoreSettingDef; value: unknown; changed: boolean }
export interface CoreSection { id: string; title: string; lead: string | null }
export interface CoreSettings { sections: CoreSection[]; settings: CoreSetting[] }
/** A file as its publisher lists it. `sha256` is null when the publisher lists none. */
export interface CoreRemoteFile { name: string; url: string; size: number; sha256: string | null }
/** A model runtime on this computer. `version` is what it said when tried; `problem` is why it does not start. */
export interface CoreInstalled { id: string; runtime: string; build: string; backend: string; name: string; files: CoreRemoteFile[]; checked: boolean; server: string | null; version: string | null; problem: string | null; devices: string[]; caution: string | null; installed_at: number; size: number }
/** An installation under way. `step`: looking, downloading, unpacking, trying. Bytes over all files. */
export interface CoreProgress { id: string; name: string; step: string; file: string | null; done: number; total: number }
export interface CoreRuntimeStatus { runtime: string; folder: string; installed: CoreInstalled[]; installing: CoreProgress | null }
/** One build of the runtime that suits this computer. `extra`: files it may also need (NVIDIA's libraries). */
export interface CoreOffer { id: string; name: string; why: string; recommended: boolean; file: CoreRemoteFile; extra: CoreRemoteFile[]; size: number; extra_size: number; needs_extra: boolean }
/** `stale`: null normally. When the publisher could not be reached, why; the rest is then its last answer, as old as `asked_at` says. */
export interface CoreAvailable { runtime: string; release: string; build: string; offers: CoreOffer[]; asked_at: number; stale: string | null }
/** The desktop's look, as the core reads it on its own computer. `supported` is false where reading it is not built yet. */
export interface CoreAppearance { accent: string | null; source: string | null; supported: boolean }
/** One line of the core's log of what happened. `seq` is its number; `subject` is what it is about. */
export interface CoreEvent { seq: number; id: string; at: number; kind: string; subject: string | null; data: Record<string, unknown> }

/** A problem the core named: `code` is its word for it (`changed`: the file was written since it was opened;
    `not_found`: it is not there). `status` 0 and `unreachable`: the core did not answer at all. `retryAfterS`: asked
    again before that many seconds went by, it answers the same. */
export class CoreProblem extends Error {
  constructor(message: string, readonly code: string | null, readonly status: number, readonly retryAfterS: number | null = null) {
    super(message)
  }
}
/** The core itself said that this thing does not exist: not that it could not be asked. */
export const isGone = (e: unknown) => e instanceof CoreProblem && e.status === 404 && e.code === 'not_found'

/** What the core said when it refused. */
export async function problemOf(res: Response): Promise<CoreProblem> {
  const said = (await res.json().catch(() => null)) as { error?: { message?: string; code?: string; retry_after_s?: number } } | null
  return new CoreProblem(said?.error?.message ?? `The core answered ${res.status}.`, said?.error?.code ?? null, res.status, said?.error?.retry_after_s ?? null)
}

/** This page's own name, told with each request: a model that arranges the windows is given those of the page the person
    asked from (DECISIONS I42). Made anew each time the page is loaded, and kept nowhere. */
export const PAGE = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, '0')).join('')
const NAMED = { accept: 'application/json', 'x-demido-window': PAGE }

async function ask<T>(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  let res: Response
  try {
    res = await fetch(`/api/v1${path}`, {
      method,
      signal,
      headers: body === undefined ? NAMED : { ...NAMED, 'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    })
  } catch (e) {
    // Stopped by the person: theirs to handle. Anything else is a browser that got no answer, whose own words
    // for it ("Failed to fetch") say nothing to a person.
    if (signal?.aborted) throw e
    throw new CoreProblem('Demido is not answering.', 'unreachable', 0)
  }
  if (!res.ok) throw await problemOf(res)
  return (await res.json().catch(() => null)) as T
}

/** Asks the core. Throws with the core's own words when it refuses. */
export function coreGet<T>(path: string): Promise<T> {
  return ask<T>('GET', path)
}

/** Tells the core to change something. Throws with the core's own words when it refuses. `signal` stops waiting for
    it (a request that asks a model, closed by the person). */
export function coreSend<T>(method: 'PUT' | 'POST' | 'PATCH' | 'DELETE', path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  return ask<T>(method, path, body, signal)
}

/* The core's log, live. One connection for the whole page and the windows taken out of it, opened when the first listener
   arrives and a core is found.

   It is a WebSocket. A browser opens six HTTP connections to one address at most, for all its tabs together, and an event
   stream keeps one for as long as it is open: with six tabs of Demido, the next request of any of them waited for ever.
   WebSockets are counted apart, by the hundred. Where something in front of the core lets no WebSocket through, the news
   comes as the event stream after all (`overStream`).

   When it breaks, it is made again, each time after a longer pause, and the core is told the number of the last news that
   came, and sends what was stored since. That is not everything: news that is told and not kept (an answer's words as
   they are written, a chat message that came in) has no number and is gone, and the core sends back 1000 events at most.
   So whoever shows something that news keeps right also says how to read it again, with `onMissed`, and that is done
   each time the connection comes back. */
const heard = new Map<string, Set<(e: CoreEvent) => void>>()
const missed = new Set<() => void>()

/** `lost`: the news has been away long enough to say so. `signedOut`: the core is there, and no longer lets this browser in. */
export const useConnection = create<{ lost: boolean; signedOut: boolean }>(() => ({ lost: false, signedOut: false }))
/** A blink of the connection is not worth a word. */
const SAY_AFTER_MS = 3000
const FIRST_PAUSE_MS = 1000
const LONGEST_PAUSE_MS = 30_000
/** What the core says every 15 seconds, when there is nothing else to say. */
const HERE = 'events.here'
/** Silent for longer than this, a connection is dead, whatever the browser believes: the computer slept, the network went. */
const SILENT_MS = 40_000
const LISTEN_EVERY_MS = 5000

/** The connection, being made or made; null between two of them. */
let line: { end: () => void; heardAt: number } | null = null
let saying: ReturnType<typeof setTimeout> | null = null
let again: ReturnType<typeof setTimeout> | null = null
let pause = FIRST_PAUSE_MS
/** Whether the news has been followed at all yet: before that, nothing shown can have missed any. */
let everOpen = false
/** The number of the last news that came: where the core goes on from. */
let seen: number | null = null
/** How many times in a row no WebSocket could be made while the core answered a request. */
let refused = 0

/** One way the news comes: tells `opened`, each message as it `said` it, and that it `ended`, and gives how to close it. */
type Way = (on: { opened: () => void; said: (text: string) => void; ended: () => void }) => () => void

const overSocket: Way = (on) => {
  const socket = new WebSocket(`${location.origin.replace(/^http/, 'ws')}/api/v1/events/socket${seen === null ? '' : `?after=${seen}`}`)
  socket.onopen = on.opened
  socket.onmessage = (m: MessageEvent<string>) => on.said(m.data)
  socket.onclose = on.ended
  return () => socket.close()
}

const overStream: Way = (on) => {
  const stop = new AbortController()
  void (async () => {
    const headers: Record<string, string> = { accept: 'text/event-stream' }
    if (seen !== null) headers['last-event-id'] = String(seen)
    const res = await fetch('/api/v1/events/stream', { headers, signal: stop.signal })
    if (!res.ok || !res.body) return
    on.opened()
    const reader = res.body.pipeThrough(new TextDecoderStream()).getReader()
    for (let rest = ''; ; ) {
      const { done, value } = await reader.read()
      if (done) return
      const lines = (rest + value).split('\n')
      rest = lines.pop()!
      // Any line says that the connection is alive.
      for (const l of lines) on.said(l.startsWith('data:') ? l.slice(5) : '')
    }
  })().catch(() => {}).finally(on.ended)
  return () => stop.abort()
}

/** Everything that news keeps right is read again: some of it may have been missed. */
function readAgain() {
  for (const how of [...missed]) {
    try { how() } catch (e) { console.error(e) }
  }
}

function told(text: string) {
  let event: CoreEvent
  try {
    event = JSON.parse(text)
  } catch {
    return
  }
  if (event.kind === HERE) {
    if (typeof event.data.upto === 'number') seen = event.data.upto
    return
  }
  if (event.seq > 0) seen = event.seq
  // The core dropped news this window was too slow to take: the same as a connection that broke.
  if (event.kind === MISSED) readAgain()
  heard.get(event.kind)?.forEach((l) => l(event))
}

function connect() {
  if (again) clearTimeout(again)
  again = null
  const since = Date.now()
  let opened = false
  const mine = { heardAt: since, end: () => {} }
  line = mine
  const ended = () => {
    if (line !== mine) return
    line = null
    clearInterval(listening)
    close()
    saying ??= setTimeout(() => useConnection.setState({ lost: true }), SAY_AFTER_MS)
    // A browser does not say why a WebSocket failed. A request does: the core is not there, this browser is signed out, or
    // it is only the WebSocket that does not get through.
    void fetch('/api/v1/settings/server.address', { headers: { accept: 'application/json' } }).then((r) => {
      useConnection.setState({ signedOut: r.status === 401 })
      if (r.ok && !opened) refused++
    }, () => {})
    again = setTimeout(connect, pause)
    pause = Math.min(pause * 2, LONGEST_PAUSE_MS)
  }
  mine.end = ended
  const listening = setInterval(() => { if (Date.now() - mine.heardAt > SILENT_MS) ended() }, LISTEN_EVERY_MS)
  // Twice is no accident. After the stream, the WebSocket gets one more try: what stood in its way may be gone.
  const byStream = refused > 1
  if (byStream) refused = 1
  const close = (byStream ? overStream : overSocket)({
    opened: () => {
      if (line !== mine) return
      opened = true
      mine.heardAt = Date.now()
      if (!byStream) refused = 0
      if (saying) clearTimeout(saying)
      saying = null
      pause = FIRST_PAUSE_MS
      useConnection.setState({ lost: false, signedOut: false })
      // What was said while the first connection was still being made was missed too, if that took a while.
      const first = !everOpen && Date.now() - since < FIRST_PAUSE_MS
      everOpen = true
      if (!first) readAgain()
    },
    said: (text) => {
      if (line !== mine) return
      mine.heardAt = Date.now()
      told(text)
    },
    ended,
  })
}
/** Tries now instead of after the pause. */
export function connectNow() {
  if (!line && !again) return
  line?.end()
  pause = FIRST_PAUSE_MS
  connect()
}
if (typeof window !== 'undefined') {
  // The network was away: what was connected over it is not any more, also where the browser has not noticed yet.
  window.addEventListener('online', connectNow)
  // The person looks at the window again. A connection that still speaks is left alone.
  document.addEventListener('visibilitychange', () => { if (!document.hidden && !(line && Date.now() - line.heardAt < SILENT_MS / 2)) connectNow() })
}

/** Calls `listener` for every event of this kind, for example "setting.changed". Returns how to stop. */
export function onCoreEvent(kind: string, listener: (e: CoreEvent) => void): () => void {
  let listeners = heard.get(kind)
  if (!listeners) {
    listeners = new Set()
    heard.set(kind, listeners)
  }
  listeners.add(listener)
  // Only once the core lets this browser in: before that it tells nothing.
  if (!line && !again) void look().then((core) => { if (core.state === 'ready' && !line && !again) connect() })
  return () => { listeners.delete(listener) }
}

/** Calls `how` whenever news may have been missed, to read again what it keeps right. Returns how to stop. */
export function onMissed(how: () => void): () => void {
  missed.add(how)
  return () => { missed.delete(how) }
}

/** `looking`: not known yet; `slow` once that has taken long enough to say so. `locked`: the core is here,
    but this browser is not signed in to it. */
export type CoreState = { state: 'looking'; slow?: boolean } | { state: 'locked' | 'ready'; version: string }

const useFound = create<{ core: CoreState }>(() => ({ core: { state: 'looking' } }))

/** One look for the core. `null`: nothing answered, or what answered is not a core (a web server in front of one that is
    not up, or files alone). It is then looked for again. */
async function lookOnce(patience: number): Promise<CoreState | null> {
  try {
    const health = await fetch('/api/v1/health', { headers: { accept: 'application/json' }, signal: AbortSignal.timeout(patience) })
    if (health.status >= 500) return null
    // Files alone answer with a page, or with nothing by that name.
    const body = (await health.text().then((t) => JSON.parse(t)).catch((e: Error) => { if (e instanceof SyntaxError) return null; throw e })) as { status?: string; version?: string } | null
    if (body?.status !== 'ok') return null
    // Health needs no key. Whether this browser is let in shows on the first thing that does.
    const inside = await fetch('/api/v1/settings/server.address', { headers: { accept: 'application/json' }, signal: AbortSignal.timeout(patience) })
    if (inside.status >= 500) return null
    return { state: inside.ok ? 'ready' : 'locked', version: String(body.version) }
  } catch {
    return null
  }
}

let looking: Promise<CoreState> | null = null
/** Looks for the core, for as long as it takes one to answer. Found once per visit; later calls get
    the same answer. */
export function look(): Promise<CoreState> {
  looking ??= (async () => {
    const slow = setTimeout(() => useFound.setState({ core: { state: 'looking', slow: true } }), SAY_AFTER_MS)
    for (let patience = 5000, wait = 500; ; patience = Math.min(patience * 2, LONGEST_PAUSE_MS), wait = Math.min(wait * 2, 10_000)) {
      const core = await lookOnce(patience)
      if (core) {
        clearTimeout(slow)
        useFound.setState({ core })
        return core
      }
      await new Promise((r) => setTimeout(r, wait))
    }
  })()
  return looking
}

/** The core behind the window: being looked for, or found, and whether it lets this browser in. */
export function useCore(): CoreState {
  const core = useFound((s) => s.core)
  useEffect(() => void look(), [])
  return core
}
