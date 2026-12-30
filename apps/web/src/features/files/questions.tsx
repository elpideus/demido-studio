/* What is asked before files go on: what to do with something whose name is taken, and the password of an archive. Whoever does
   the work asks (`ask…`), from wherever it was begun; the window it was begun in shows the question. */
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { ArrowRight } from 'lucide-react'
import type { Rule } from '@/data/files'
import type { FolderEntry } from '@/data/session-files'
import { Button, Dialog, Icon, Signal, Toggle } from '@/ui'
import { longTime, plural, shortSize, shortTime } from '@/ui/format'
import { inFront } from '@/ui/keys'
import { seen, signOf, told } from './kinds'

type Draw = (done: () => void) => ReactNode
interface Host { el: Element | null; show: (q: { draw: Draw; end: () => void } | null) => void; has: boolean }
const hosts: Host[] = []

/** Shows a question in the window that is in front, and waits until it is answered or put away (`null`). */
function ask<T>(draw: (answer: (a: T | null) => void) => ReactNode): Promise<T | null> {
  return new Promise((done) => {
    const there = hosts.filter((h) => h.el?.isConnected && !h.has)
    const host = there.find((h) => h.el!.ownerDocument.hasFocus() && inFront(h.el)) ?? there.find((h) => inFront(h.el)) ?? there.at(-1)
    if (!host) { done(null); return }
    let over = false
    const end = (a: T | null) => { if (over) return; over = true; host.has = false; host.show(null); done(a) }
    host.has = true
    host.show({ draw: () => draw(end), end: () => end(null) })
  })
}

/** Where the questions of a window are shown. Every list of files has one; only one of them is asked. */
export function Questions() {
  const at = useRef<HTMLSpanElement>(null)
  const [q, setQ] = useState<{ draw: Draw; end: () => void } | null>(null)
  const now = useRef(q)
  now.current = q
  useEffect(() => {
    const host: Host = { el: at.current, show: setQ, has: false }
    hosts.push(host)
    // The window was shut with the question in it: that is no answer, and nothing is done.
    return () => { hosts.splice(hosts.indexOf(host), 1); now.current?.end() }
  }, [])
  return <><span ref={at} hidden />{q?.draw(() => {})}</>
}

/* ───────── a name that is taken ───────── */

export interface Taken { path: string; new: FolderEntry; old: FolderEntry }
export interface TakenSaid { there: Record<string, Rule>; rest: Rule }

function Side({ name, e, other, what }: { name: string; e: FolderEntry; other: FolderEntry; what: string }) {
  const newer = e.modified && other.modified && e.modified > other.modified, larger = e.kind === 'file' && other.kind === 'file' && e.size > other.size
  return (
    <div className="files__taken-side">
      <span className="files__taken-what">{what}</span>
      <span className="files__taken-name"><Icon icon={signOf(e)} /><span className="files__name" dir="auto" title={seen(name)}>{seen(name)}</span></span>
      <span className="files__taken-facts">{[e.kind === 'file' && `${shortSize(e.size)}${larger ? ', larger' : ''}`].filter(Boolean).join('')}</span>
      <span className="files__taken-facts" title={e.modified ? longTime(e.modified) : undefined}>{e.modified ? `${shortTime(e.modified)}${newer ? ', newer' : ''}` : ''}</span>
    </div>
  )
}

function TakenDialog({ all, more, into, act, answer }: { all: Taken[]; more: number; into: string; act: string; answer: (a: TakenSaid | null) => void }) {
  const [said, setSaid] = useState<Record<string, Rule>>({})
  const [i, setI] = useState(0)
  const [rest, setRest] = useState(false)
  const t = all[i]!, left = all.length - i - 1 + more, both = t.new.kind === 'folder' && t.old.kind === 'folder'
  const say = (rule: Rule) => {
    const next = { ...said, [t.path]: rule }
    // Of the same kind, for all: what is inside folders that are put together too.
    if (rest || (!left && !more)) { answer({ there: { ...next, ...(rest ? Object.fromEntries(all.slice(i + 1).map((x) => [x.path, rule])) : {}) }, rest: rest ? rule : 'ask' }); return }
    setSaid(next)
    if (all[i + 1]) setI(i + 1)
    else answer({ there: next, rest: 'ask' })
  }
  return (
    <Dialog open onOpenChange={(o) => !o && answer(null)} title={both ? `There is a folder ${told(t.new.name)} already` : `${told(t.new.name)} is there already`}
      text={both ? `In ${into}. Put together, what is in both of them is in one folder; you are asked again about files of the same name.` : `In ${into}. What is replaced goes into the bin, and can be put back.`}
      actions={<>
        <Button onClick={() => answer(null)}>Cancel</Button>
        <Button onClick={() => say('skip')}>Skip</Button>
        <Button onClick={() => say('both')}>Keep both</Button>
        <Button variant="primary" onClick={() => say('replace')}>{both ? 'Put together' : 'Replace'}</Button>
      </>}>
      <div className="files__taken">
        <Side name={t.new.name} e={t.new} other={t.old} what={act} /><Icon icon={ArrowRight} /><Side name={t.old.name} e={t.old} other={t.new} what="There now" />
      </div>
      {left > 0 && <Toggle label={left === 1 ? 'The same for the other one' : `The same for the other ${left}`} checked={rest} onChange={setRest} />}
    </Dialog>
  )
}
/** Asks what to do with each thing whose name is taken. `null`: nothing is done at all. */
export const askTaken = (all: Taken[], more: number, into: string, act: string) => ask<TakenSaid>((answer) => <TakenDialog key={all[0]!.path} {...{ all, more, into, act, answer }} />)

/* ───────── a password ───────── */

function PasswordDialog({ name, wrong, answer }: { name: string; wrong: boolean; answer: (a: string | null) => void }) {
  const [text, setText] = useState('')
  return (
    <Dialog open onOpenChange={(o) => !o && answer(null)} title={`${told(name)} opens with a password`} text="Whoever packed it chose it. It is used once, and kept nowhere."
      actions={<><Button onClick={() => answer(null)}>Cancel</Button><Button variant="primary" disabled={!text} onClick={() => answer(text)}>Unpack</Button></>}>
      <form onSubmit={(e) => { e.preventDefault(); if (text) answer(text) }}>
        <label className="d-field"><span className="d-field__label">Password</span><input className="d-input" type="password" autoComplete="off" autoFocus value={text} onChange={(e) => setText(e.target.value)} /></label>
        {wrong && <Signal level="caution">It does not open with that one.</Signal>}
      </form>
    </Dialog>
  )
}
export const askPassword = (name: string, wrong: boolean) => ask<string>((answer) => <PasswordDialog {...{ name, wrong, answer }} />)

/* ───────── gone for good ───────── */

/** Asks before something is deleted with nothing kept. */
export const askForGood = (what: string, why: string) => ask<true>((answer) => (
  <Dialog open onOpenChange={(o) => !o && answer(null)} title={`Delete ${what} for good?`} text={`${why} It cannot be put back, by Demido or from your system's trash.`.trim()}
    actions={<><Button onClick={() => answer(null)}>Cancel</Button><Button variant="danger" onClick={() => answer(true)}>Delete for good</Button></>} />
))
