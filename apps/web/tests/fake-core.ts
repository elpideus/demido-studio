/* A core made up for a test: its answers are given when the test says so, in the order it says, and its news is sent
   by hand. Nothing here asks anything of a network. */
import { act } from '@testing-library/react'

/** `stopped`: whoever asked gave it up. */
interface Asked { method: string; path: string; body: unknown; headers: Headers; stopped: () => boolean; answer: (body: unknown, status?: number) => Promise<void>; breaks: () => Promise<void> }

/** Lets what was started finish: promises, and React's drawing after them. */
export const settle = (ms = 0) => act(async () => { await new Promise((r) => setTimeout(r, ms)) })

/** The WebSocket the news comes over. */
export class FakeSocket {
  static made: FakeSocket[] = []
  readyState = 0
  onopen: (() => void) | null = null
  onmessage: ((m: { data: string }) => void) | null = null
  onclose: (() => void) | null = null
  constructor(readonly url: string) { FakeSocket.made.push(this) }
  /** As a browser: said to be closed later, not while `close` is called. */
  close() { if (this.readyState < 2) { this.readyState = 2; queueMicrotask(() => this.breaks()) } }
  opens() { this.readyState = 1; this.onopen?.() }
  /** The connection breaks, or was never made. A browser does not make it again by itself. */
  breaks() { if (this.readyState !== 3) { this.readyState = 3; this.onclose?.() } }
  tells(kind: string, subject: string | null, data: Record<string, unknown> = {}, seq = 0) {
    if (this.readyState < 2) this.onmessage?.({ data: JSON.stringify({ seq, id: '', at: 0, kind, subject, data }) })
  }
}

export class FakeCore {
  /** Every request, in order. */
  asked: Asked[] = []
  private replies: { method: string; path: RegExp; how: (body: unknown, path: string) => unknown }[] = []

  constructor() {
    Object.assign(globalThis, {
      WebSocket: FakeSocket,
      fetch: (input: string | URL | Request, init: RequestInit = {}) => new Promise<Response>((resolve, reject) => {
        const path = String(input).replace(/^\/api\/v1/, '')
        const method = init.method ?? 'GET'
        const body = typeof init.body === 'string' ? (() => { try { return JSON.parse(init.body as string) } catch { return init.body } })() : init.body
        const give = (answer: unknown, status = 200) => resolve(new Response(typeof answer === 'string' ? answer : JSON.stringify(answer), { status, headers: { 'content-type': typeof answer === 'string' ? 'text/html' : 'application/json' } }))
        init.signal?.addEventListener('abort', () => reject(init.signal!.reason))
        this.asked.push({ method, path, body, headers: new Headers(init.headers), stopped: () => init.signal?.aborted ?? false, answer: async (a, status) => { give(a, status); await settle() }, breaks: async () => { reject(new TypeError('Failed to fetch')); await settle() } })
        const reply = this.replies.find((r) => r.method === method && r.path.test(path))
        if (!reply) return
        const said = reply.how(body, path)
        if (said instanceof TextFile) resolve(new Response(said.text as BodyInit, { headers: { 'content-type': `text/plain; charset=${said.letters}`, ...(said.version === null ? {} : { etag: said.version }) } }))
        else if (said instanceof ReadableStream) resolve(new Response(said))
        else if (said instanceof Refusal) give({ error: { code: said.code, message: said.message, retry_after_s: said.retryAfterS } }, said.status)
        else if (said === BREAKS) reject(new TypeError('Failed to fetch'))
        else if (said !== LATER) give(said)
      }),
    })
    this.reply('GET', /^\/health$/, () => ({ status: 'ok', version: '0.0.0' }))
    this.reply('GET', /^\/settings\/server\.address$/, () => ({}))
  }

  /** Answers every request like this one by itself. The newest rule for a path is the one used. */
  reply(method: string, path: RegExp, how: (body: unknown, path: string) => unknown) { this.replies.unshift({ method, path, how }) }

  /** The requests like this one that were made. */
  all(method: string, path: RegExp) { return this.asked.filter((a) => a.method === method && path.test(a.path)) }
  /** The newest of them. */
  last(method: string, path: RegExp) {
    const found = this.all(method, path).at(-1)
    if (!found) throw new Error(`Nobody asked ${method} ${path}. Asked: ${this.asked.map((a) => `${a.method} ${a.path}`).join(', ')}`)
    return found
  }
  /** The connection the news comes over: the newest that was made. */
  get news() { return FakeSocket.made.at(-1)! }
}
/** Not answered by the rule: the test answers it. */
export const LATER = Symbol('later')
/** The network breaks. */
export const BREAKS = Symbol('breaks')
export class Refusal { constructor(readonly status: number, readonly code: string, readonly message: string, readonly retryAfterS?: number) {} }
/** A file's own words, at the version they are; with none it cannot be saved, as one in other letters. */
export class TextFile { constructor(readonly text: string | Uint8Array, readonly version: string | null, readonly letters = 'utf-8') {} }
