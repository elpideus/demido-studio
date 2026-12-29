/* Schedules and monitors, from the core (DECISIONS section J). A schedule is a session of its own; it runs on
   its own, with every tool, and asks nobody anything. A monitor reads a shop's own price, by code, and says
   something only when what it watches for becomes true. What a run gave is a notice (notices.ts), and a
   message in its session (J6). */
import { useEffect, useState, useSyncExternalStore } from 'react'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'
import { clock, daysAgo, plural, shortTime, weekday } from '@/ui/format'

/** The day of a month. 1 is Monday; the last of a day of the week is -1. */
export type MonthDay = { kind: 'day'; day: number } | { kind: 'last' } | { kind: 'weekday'; nth: number; weekday: number }
export type When =
  | { kind: 'every'; minutes: number }
  | { kind: 'daily'; at: string }
  | { kind: 'weekly'; days: number[]; at: string }
  /** Several times a day; `days` empty: on all of them. */
  | { kind: 'times'; at: string[]; days: number[] }
  | { kind: 'monthly'; on: MonthDay; at: string }
  | { kind: 'once'; at_ms: number }
export type Price = { kind: 'below'; below: number } | { kind: 'above'; above: number } | { kind: 'drops' }
export interface Watch { url: string; price: Price }
export interface Understood { what: string; when: When | null; when_said: string | null; watch: Watch | null; watch_said: string | null; ends_at: number | null; gives: Source[]; notes: string[] }
/** Where a schedule's runs get what is new since the last one (J18): all accounts or chats when none is named. */
export type Source = { kind: 'mail'; account: string | null } | { kind: 'chats'; chat: string | null } | { kind: 'folder'; path: string } | { kind: 'page'; url: string }
/** What kind of thing kept a run from being done, or paused a schedule (J19). */
export type Why = 'you' | 'limit' | 'server' | 'model' | 'time' | 'busy' | 'stopped' | 'page' | 'news' | 'tools' | 'rule' | 'answer' | 'fault'
/** What is told of its runs: every one, only what went wrong, or nothing (J22). */
export type Tell = 'all' | 'trouble' | 'never'
export interface Run {
  id: string; schedule_id: string; due_at: number; started_at: number; ended_at: number | null
  state: 'running' | 'done' | 'failed' | 'told' | 'quiet' | 'skipped'; late: boolean; by_hand: boolean; message_id: string | null; note: string
  why: Why | null
}
export interface Watched { first: number | null; last: number | null; currency: string | null; holds: boolean; line: string | null }
export interface Schedule {
  id: string; session_id: string; what: string; said: string; when: When; when_said: string; watch: Watch | null; watch_said: string | null
  state: 'on' | 'paused' | 'done'; paused_why: string | null; paused_kind: Why | null; next_at: number | null; last_run_at: number | null; failures: number
  /** One that runs only once, is due and could not run yet: since when it waits, and what for. */
  waits_since: number | null; waits_for: string | null; waits_kind: Why | null
  /** No run after this moment, or after so many (J20). */
  ends_at: number | null; most_runs: number | null; runs_done: number
  /** The run to come that the person left out (J21). */
  skipped_at: number | null
  tell: Tell; gives: Source[]; only_new: boolean
  /** Deleted then: it can be brought back for 30 days (J23). */
  deleted_at: number | null
  watched: Watched | null; limit_month_usd: number | null; spent_month_usd: number; created_at: number; updated_at: number; model: string; last_run: Run | null
}
/** What of a schedule can be set. For a change: what is left out stays as it is. */
interface Settable { what?: string; when?: When; watch?: Watch | null; limit_month_usd?: number | null; ends_at?: number | null; most_runs?: number | null; tell?: Tell; gives?: Source[]; only_new?: boolean }
export interface NewSchedule extends Settable { said: string; what: string; when: When; model?: string | null; folder?: string | null }
export interface ChangedSchedule extends Settable { watch?: Watch; state?: 'on' | 'paused' }

export const understand = (text: string) => coreSend<Understood>('POST', '/schedules/understand', { text })
export const makeSchedule = (s: NewSchedule) => coreSend<Schedule>('POST', '/schedules', s)
export const changeSchedule = (id: string, change: ChangedSchedule) => coreSend<Schedule>('PATCH', `/schedules/${id}`, change)
export const deleteSchedule = (id: string) => coreSend<Schedule>('DELETE', `/schedules/${id}`)
export const restoreSchedule = (id: string) => coreSend<Schedule>('POST', `/schedules/${id}/restore`)
/** Leaves the next run out, or takes it back in. */
export const skipNext = (id: string) => coreSend<Schedule>('POST', `/schedules/${id}/skip`)
export const unskip = (id: string) => coreSend<Schedule>('DELETE', `/schedules/${id}/skip`)
export const runSchedule = (id: string) => coreSend<Schedule>('POST', `/schedules/${id}/run`)
export const scheduleRuns = (id: string) => coreGet<{ schedule: Schedule; runs: Run[]; more: boolean; running: boolean }>(`/schedules/${id}`)
/** The runs before one of them, the last first. */
export const earlierRuns = (id: string, before: string) => coreGet<{ runs: Run[]; more: boolean }>(`/schedules/${id}/runs?before=${encodeURIComponent(before)}`)

