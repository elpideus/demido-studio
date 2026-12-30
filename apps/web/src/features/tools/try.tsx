/* Something of a server's, used by hand: a form made from what the server says it wants, how far it is while it runs, what it
   asks in between, and what came back. Whatever comes back is the server's words: shown as text, never as a page or as
   something to press that does more than it says. */
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { create } from 'zustand'
import { Copy, Download, ExternalLink, FileText, MessageSquareText, Play, Square } from 'lucide-react'
import type { Askable } from '@/data/about'
import { CoreProblem, coreSend, onCoreEvent } from '@/data/core'
import { freshId } from '@/data/ids'
import { openOutside } from '@/data/outside'
import { toast } from '@/data/toasts'
import { Button, Glyph, Icon, Signal } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { length, plural, shortSize } from '@/ui/format'
import { Some } from '@/ui/list'
import { Fields } from './form'
import { at, hostOf, SERVERS, serverCalled, why, type McpServer } from './kept'
import { Part } from './part'
import { fieldsOf, firstIn, givenBy, type Field, type Filled } from './schema'

/** One piece of what came back. `role`: whose words they are, in a prompt. */
export interface Piece { kind: 'text' | 'image' | 'audio' | 'link' | 'file'; text?: string; data?: string; mime_type?: string; uri?: string; name?: string; role?: 'user' | 'assistant' }
export interface Question { key: string; kind: 'form' | 'page'; message: string; form?: Record<string, unknown>; address?: string }
export interface Answer { failed: boolean; parts: Piece[]; data?: unknown; asks?: { questions: Question[]; state?: string | null }; took_ms: number }
type Use = { tool: string } | { uri: string } | { prompt: string }

/** What a model is asked about beside the page: something a server gave. */
export const useBeside = create<{ asks: { about: Askable; title: string } | null }>(() => ({ asks: null }))

/** `use`: what is done, from what was filled in; it says itself what is wrong with an address it cannot make. */
export function Try({ server, fields, use, start, about, nothing }: {
  server: McpServer
  fields: Field[]
  use: (given: Record<string, unknown>) => { use: Use; args?: Record<string, unknown> }
  /** The button's words. */
  start: string
  /** What a model may be asked about once it is there: only something read, or a prompt. */
  about?: (given: Record<string, unknown>) => { about: Askable; title: string }
  /** What is said where there is nothing to fill in. */
  nothing?: string
}) {
  const [filled, setFilled] = useState<Filled>(() => firstIn(fields))
  const [wrong, setWrong] = useState<Record<string, string>>({})
  const [running, setRunning] = useState<{ call: string; told?: { done: number; of: number | null; said: string } } | null>(null)
  const [came, setCame] = useState<{ answer: Answer; given: Record<string, unknown> } | null>(null)
  // What the person stopped themselves is no trouble.
  const [problem, setProblem] = useState<{ said: string; stopped: boolean } | null>(null)
  const form = useRef<HTMLFormElement>(null)
  const call = running?.call
  const stop = (it: string) => coreSend('POST', `${at(SERVERS, server.name)}/stop`, { call: it }).catch(() => {})
  // Left while it runs, it is stopped: nobody would see what came of it.
  const now = useRef<string>(undefined)
  useEffect(() => { now.current = call }, [call])
  useEffect(() => () => { if (now.current) void stop(now.current) }, [])
  useEffect(() => {
    if (!call) return
    return onCoreEvent('mcp.progress', (e) => {
      if (e.data.call !== call) return
      setRunning((r) => (r?.call === call ? { call, told: { done: Number(e.data.done), of: typeof e.data.of === 'number' ? e.data.of : null, said: String(e.data.said ?? '') } } : r))
    })
  }, [call])

  const run = async (given: Record<string, unknown>, more?: { answers: Record<string, unknown>; state?: string | null }) => {
    const mine = freshId()
    setRunning({ call: mine }); setProblem(null); setCame(null)
    try {
      const { use: what, args } = use(given)
      setCame({ answer: await coreSend<Answer>('POST', `${at(SERVERS, server.name)}/use`, { ...what, args: args ?? {}, call: mine, answers: more?.answers, state: more?.state ?? undefined }), given })
    } catch (e) { setProblem({ said: why(e), stopped: e instanceof CoreProblem && e.code === 'stopped' }) } finally { setRunning(null) }
  }
  const press = () => {
    const { args, wrong: bad } = givenBy(fields, filled)
    setWrong(bad)
    if (Object.keys(bad).length) { requestAnimationFrame(() => form.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus()); return }
    void run(args)
  }
  const told = running?.told
  const asks = came?.answer.asks
  return (
    <>
      <Part title="Try it">
        <form ref={form} className="d-card tools__try" noValidate onSubmit={(e) => { e.preventDefault(); if (!running) press() }}>
          {fields.length ? <Fields of={fields} filled={filled} wrong={wrong} onChange={(f) => { setFilled(f); setWrong({}) }} /> : <p className="tools__small">{nothing ?? 'It needs nothing to be filled in.'}</p>}
          <div className="tools__run">
            {running
              ? <Button onClick={() => void stop(running.call)}><Icon icon={Square} size="sm" />Stop</Button>
              : <Button type="submit" variant="primary"><Icon icon={Play} size="sm" />{start}</Button>}
            {running && <span className="tools__far" role="status"><Glyph name="task-running" busy />{told?.said || 'Waiting for the server…'}</span>}
          </div>
          {told?.of ? <div className="d-meter" role="meter" aria-valuenow={told.done} aria-valuemin={0} aria-valuemax={told.of} aria-label="How far it is"><span style={{ '--d-meter': `${Math.min(100, (told.done / told.of) * 100)}%` } as React.CSSProperties} /></div> : null}
        </form>
      </Part>
      {problem && <Signal level={problem.stopped ? 'note' : 'caution'}>{problem.said}</Signal>}
      {came && asks && <Asked server={server} questions={asks.questions} onAnswer={(answers) => void run(came.given, { answers, state: asks.state })} onLeave={() => setCame(null)} />}
      {came && !asks && <Came server={server} answer={came.answer} about={about?.(came.given)} />}
    </>
  )
}

