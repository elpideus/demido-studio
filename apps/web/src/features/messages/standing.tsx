/* How an account's or a bot's connection to its service stands (the core's connection.rs keeps it), said in one line.

   Nothing when it is connected, and nothing for the few seconds in which one that broke is usually back. After that:
   what is the matter, what happens next and when, and the one thing the person can do about it. */
import { useEffect, useReducer, useState } from 'react'
import { useNavigate } from 'react-router'
import { KeyRound, Link2, PlugZap, Unplug } from 'lucide-react'
import { announce } from '@/data/announce'
import { coreSend, onCoreEvent } from '@/data/core'
import { change } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, cx, Icon } from '@/ui'
import './delivery.css'

export interface Standing {
  state: 'connecting' | 'connected' | 'waiting' | 'locked' | 'refused' | 'stopped'
  since: number
  why: string | null
  /** When it is tried again by itself, if it is. */
  again_at: number | null
  tries: number
}
/** An account or a bot, as far as its connection goes. */
export interface Connected { id: string; name: string; service: string; running: boolean; problem: string | null; connection?: Standing | null; state?: string }

/** Away for less than this is not worth a word. */
export const BLINK_MS = 4000

/** By how much this computer's clock is ahead of the core's, which may be another computer. */
let ahead = 0

/** Keeps how each one of a list stands as the core tells it, without reading the list again. */
export function useStandings(list: string, kind: 'linked' | 'bot') {
  useEffect(() => onCoreEvent(`${kind}.connection`, (e) => {
    if (e.at && Math.abs(Date.now() - e.at) > 2000) ahead = Date.now() - e.at
    const now = e.data as unknown as Standing
    change<Connected[]>(list, (all) => all?.map((x) => (x.id === e.subject ? { ...x, connection: now, running: now.state === 'connected', problem: now.state === 'connected' ? null : now.why } : x)))
  }), [list, kind])
}

/** `null`: connected, or being linked, which has a screen of its own. A link its service ended has no connection. */
export function standingOf(x: Connected): Standing | null {
  if (x.state === 'linking' || x.connection?.state === 'connected') return null
  if (x.connection && x.state !== 'gone') return x.connection
  if (x.state === 'gone') return { state: 'refused', since: 0, why: x.connection?.why ?? x.problem, again_at: null, tries: 0 }
  return x.running ? null : { state: 'stopped', since: 0, why: x.problem, again_at: null, tries: 0 }
}

/** Since when each has been away. A try is a new state to the core, and not a return. */
const away = new Map<string, number>()
/** How it stands, once it has been away for longer than a blink. */
export function useAway(x: Connected): Standing | null {
  const standing = standingOf(x)
  const [, draw] = useReducer((n: number) => n + 1, 0)
  if (!standing) away.delete(x.id)
  else if (!away.has(x.id)) away.set(x.id, standing.tries > 1 ? 0 : Math.min(standing.since + ahead, Date.now()))
  const long = standing ? Date.now() - away.get(x.id)! >= BLINK_MS : false
  useEffect(() => {
    if (!standing || long) return
    const t = setTimeout(draw, away.get(x.id)! + BLINK_MS - Date.now() + 10)
    return () => clearTimeout(t)
  }, [x.id, !standing, long])
  return long ? standing : null
}

/** Whole seconds until a time of the core's, counted while it is shown. */
function useSeconds(until: number | null): number | null {
  const [, draw] = useReducer((n: number) => n + 1, 0)
  const left = until === null ? null : Math.ceil((until + ahead - Date.now()) / 1000)
  useEffect(() => {
    if (left === null || left <= 0) return
    const t = setTimeout(draw, 1000)
    return () => clearTimeout(t)
  })
  return left
}
const inTime = (s: number) => (s <= 0 ? 'in a moment' : s < 90 ? `in ${s} ${s === 1 ? 'second' : 'seconds'}` : `in ${Math.round(s / 60)} minutes`)