const KINDS = ['created', 'changed', 'deleted', 'restored', 'started', 'ran', 'waiting', 'skipped', 'unskipped', 'moved'].map((kind) => `schedule.${kind}`)

/** Every schedule, and those deleted that can be brought back, read again whenever one is made, changed, deleted, starts or
    ends a run. */
export function useSchedules(): { list: Schedule[] | null; deleted: Schedule[]; error: string | null; running: Set<string>; again: () => void } {
  const [list, setList] = useState<Schedule[] | null>(null)
  const [deleted, setDeleted] = useState<Schedule[]>([])
  const [error, setError] = useState<string | null>(null)
  const [running, setRunning] = useState<Set<string>>(new Set())
  const [tick, setTick] = useState(0)
  useEffect(() => {
    let alive = true
    coreGet<Schedule[]>('/schedules').then((l) => { if (alive) { setList(l); setError(null) } }, (e: Error) => { if (alive) setError(e.message) })
    // Not read, those of before stay: the list itself says that the core does not answer.
    coreGet<Schedule[]>('/schedules/deleted').then((l) => { if (alive) setDeleted(l) }, () => {})
    return () => { alive = false }
  }, [tick])
  useEffect(() => {
    const offs = KINDS.map((kind) => onCoreEvent(kind, (e) => {
      if (kind === 'schedule.started' && e.subject) setRunning((r) => new Set(r).add(e.subject!))
      if ((kind === 'schedule.ran' || kind === 'schedule.waiting') && e.subject) setRunning((r) => { const n = new Set(r); n.delete(e.subject!); return n })
      setTick((t) => t + 1)
    }))
    // A run that ended while the news was away would be shown as running for good: each is asked about.
    offs.push(onMissed(() => {
      setTick((t) => t + 1)
      setRunning((r) => {
        for (const id of r) void scheduleRuns(id).then((s) => { if (!s.running) setRunning((now) => { const n = new Set(now); n.delete(id); return n }) }, () => {})
        return r
      })
    }))
    return () => offs.forEach((off) => off())
  }, [])
  return { list, deleted, error, running, again: () => setTick((t) => t + 1) }
}

/* Notices on the desktop too, from the browser, while the window is not being looked at (J6). Asked for by
   the person, who the browser then asks for its permission; remembered in this browser. In the desktop app
   the app shows its own (DECISIONS F7), and the page offers none: `shell`. */
const DESKTOP_KEY = 'demido-schedule-desktop-notices'
/** Set by the desktop app on every page of its window (apps/desktop). */
export const inTheDesktopApp = (): boolean => Boolean((window as { __DEMIDO_DESKTOP__?: { notices?: boolean } }).__DEMIDO_DESKTOP__?.notices)
export function desktopNotices(): 'on' | 'off' | 'blocked' | 'none' | 'shell' {
  if (inTheDesktopApp()) return 'shell'
  if (typeof Notification === 'undefined' || !window.isSecureContext) return 'none'
  if (Notification.permission === 'denied') return 'blocked'
  try { return localStorage.getItem(DESKTOP_KEY) === '1' && Notification.permission === 'granted' ? 'on' : 'off' } catch { return 'off' }
}
export async function setDesktopNotices(on: boolean): Promise<'on' | 'off' | 'blocked' | 'none' | 'shell'> {
  const now = desktopNotices()
  if (now === 'none' || now === 'shell') return now
  if (on && Notification.permission !== 'granted') await Notification.requestPermission()
  try { localStorage.setItem(DESKTOP_KEY, on && Notification.permission === 'granted' ? '1' : '0') } catch {}
  follow.forEach((f) => f())
  return desktopNotices()
}
const follow = new Set<() => void>()
/** How it stands, followed: it is chosen in two places, in Schedules and at the bell. */
export const useDesktopNotices = () => useSyncExternalStore((f) => { follow.add(f); return () => void follow.delete(f) }, desktopNotices)

/** A time to come, as people say it, by a clock of 24 hours in every browser: "in 20 minutes", "today at 07:00", "tomorrow at
    07:00", "Tue 29 Dec at 07:00", with the year where it is another one. */
export function whenFromNow(ms: number, now = Date.now()): string {
  const minutes = Math.round((ms - now) / 60_000), days = -daysAgo(ms, now)
  if (minutes <= 0) return 'now'
  if (minutes < 60) return `in ${plural(minutes, 'minute')}`
  return `${days === 0 ? 'today' : days === 1 ? 'tomorrow' : `${weekday(ms)} ${shortTime(ms, now)}`} at ${clock(ms)}`
}
