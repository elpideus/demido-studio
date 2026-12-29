/* That Demido is away, and why, as far as that is known. The connection itself (data/core.ts) only knows that nothing
   answers. The core says why as it stops (`server.stopping`, DECISIONS F44): that is kept here for as long as it is away, so
   that the card (away.tsx) can say what is going on. */
import { useEffect, useMemo, useState } from 'react'
import { create } from 'zustand'
import { connectNow, look, onCoreEvent, onMissed, useConnection, useCore } from '@/data/core'
import { reloadWindow } from './reload'

export type Reason = 'stopped' | 'ended' | 'restarting' | 'updating' | 'back'
/** `waiting`: it has not answered since this window opened. `lost`: it did, and does not any more. `newer`: it is back
    as another version than this window. */
export type Away = { is: 'waiting' } | { is: 'lost'; reason: Reason | null; version: string | null } | { is: 'newer'; version: string }

interface Why { reason: Reason | null; version: string | null; newer: string | null }
const NOTHING: Why = { reason: null, version: null, newer: null }
const useWhy = create<Why>(() => NOTHING)

/** A reason nothing followed is about another time: the news tells again what was missed, also that it stopped. */
const HOLDS_MS = 20_000
/** Asked this often whether it is back, for a minute; then less. The connection's own pauses grow to half a minute. */
const ASK_MS = 2000
const ASK_LATER_MS = 10_000

const WHY: Record<string, Reason> = { asked: 'stopped', system: 'ended', restart: 'restarting', update: 'updating', back: 'back' }

let holding: ReturnType<typeof setTimeout> | null = null
function because(reason: Reason, version: string | null = null) {
  useWhy.setState({ reason, version })
  if (holding) clearTimeout(holding)
  holding = setTimeout(() => { if (!useConnection.getState().lost) useWhy.setState({ reason: null, version: null }) }, HOLDS_MS)
}

/** The version that answers, or null when none does. */
const answering = () => fetch('/api/v1/health', { headers: { accept: 'application/json' }, signal: AbortSignal.timeout(5000) })
  .then(async (r) => (r.ok ? ((await r.json()) as { status?: string; version?: string }) : null))
  .then((h) => (h?.status === 'ok' ? String(h.version) : null), () => null)

/** The version this window asked to be installed: it loads itself again once that one answers. */
let asked: string | null = null
export const awaitVersion = (version: string) => { asked = version }

async function back() {
  useWhy.setState({ reason: null, version: null })
  const [now, was] = [await answering(), await look()]
  if (!now || was.state !== 'ready' || now === was.version) return
  if (asked === now && (await reloadWindow())) return
  useWhy.setState({ newer: now })
}
/** The person goes on with this window as it is. */
export const keepWindow = () => useWhy.setState({ newer: null })

/** Asks until it is back. Not where this browser was signed out: it answers then, and lets nothing through. */
function askUntilBack() {
  const since = Date.now()
  const ask = async () => {
    if (!useConnection.getState().lost) return
    const there = !useConnection.getState().signedOut && (await answering()) !== null
    if (there && useConnection.getState().lost) connectNow()
    // A connection being made is given time.
    setTimeout(() => void ask(), there || Date.now() - since > 60_000 ? ASK_LATER_MS : ASK_MS)
  }
  setTimeout(() => void ask(), ASK_MS)
}

let following = false
function follow() {
  if (following) return
  following = true
  onCoreEvent('server.stopping', (e) => because(WHY[String(e.data.kind)] ?? 'stopped', typeof e.data.version === 'string' ? e.data.version : null))
  onMissed(() => void back())
  useConnection.subscribe((now, before) => { if (now.lost && !before.lost) askUntilBack() })
}

/** How long it may be away before it is said what to do. One that was stopped comes back only when somebody starts it. */
const PATIENCE_MS: Record<Reason | 'unknown', number> = { stopped: 0, ended: 0, unknown: 30_000, restarting: 60_000, updating: 180_000, back: 120_000 }

/** Whether Demido is away, and whether that has taken longer than it should. */
export function useAway(): { away: Away | null; long: boolean } {
  useEffect(follow, [])
  const core = useCore()
  const { lost, signedOut } = useConnection()
  const { reason, version, newer } = useWhy()
  const waiting = core.state === 'looking' && Boolean(core.slow)
  const gone = lost && !signedOut
  const away = useMemo<Away | null>(() => (waiting ? { is: 'waiting' } : gone ? { is: 'lost', reason, version } : newer ? { is: 'newer', version: newer } : null), [waiting, gone, reason, version, newer])
  const [long, setLong] = useState(false)
  const kind = waiting ? 'unknown' : gone ? (reason ?? 'unknown') : null
  useEffect(() => {
    setLong(false)
    if (!kind) return
    const t = setTimeout(() => setLong(true), PATIENCE_MS[kind])
    return () => clearTimeout(t)
  }, [kind])
  return { away, long }
}

const isHere = () => /^(localhost|127\.0\.0\.1|\[::1\]|.*\.localhost)$/.test(location.hostname)
/** Whether this device has no network, where Demido is on another computer. */
export function useOffline(): boolean {
  const now = () => !navigator.onLine && !isHere()
  const [offline, setOffline] = useState(now)
  useEffect(() => {
    const on = () => setOffline(now())
    window.addEventListener('online', on)
    window.addEventListener('offline', on)
    return () => { window.removeEventListener('online', on); window.removeEventListener('offline', on) }
  }, [])
  return offline
}