/** What is the matter, and what happens next. */
function wordsOf(service: string, s: Standing, ended: boolean, left: number | null): { matter: string; next: string } {
  const why = s.why?.trim() ?? ''
  if (ended) return { matter: why || `${service} ended this link.`, next: 'Link the account again to go on.' }
  switch (s.state) {
    case 'connecting':
      return { matter: '', next: `Demido is connecting to ${service} now.` }
    // What broke is the computers' own words, and Demido sees to it by itself: it is there to be read, and not said.
    case 'waiting':
      return { matter: '', next: left === null ? 'Demido is connecting again.' : `Demido tries again ${inTime(left)}.` }
    case 'locked':
      return s.again_at === null
        ? { matter: 'Its key is in the vault, which is locked.', next: 'Unlock the vault, and it connects by itself.' }
        : { matter: 'Its key is in this computer’s keyring, which did not give it.', next: `Unlock the keyring if it is locked. Demido looks again ${inTime(left ?? 0)}.` }
    case 'refused':
      return { matter: why || `${service} does not let it in.`, next: '' }
    default:
      return { matter: why, next: '' }
  }
}

/** Those a screen reader was told are away: it is told when they are back. */
const told = new Set<string>()

/** The line itself, or nothing. `named`: with its name, where there are several. */
export function StandingLine({ of: x, kind, service, named, onLinkAgain, card }: { of: Connected; kind: 'linked' | 'bots'; service: string; named?: boolean; onLinkAgain?: () => void; card?: boolean }) {
  const s = useAway(x)
  const navigate = useNavigate()
  const [asking, setAsking] = useState(false)
  const left = useSeconds(s && (s.state === 'waiting' || s.state === 'locked') ? s.again_at : null)
  const ended = x.state === 'gone'
  const who = named || kind === 'bots' ? x.name : service
  const connected = !standingOf(x)
  useEffect(() => {
    if (s && !told.has(x.id)) { told.add(x.id); announce(ended ? `${who}: the link has ended.` : `${who} is not connected.`) }
    else if (connected && told.delete(x.id)) announce(`${who} is connected again.`)
  }, [Boolean(s), connected])
  if (!s) return null
  const { matter, next } = wordsOf(service, s, ended, left)
  const connect = async () => {
    setAsking(true)
    await coreSend('POST', `/${kind}/${encodeURIComponent(x.id)}/connect`).catch((e: Error) => toast(`Not connected. ${e.message}`, undefined, 'task-failed'))
    setAsking(false)
  }
  const vault = s.state === 'locked' && s.again_at === null
  const broke = (s.state === 'waiting' || s.state === 'connecting') && s.why ? s.why : undefined
  return (
    <div className={cx('std', card && 'std--card')} data-tone={ended || s.state === 'refused' || s.state === 'stopped' ? 'stopped' : undefined} role="group" aria-label={`${who}: connection`}>
      <Icon icon={s.state === 'locked' ? KeyRound : s.state === 'connecting' ? PlugZap : Unplug} size="sm" />
      <p className="std__text" title={broke}><strong>{ended ? `${named ? `${x.name}: this` : 'This'} link has ended.` : `${named ? `${x.name} is n` : 'N'}ot connected.`}</strong> {matter} {next}</p>
      {ended ? onLinkAgain && <Button size="sm" onClick={onLinkAgain}><Icon icon={Link2} size="sm" />Link again…</Button>
        : vault ? <Button size="sm" onClick={() => navigate('/providers')}>Unlock…</Button>
        : <span className="std__do">
          <Button size="sm" disabled={asking || s.state === 'connecting'} onClick={() => void connect()}>Connect now</Button>
          {/* The service does not let this link in: another one may be what it takes. */}
          {s.state === 'refused' && onLinkAgain && <Button size="sm" variant="ghost" onClick={onLinkAgain}>Link again…</Button>}
        </span>}
    </div>
  )
}

/** A small mark on an account or a bot that is not connected, where several things are listed. */
export function StandingMark({ of: x }: { of: Connected }) {
  const s = useAway(x)
  return s && <span className="std__mark" data-tone={x.state === 'gone' || s.state === 'refused' || s.state === 'stopped' ? 'stopped' : undefined}><Icon icon={Unplug} size="sm" label={x.state === 'gone' ? 'The link has ended' : 'Not connected'} /></span>
}