/* ───────── what a server asks in between ───────── */

function Asked({ server, questions, onAnswer, onLeave }: { server: McpServer; questions: Question[]; onAnswer: (answers: Record<string, unknown>) => void; onLeave: () => void }) {
  const forms = questions.map((q) => ({ q, fields: q.kind === 'form' ? fieldsOf(q.form) : [] }))
  const [filled, setFilled] = useState<Record<string, Filled>>(() => Object.fromEntries(forms.map(({ q, fields }) => [q.key, firstIn(fields)])))
  const [wrong, setWrong] = useState<Record<string, Record<string, string>>>({})
  const send = () => {
    const each = forms.map(({ q, fields }) => ({ q, ...givenBy(fields, filled[q.key]) }))
    const bad = Object.fromEntries(each.filter((e) => Object.keys(e.wrong).length).map((e) => [e.q.key, e.wrong]))
    setWrong(bad)
    if (Object.keys(bad).length) return
    onAnswer(Object.fromEntries(each.map(({ q, args }) => [q.key, q.kind === 'form' ? { action: 'accept', content: args } : { action: 'accept' }])))
  }
  const no = () => onAnswer(Object.fromEntries(questions.map((q) => [q.key, { action: 'decline' }])))
  return (
    <Part title={`${serverCalled(server)} asks you`} note="What you write goes to the server. Never give it a password.">
      <form className="d-card tools__try" noValidate onSubmit={(e) => { e.preventDefault(); send() }}>
        {forms.map(({ q, fields }) => (
          <div key={q.key} className="tools__question">
            <p dir="auto">{q.message}</p>
            {q.kind === 'page' && q.address && <div><Button onClick={() => openOutside(q.address!)}><Icon icon={ExternalLink} size="sm" />Open {hostOf(q.address)}</Button></div>}
            {fields.length > 0 && <Fields of={fields} filled={filled[q.key]} wrong={wrong[q.key]} onChange={(f) => setFilled({ ...filled, [q.key]: f })} />}
          </div>
        ))}
        <div className="tools__run">
          <Button type="submit" variant="primary">{questions.some((q) => q.kind === 'page') ? 'I have done it: go on' : 'Send'}</Button>
          <Button onClick={no}>Say no</Button>
          <Button variant="ghost" onClick={onLeave}>Leave it</Button>
        </div>
      </form>
    </Part>
  )
}

/* ───────── what came back ───────── */

