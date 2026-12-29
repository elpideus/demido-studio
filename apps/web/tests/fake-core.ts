/* A core made up for a test: its answers are given when the test says so, in the order it says, and its news is sent
   by hand. Nothing here asks anything of a network. */
import { act } from '@testing-library/react'

interface Asked { method: string; path: string; body: unknown; answer: (body: unknown, status?: number) => Promise<void>; breaks: () => Promise<void> }

/** Lets what was started finish: promises, and React's drawing after them. */
export const settle = (ms = 0) => act(async () => { await new Promise((r) => setTimeout(r, ms)) })

export class FakeStream {
  static open: FakeStream[] = []
  static readonly CONNECTING = 0
  static readonly OPEN = 1
  static readonly CLOSED = 2
  readyState = 0
  onopen: (() => void) | null = null
  onerror: (() => void) | null = null
  private heard = new Map<string, ((m: { data: string }) => void)[]>()
  constructor(readonly url: string) { FakeStream.open.push(this) }
  addEventListener(kind: string, l: (m: { data: string }) => void) { this.heard.set(kind, [...(this.heard.get(kind) ?? []), l]) }
  close() { this.readyState = 2 }
  opens() { this.readyState = 1; this.onopen?.() }
  /** The connection breaks: `forGood`, as after a refusal, when a browser does not try again. */
  breaks(forGood = false) { this.readyState = forGood ? 2 : 0; this.onerror?.() }
  tells(kind: string, subject: string | null, data: Record<string, unknown> = {}) {
    const m = { data: JSON.stringify({ seq: 0, id: '', at: 0, kind, subject, data }) }
    this.heard.get(kind)?.forEach((l) => l(m))
  }
}

export class FakeCore {
  /** Every request, in order. */
  asked: Asked[] = []
  private replies: { method: string; path: RegExp; how: (body: unknown, path: string) => unknown }[] = []

  constructor() {
    Object.assign(globalThis, {
      EventSource: FakeStream,
      fetch: (input: string | URL | Request, init: RequestInit = {}) => new Promise<Response>((resolve, reject) => {
        const path = String(input).replace(/^\/api\/v1/, '')
        const method = init.method ?? 'GET'
        const body = typeof init.body === 'string' ? (() => { try { return JSON.parse(init.body as string) } catch { return init.body } })() : init.body
        const give = (answer: unknown, status = 200) => resolve(new Response(typeof answer === 'string' ? answer : JSON.stringify(answer), { status, headers: { 'content-type': typeof answer === 'string' ? 'text/html' : 'application/json' } }))
        init.signal?.addEventListener('abort', () => reject(init.signal!.reason))
        this.asked.push({ method, path, body, answer: async (a, status) => { give(a, status); await settle() }, breaks: async () => { reject(new TypeError('Failed to fetch')); await settle() } })
        const reply = this.replies.find((r) => r.method === method && r.path.test(path))
        if (!reply) return
        const said = reply.how(body, path)
        if (said instanceof TextFile) resolve(new Response(said.text, { headers: { etag: said.version } }))
        else if (said instanceof Refusal) give({ error: { code: said.code, message: said.message } }, said.status)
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
  get stream() { return FakeStream.open.at(-1)! }
}
/** Not answered by the rule: the test answers it. */
export const LATER = Symbol('later')
/** The network breaks. */
export const BREAKS = Symbol('breaks')
export class Refusal { constructor(readonly status: number, readonly code: string, readonly message: string) {} }
/** A file's own words, at the version they are. */
export class TextFile { constructor(readonly text: string, readonly version: string) {} }
