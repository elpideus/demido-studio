/* The search within the open chat: what was found in a list under its box, and one after the other with Enter. What is on
   this computer is found as one types; the service, which has all of the chat, is asked when the person says so. */
import { useEffect, useRef, useState } from 'react'
import { CalendarDays, ChevronDown, ChevronUp, CloudDownload, Search, X } from 'lucide-react'
import { coreGet } from '@/data/core'
import { Button, Glyph, Icon, Tip } from '@/ui'
import { shortTime } from '@/ui/format'
import { List, Row, Some } from '@/ui/list'
import { base, type Line } from './chat'
import { Found } from './list'
import { findPath, type FoundPage } from './whole'
import { plainWords } from './words'

export function FindHere({ account, chat, topic, name, service, serviceName, nameFor, onJump, onDay, onClose }: { account: string; chat: string; topic: string | null; name: string; service: string; /** Who is asked for the rest; none: what is here is all there is. */ serviceName: string | null; nameFor: (id?: string | null) => string; onJump: (l: Line) => void; /** To choose a day to go to. */ onDay: () => void; onClose: () => void }) {
  const [what, setWhat] = useState('')
  const [found, setFound] = useState<Line[] | null>(null)
  const [at, setAt] = useState(-1)
  const [problem, setProblem] = useState<string | null>(null)
  /** How the asking of the service stands, and the oldest it gave. */
  const [deep, setDeep] = useState<{ state: 'busy' | 'some' | 'all'; total?: number | null; last?: string } | null>(null)
  const now = useRef('')
  now.current = what
  useEffect(() => {
    setAt(-1)
    setProblem(null)
    setDeep(null)
    if (!what.trim()) { setFound(null); return }
    let alive = true
    const t = window.setTimeout(() => void coreGet<Line[]>(`${base(account)}/search?q=${encodeURIComponent(what.trim())}&chat=${encodeURIComponent(chat)}`).then((l) => { if (alive) setFound([...l].sort((a, b) => b.at - a.at)) }, (e: Error) => { if (alive) { setFound(null); setProblem(e.message) } }), 250)
    return () => { alive = false; window.clearTimeout(t) }
  }, [what, chat])
  const ask = async () => {
    const words = what
    setProblem(null)
    setDeep((d) => ({ ...d, state: 'busy' }))
    try {
      const page = await coreGet<FoundPage>(findPath(account, chat, { q: words.trim(), before: deep?.last, topic }))
      if (now.current !== words) return
      setFound((was) => [...(was ?? []).filter((l) => !page.lines.some((x) => x.id === l.id)), ...page.lines].sort((a, b) => b.at - a.at))
      setDeep((d) => ({ state: page.more ? 'some' : 'all', total: page.total ?? d?.total, last: page.lines.at(-1)?.id ?? d?.last }))
    } catch (e) { if (now.current === words) { setProblem((e as Error).message); setDeep(null) } }
  }
  const whole = useRef<HTMLDivElement>(null)
  // The keyboard goes back to the box, not nowhere.
  const close = () => { const box = whole.current?.closest('.scr__main')?.querySelector<HTMLElement>('.d-composer__input'); onClose(); box?.focus() }
  const go = (to: number) => {
    if (!found?.length) return
    const next = (to + found.length) % found.length
    setAt(next)
    onJump(found[next]!)
  }
  return (
    <div className="wa__find" ref={whole} onKeyDown={(e) => { if (e.key === 'Escape' && !e.defaultPrevented) { e.preventDefault(); close() } }}>
      <div className="wa__find-bar">
        <span className="d-find" role="search">
          <Icon icon={Search} size="sm" />
          <input autoFocus type="search" aria-label={`Search in ${name}`} placeholder={`Search in ${name}`} value={what} spellCheck={false} autoComplete="off" onChange={(e) => setWhat(e.target.value)}
            onKeyDown={(e) => { if (e.nativeEvent.isComposing) return; if (e.key === 'Enter') { e.preventDefault(); go(at + (e.shiftKey ? -1 : 1)) } }} />
        </span>
        {found && <span className="wa__find-n" role="status">{!found.length ? 'Nothing' : at < 0 ? `${Math.max(found.length, deep?.total ?? 0)} found` : `${at + 1} of ${Math.max(found.length, deep?.total ?? 0)}`}</span>}
        <Tip label="Go to a day" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Go to a day" onClick={onDay}><Icon icon={CalendarDays} size="sm" /></Button></Tip>
        <Tip label="Older" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="The one before" disabled={!found?.length} onClick={() => go(at + 1)}><Icon icon={ChevronUp} size="sm" /></Button></Tip>
        <Tip label="Newer" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="The one after" disabled={!found?.length} onClick={() => go(at < 0 ? -1 : at - 1)}><Icon icon={ChevronDown} size="sm" /></Button></Tip>
        <Tip label="Close" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Close the search" onClick={close}><Icon icon={X} size="sm" /></Button></Tip>
      </div>
      {found && (found.length > 0 || serviceName) && (
        <div className="wa__find-list scr__scroll">
          {found.length > 0 && <List label="Found in this chat">
            <Some of={found} first={50}>{(l, i) => <Row key={l.id} name={l.mine ? 'You' : l.from_name || nameFor(l.from_id)} title={l.mine ? 'You' : l.from_name || nameFor(l.from_id)} sub={<Found text={plainWords(l.text, service, nameFor)} what={what} />} end={shortTime(l.at)} current={i === at} opens={false} onSelect={() => { setAt(i); onJump(l) }} />}</Some>
          </List>}
          {!found.length && <p className="app-empty">{deep?.state === 'all' ? 'No message in this chat holds that.' : 'No message on this computer holds that.'}</p>}
          {serviceName && (deep?.state === 'busy' ? <p className="wa__find-more" role="status"><Glyph name="task-running" busy /> {serviceName} is looking…</p>
            : deep?.state !== 'all' && <Button size="sm" variant="ghost" className="wa__find-more" onClick={() => void ask()}><Icon icon={CloudDownload} size="sm" />{deep ? 'Find older ones' : `Look in all of the chat at ${serviceName}`}</Button>)}
        </div>
      )}
      {problem && <p className="wa__find-none" role="alert">Not searched. {problem}</p>}
      {found?.length === 0 && !serviceName && <p className="wa__find-none">No message here holds that.</p>}
    </div>
  )
}