const bytesOf = (base64: string) => Uint8Array.from(atob(base64), (c) => c.charCodeAt(0))
const sizeOf = (base64: string) => Math.floor((base64.length * 3) / 4)
/** Data as it is best read: over several lines. */
const laidOut = (text: string): string => {
  const t = text.trim()
  if (!/^[[{]/.test(t)) return text
  try { return JSON.stringify(JSON.parse(t), null, 2) } catch { return text }
}
const PICTURES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/avif']

function save(piece: Piece) {
  try {
    const url = URL.createObjectURL(new Blob([bytesOf(piece.data!)], { type: 'application/octet-stream' }))
    const ends = (piece.mime_type ?? '').split('/')[1]?.split(/[+;]/)[0]
    const name = (piece.name ?? piece.uri?.split('/').at(-1) ?? 'from-the-server').replace(/[^\w.() -]+/g, '-')
    Object.assign(document.createElement('a'), { href: url, download: name.includes('.') || !ends ? name : `${name}.${ends}` }).click()
    setTimeout(() => URL.revokeObjectURL(url), 1000)
  } catch { toast('What it gave is damaged: there is nothing to save.', undefined, 'task-failed') }
}

function OnePiece({ piece: p }: { piece: Piece }) {
  const [broken, setBroken] = useState(false)
  if (broken) return <p className="tools__small">It gave a picture that cannot be shown: it is damaged.</p>
  if (p.kind === 'image' && p.data && PICTURES.includes(p.mime_type ?? '')) return <figure className="tools__picture"><img src={`data:${p.mime_type};base64,${p.data}`} alt={p.name ?? 'A picture from the server'} onError={() => setBroken(true)} /><figcaption><Button size="sm" onClick={() => save(p)}><Icon icon={Download} size="sm" />Save it</Button></figcaption></figure>
  if (p.kind === 'link') return <p className="tools__file"><Icon icon={FileText} /><span dir="auto">{p.name ?? p.uri}{p.name && p.uri && <small className="d-mono">{p.uri}</small>}</span>{p.uri && /^https:\/\//.test(p.uri) && <Button size="sm" onClick={() => openOutside(p.uri!)}><Icon icon={ExternalLink} size="sm" />Open {hostOf(p.uri)}</Button>}</p>
  if (p.data) return <p className="tools__file"><Icon icon={FileText} /><span dir="auto">{p.name ?? p.uri ?? (p.kind === 'audio' ? 'A sound' : 'A file')}<small>{[p.mime_type, shortSize(sizeOf(p.data))].filter(Boolean).join(' · ')}</small></span><Button size="sm" onClick={() => save(p)}><Icon icon={Download} size="sm" />Save it</Button></p>
  return <pre className="d-code tools__text" tabIndex={0} dir="auto">{laidOut(p.text ?? '')}</pre>
}

const took = (ms: number) => (ms < 1000 ? 'less than a second' : ms < 60_000 ? plural(Math.round(ms / 1000), 'second') : `${length(ms / 1000)} minutes`)
function Came({ server, answer, about }: { server: McpServer; answer: Answer; about?: { about: Askable; title: string } }) {
  const text = answer.parts.map((p) => p.text).filter(Boolean).join('\n\n')
  const data = answer.data === undefined ? null : JSON.stringify(answer.data, null, 2)
  // Many tools say the same thing twice, in words and as data.
  const same = data !== null && answer.parts.some((p) => p.text && laidOut(p.text) === data)
  const here = useRef<HTMLDivElement>(null)
  useEffect(() => { here.current?.scrollIntoView?.({ block: 'nearest' }) }, [])
  return (
    <div ref={here}>
      <Part title={answer.failed ? 'It says that it failed' : 'What came back'} note={`From ${serverCalled(server)}, in ${took(answer.took_ms)}. No model was given it.`}
        end={<span className="tools__ends">
          {(text || data) && <Button size="sm" onClick={() => void copyText(text || data!)}><Icon icon={Copy} size="sm" />Copy</Button>}
          {about && !answer.failed && text && <Button size="sm" onClick={() => useBeside.setState({ asks: about })}><Icon icon={MessageSquareText} size="sm" />Ask a model about it</Button>}
        </span>}>
        <div className="tools__came" data-failed={answer.failed ? '' : undefined}>
          <Some of={answer.parts} first={40}>{(p, i) => <Said key={i} role={p.role}><OnePiece piece={p} /></Said>}</Some>
          {!answer.parts.length && !data && <p className="tools__small">Nothing: it did what it was asked, and says no more.</p>}
          {data && !same && (answer.parts.length ? <details className="d-disclosure"><summary>The same as data</summary><div className="d-disclosure__body"><pre className="d-code tools__text" tabIndex={0}>{data}</pre></div></details> : <pre className="d-code tools__text" tabIndex={0}>{data}</pre>)}
        </div>
      </Part>
    </div>
  )
}
const Said = ({ role, children }: { role?: Piece['role']; children: ReactNode }) => (role ? <div className="tools__said"><span className="tools__small">{role === 'assistant' ? 'Said as the model' : 'Said as you'}</span>{children}</div> : children)
