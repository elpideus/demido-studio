/* What came of a schedule's runs, the last first. One opens where it stands: all it said, what it changed, each with Undo, and
   the way to its answer in the session. */
import { useEffect, useState } from 'react'
import { ChevronRight } from 'lucide-react'
import { madeBy, undoMade, type Made } from '@/data/real-sessions'
import { earlierRuns, scheduleRuns, type Run, type Schedule } from '@/data/schedules'
import { toast } from '@/data/toasts'
import { wait } from '@/features/models/words'
import { Button, Glyph, Icon, Signal, Skeleton } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { clock, longTime, plural, shortTime } from '@/ui/format'
import { List } from '@/ui/list'
import { CAME, comes, gathered } from './words'

/** The runs of one schedule, the last ones read again when one begins or ends, and those before them when they are asked for. */
function useRuns(s: Schedule) {
  const [runs, setRuns] = useState<Run[] | null>(null)
  const [more, setMore] = useState(false)
  const [reading, setReading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [tries, setTries] = useState(0)
  useEffect(() => {
    let alive = true
    scheduleRuns(s.id).then((r) => {
      if (!alive) return
      setError(null)
      // What was read further back stays, joined at the last run of these. A long time away can leave a gap: then it begins anew.
      setRuns((was) => {
        const at = was?.findIndex((o) => o.id === r.runs.at(-1)?.id) ?? -1
        if (at >= 0) return [...r.runs, ...was!.slice(at + 1)]
        setMore(r.more)
        return r.runs
      })
    }, (e: Error) => { if (alive) setError(e.message) })
    return () => { alive = false }
  }, [s.id, s.last_run?.id, s.last_run?.state, s.skipped_at, tries])
  const earlier = () => {
    setReading(true)
    earlierRuns(s.id, runs!.at(-1)!.id).then((r) => { setRuns((was) => [...was!, ...r.runs.filter((n) => !was!.some((o) => o.id === n.id))]); setMore(r.more) }, (e: Error) => toast(`The earlier runs could not be read. ${e.message}`, undefined, 'task-failed')).finally(() => setReading(false))
  }
  return { runs, more, reading, earlier, error, again: () => setTries((n) => n + 1) }
}

/** What a run changed outside its conversation, from its tools' own record (DECISIONS J15). */
function Changed({ session, message }: { session: string; message: string }) {
  const [made, setMade] = useState<Made[] | null>(null)
  useEffect(() => {
    let alive = true
    // Not known is not nothing, but the answer in the session shows the same list, and says so.
    madeBy(session, message).then((m) => { if (alive) setMade(m) }, () => {})
    return () => { alive = false }
  }, [session, message])
  if (!made?.length) return null
  return (
    <div className="sch-made">
      <p>What it changed</p>
      <ul>{made.map((m) => (
        <li key={m.n} data-undone={m.undone ? '' : undefined}><span dir="auto">{m.said}</span>
          {m.undone ? <small>Undone</small> : m.can_undo ? <Button size="sm" variant="ghost" onClick={() => void undoMade(session, message, m.n).then((now) => { if (now) setMade(now) })}>Undo</Button> : <small title={m.why_not}>Cannot be undone</small>}</li>
      ))}</ul>
    </div>
  )
}

/** The line under what a run said: how it went, how long it took, and what was unusual about it. */
const aboutIt = (r: Run) => [r.note ? CAME[r.state].said : null, r.by_hand ? 'started by you' : null, r.late ? `late: it was due ${clock(r.due_at)}` : null, r.ended_at && r.state !== 'skipped' ? `took ${wait(Math.max(1, (r.ended_at - r.started_at) / 1000))}` : null].filter(Boolean).join(' · ')

function One({ run: r, session, open, toggle, onOpen }: { run: Run; session: string; open: boolean; toggle: () => void; onOpen: (message?: string) => void }) {
  const came = CAME[r.state]
  const said = r.note || came.said, about = aboutIt(r)
  return (
    <div className="sch-run" data-open={open ? '' : undefined}>
      <button type="button" className="d-row" data-item={said} aria-expanded={open} onClick={toggle}>
        <span className="d-row__lead"><Glyph name={came.glyph} label={came.said} tone={came.tone} busy={r.state === 'running'} /></span>
        <span className="d-row__text"><span className="d-row__title" dir="auto">{said}</span>{about && <span className="d-row__sub">{about}</span>}</span>
        <span className="d-row__meta" title={longTime(r.started_at)}>{shortTime(r.started_at)}</span>
        <Icon icon={ChevronRight} size="sm" />
      </button>
      {open && (
        <div className="sch-run__all">
          <p dir="auto">{r.note || (r.state === 'running' ? 'It is at work. What it does can be seen in its session.' : 'It said nothing about this run.')}</p>
          <p className="sch-note">{longTime(r.started_at)}</p>
          {r.message_id && r.state !== 'running' && <Changed session={session} message={r.message_id} />}
          <div className="app-row">
            {(r.message_id || r.state === 'running') && <Button size="sm" onClick={() => onOpen(r.message_id ?? undefined)}>{r.state === 'running' ? 'Watch it in its session' : 'Read all of it'}</Button>}
            {r.note && <Button size="sm" variant="ghost" onClick={() => void copyText(r.note)}>Copy</Button>}
          </div>
        </div>
      )}
    </div>
  )
}

/** `onOpen`: its session, at the answer of one run. */
export function Runs({ schedule: s, onOpen }: { schedule: Schedule; onOpen: (message?: string) => void }) {
  const { runs, more, reading, earlier, error, again } = useRuns(s)
  // The last one is open, and a new one takes its place, until the person opens or shuts one.
  const [open, setOpen] = useState<string | null | undefined>(undefined)
  const [spread, setSpread] = useState<string[]>([])
  if (error && !runs) return <Signal level="caution" actions={<Button size="sm" onClick={again}>Try again</Button>}>Its runs could not be read. {error}</Signal>
  if (!runs) return <Skeleton rows={3} lead />
  if (!runs.length) return <p className="sch-none">{s.state === 'on' && s.next_at ? `It has not run yet. The first time is ${comes(s.next_at)}.` : 'It has not run yet.'}</p>
  const at = open === undefined ? runs[0]!.id : open
  const one = (r: Run) => <One key={r.id} run={r} session={s.session_id} open={r.id === at} toggle={() => setOpen(r.id === at ? null : r.id)} onOpen={onOpen} />
  return (
    <>
      <div className="d-settings"><List label="Runs" className="sch-runs">
        {gathered(runs).map((g) => {
          if (!Array.isArray(g)) return one(g)
          const key = g[g.length - 1]!.id
          if (spread.includes(key) || g.some((r) => r.id === open)) return g.map(one)
          return (
            <div key={key} className="sch-run">
              <button type="button" className="d-row" data-item="Nothing new" aria-expanded={false} onClick={() => setSpread([...spread, key])}>
                <span className="d-row__lead"><Glyph name={CAME.quiet.glyph} label={CAME.quiet.said} /></span>
                <span className="d-row__text"><span className="d-row__title">Nothing new, {plural(g.length, 'time')}</span><span className="d-row__sub" dir="auto">{g[0]!.note}</span></span>
                <span className="d-row__meta" title={`${longTime(g[g.length - 1]!.started_at)} to ${longTime(g[0]!.started_at)}`}>{shortTime(g[0]!.started_at)}</span>
                <Icon icon={ChevronRight} size="sm" />
              </button>
            </div>
          )
        })}
      </List></div>
      {more && <div><Button size="sm" disabled={reading} onClick={earlier}>{reading ? 'Reading them…' : 'Show earlier runs'}</Button></div>}
    </>
  )
}
