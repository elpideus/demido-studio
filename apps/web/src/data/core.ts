/* The real core, when there is one.

   The preview runs without it: every screen has scripted data. When these same pages are served by
   `demido serve`, they can ask the core instead. This file is the one place that talks to it. Screens move
   from scripted to real one at a time, and each says which it is showing.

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
    `not_found`: it is not there). `status` 0 and `unreachable`: the core did not answer at all. */
export class CoreProblem extends Error {
  constructor(message: string, readonly code: string | null, readonly status: number) {
    super(message)
  }
}
/** The core itself said that this thing does not exist: not that it could not be asked. */
export const isGone = (e: unknown) => e instanceof CoreProblem && e.status === 404 && e.code === 'not_found'

/** What the core said when it refused. */
export async function problemOf(res: Response): Promise<CoreProblem> {
  const said = (await res.json().catch(() => null)) as { error?: { message?: string; code?: string } } | null
  return new CoreProblem(said?.error?.message ?? `The core answered ${res.status}.`, said?.error?.code ?? null, res.status)
}

async function ask<T>(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  let res: Response
  try {
    res = await fetch(`/api/v1${path}`, {
      method,
      signal,
      headers: body === undefined ? { accept: 'application/json' } : { accept: 'application/json', 'content-type': 'application/json' },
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

/* The core's log, live. One connection for the whole page, opened when the first listener arrives and a core is found.

   When it breaks, the browser reconnects by itself and tells the core the last number it saw, and the core sends
   what was appended since. That is not everything: news that is told and not kept (an answer's words as they are
   written, a chat message that came in) has no number and is gone, and the core sends back 1000 events at most. So
   whoever shows something that news keeps right also says how to read it again, with `onMissed`, and that is done each
   time the connection comes back. */
let stream: EventSource | null = null
const heard = new Map<string, Set<(e: CoreEvent) => void>>()
const missed = new Set<() => void>()

/** `lost`: the news has been away long enough to say so. `signedOut`: the core is there, and no longer lets this browser in. */
export const useConnection = create<{ lost: boolean; signedOut: boolean }>(() => ({ lost: false, signedOut: false }))
/** A blink of the connection is not worth a word. */
const SAY_AFTER_MS = 3000
const FIRST_PAUSE_MS = 1000
const LONGEST_PAUSE_MS = 30_000
let saying: ReturnType<typeof setTimeout> | null = null
let again: ReturnType<typeof setTimeout> | null = null
let pause = FIRST_PAUSE_MS
/** Whether the news has been followed at all yet: before that, nothing shown can have missed any. */
let everOpen = false

function attach(to: EventSource, kind: string) {
  const listeners = heard.get(kind)!
  to.addEventListener(kind, (message) => {
    let event: CoreEvent
    try {
      event = JSON.parse((message as MessageEvent<string>).data)
    } catch {
      return
    }
    listeners.forEach((l) => l(event))
  })
}

/** Everything that news keeps right is read again: some of it may have been missed. */
function readAgain() {
  for (const how of [...missed]) {
    try { how() } catch (e) { console.error(e) }
  }
}

function connect() {
  if (again) clearTimeout(again)
  again = null
  const mine = new EventSource('/api/v1/events/stream')
  stream = mine
  const since = Date.now()
  // What was said while the first connection was still being made was missed too, if that took a while.
  let quiet = !everOpen
  for (const kind of heard.keys()) attach(mine, kind)
  // The core dropped news this window was too slow to take: the same as a connection that broke.
  mine.addEventListener(MISSED, readAgain)
  mine.onopen = () => {
    if (saying) clearTimeout(saying)
    saying = null
    pause = FIRST_PAUSE_MS
    everOpen = true
    useConnection.setState({ lost: false, signedOut: false })
    if (quiet && Date.now() - since < FIRST_PAUSE_MS) { quiet = false; return }
    quiet = false
    readAgain()
  }
  mine.onerror = () => {
    saying ??= setTimeout(() => useConnection.setState({ lost: true }), SAY_AFTER_MS)
    // The browser tries again by itself after a break, and gives up for good after a refusal (a core that is starting,
    // a browser signed out). Then a new connection is made from here, each time after a longer pause.
    if (mine.readyState !== EventSource.CLOSED || stream !== mine || again) return
    void fetch('/api/v1/settings/server.address', { headers: { accept: 'application/json' } }).then((r) => useConnection.setState({ signedOut: r.status === 401 }), () => {})
    again = setTimeout(connect, pause)
    pause = Math.min(pause * 2, LONGEST_PAUSE_MS)
  }
}
/** Tries now instead of after the pause: the network is back, or the person looks at the window again. */
function connectNow() {
  if (!again) return
  pause = FIRST_PAUSE_MS
  connect()
}
if (typeof window !== 'undefined') {
  window.addEventListener('online', connectNow)
  document.addEventListener('visibilitychange', () => { if (!document.hidden) connectNow() })
}

/** Calls `listener` for every event of this kind, for example "setting.changed". Returns how to stop. */
export function onCoreEvent(kind: string, listener: (e: CoreEvent) => void): () => void {
  let listeners = heard.get(kind)
  if (!listeners) {
    listeners = new Set()
    heard.set(kind, listeners)
    if (stream) attach(stream, kind)
  }
  listeners.add(listener)
  // Only where there is a core that lets this browser in: the preview has no news to wait for.
  if (!stream) void look().then((core) => { if (core.state === 'ready' && !stream) connect() })
  return () => { listeners.delete(listener) }
}

/** Calls `how` whenever news may have been missed, to read again what it keeps right. Returns how to stop. */
export function onMissed(how: () => void): () => void {
  missed.add(how)
  return () => { missed.delete(how) }
}

/** `looking`: not known yet; `slow` once that has taken long enough to say so. `none`: these pages are not served by a
    core (the preview). `locked`: a core is here but this browser is not signed in. */
export type CoreState = { state: 'looking'; slow?: boolean } | { state: 'none' } | { state: 'locked' | 'ready'; version: string }

const useFound = create<{ core: CoreState }>(() => ({ core: { state: 'looking' } }))

/** One look for a core. `null`: nothing answered, or something in front of a core that is not up. A computer that is
    busy (a model loading) or a slow network is not a page without a core, so that is never taken for `none`. */
async function lookOnce(patience: number): Promise<CoreState | null> {
  if (location.protocol === 'file:') return { state: 'none' }
  try {
    const health = await fetch('/api/v1/health', { headers: { accept: 'application/json' }, signal: AbortSignal.timeout(patience) })
    if (health.status >= 500) return null
    // Static files answer with a page, or with nothing by that name.
    const body = (await health.text().then((t) => JSON.parse(t)).catch((e: Error) => { if (e instanceof SyntaxError) return null; throw e })) as { status?: string; version?: string } | null
    if (body?.status !== 'ok') return { state: 'none' }
    // Health needs no key. Whether this browser is let in shows on the first thing that does.
    const inside = await fetch('/api/v1/settings/server.address', { headers: { accept: 'application/json' }, signal: AbortSignal.timeout(patience) })
    if (inside.status >= 500) return null
    return { state: inside.ok ? 'ready' : 'locked', version: String(body.version) }
  } catch {
    return null
  }
}

let looking: Promise<CoreState> | null = null
/** Looks for a core behind these pages, for as long as it takes one to answer. Found once per visit; later calls get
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

/** Whether a core is behind these pages. Looked up once per visit. */
export function useCore(): CoreState {
  const core = useFound((s) => s.core)
  useEffect(() => void look(), [])
  return core
}
