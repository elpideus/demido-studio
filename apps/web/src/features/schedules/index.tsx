/* Schedules, from the core (DECISIONS section J): work Demido does by itself at a time the person set, and monitors that watch a
   price. Each is a session of its own, which runs with nobody there to ask (J2).
   Left: all of them, those that are on, paused, or went wrong. Middle: the one that is open. The address says which:
   `/schedules/<id>`. */
import { useEffect, useMemo, useState } from 'react'
import { useNavigate, useParams } from 'react-router'
import { BellOff, BellRing, CalendarClock, CircleCheck, CirclePause, CirclePlay, List as ListIcon, Plus, SearchX, Trash2, TriangleAlert, type LucideIcon } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { answers } from '@/data/find'
import { useCalled } from '@/data/model-names'
import { useReal } from '@/data/real-sessions'
import { changeSchedule, deleteSchedule, desktopNotices, restoreSchedule, runSchedule, setDesktopNotices, skipNext, unskip, useDesktopNotices, useSchedules, type Schedule } from '@/data/schedules'
import { toast } from '@/data/toasts'
import { FromTop, Inside, OnlyNarrow, StayInList } from '@/features/tools/part'
import { Button, Empty, Glyph, Icon, Signal, Skeleton, Tip } from '@/ui'
import { ago, longTime } from '@/ui/format'
import { Find, Group, List, Place, Row, Some } from '@/ui/list'
import { Main, Screen, Side } from '@/ui/screen'
import { useSearched } from '@/ui/searched'
import { Examples, type Example } from './examples'
import { Change, Make, type Whole } from './make'
import { DeletedPage, menuOf, ScheduleDetails, SchedulePage, type Acts } from './page'
import { comes, comesShort, inShort, nameOf, standing } from './words'
import './schedules.css'

type Which = 'all' | 'on' | 'paused' | 'wrong' | 'done' | 'deleted'
const PLACES: { id: Which; name: string; icon: LucideIcon; label: string; none: string }[] = [
  { id: 'all', name: 'All schedules', icon: ListIcon, label: 'The next to run first', none: '' },
  { id: 'on', name: 'On', icon: CirclePlay, label: 'The next to run first', none: 'None is on.' },
  { id: 'paused', name: 'Paused', icon: CirclePause, label: 'Not running', none: 'None is paused.' },
  { id: 'wrong', name: 'Went wrong', icon: TriangleAlert, label: 'To look at', none: 'Nothing went wrong.' },
  { id: 'done', name: 'Finished', icon: CircleCheck, label: 'Not running again', none: 'None has finished.' },
  { id: 'deleted', name: 'Deleted', icon: Trash2, label: 'Kept for 30 days', none: 'None was deleted in the last 30 days.' },
]

const NOTICES: Record<ReturnType<typeof desktopNotices>, string> = {
  on: 'Notices on the desktop: on. What a run has to say, and all else Demido tells you, is said there too while Demido is behind other windows.',
  off: 'Notices on the desktop: off. What a run has to say, and all else Demido tells you, is only told in this window.',
  blocked: 'Notices are blocked for this page in the browser’s own settings.',
  none: 'This browser cannot show notices on the desktop from this address.',
  shell: 'The desktop app shows a notice for each run that has something to say, while its window is not in front.',
}
/** Notices on the desktop, turned on and off; where they cannot be, a press says why. */
function Notices() {
  const now = useDesktopNotices()
  const on = now === 'on' || now === 'shell'
  const press = () => {
    if (now === 'on' || now === 'off') void setDesktopNotices(now === 'off').then((then) => { if (then === 'blocked') toast(NOTICES.blocked) })
    else toast(NOTICES[now])
  }
  return <Tip label={NOTICES[now]} side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="Notices on the desktop" pressed={on} onClick={press}><Icon icon={on ? BellRing : BellOff} /></Button></Tip>
}

type Doing = { what: 'make'; from?: Whole; example?: Example } | { what: 'change'; schedule: Whole } | null

export function Schedules() {
  const go = useNavigate()
  const { list: read, deleted: gone, error, running, again } = useSchedules()
  const sessions = useReal((s) => s.list)
  const called = useCalled()
  const asked = useParams()['*'] ?? ''
  const [which, setWhich] = useState<Which>('all')
  const [q, setQ] = useSearched()
  const [doing, setDoing] = useState<Doing>(null)
  // One just made is opened before the list that has it is read.
  const [fresh, setFresh] = useState<string | null>(null)

  // A schedule's model and folder are its session's, which may be changed there without a word about the schedule.
  const [list, deleted] = useMemo(() => {
    const by = new Map(sessions?.map((s) => [s.id, s]))
    const whole = (s: Schedule): Whole => ({ ...s, model: by.get(s.session_id)?.model ?? s.model, folder: by.get(s.session_id)?.folder ?? null })
    return [read?.map(whole) ?? null, gone.map(whole)]
  }, [read, gone, sessions])
  const runs = (s: Whole) => running.has(s.id) || s.last_run?.state === 'running'
  const isIn = (s: Whole, place: Which) => (place === 'deleted') === Boolean(s.deleted_at) && (place === 'all' || place === 'deleted' || (place === 'wrong' ? Boolean(standing(s, runs(s)).wrong) : s.state === place))
  const needle = q.trim()
  const everyOne = [...list ?? [], ...deleted]
  const shown = everyOne.filter((s) => (needle ? !s.deleted_at &&  answers(needle, nameOf(s), `${s.said} ${s.when_said} ${s.watch ? `monitor price ${s.watch.url}` : ''} ${called(s.model)} ${s.model} ${s.folder ?? ''} ${standing(s, runs(s)).said}`) : isIn(s, which)))
  const open = asked ? everyOne.find((s) => s.id === asked) : shown[0] ?? list?.[0]

  useEffect(() => { if (fresh && list?.some((s) => s.id === fresh)) setFresh(null) }, [fresh, list])

  const tried = (ask: Promise<unknown>, then?: () => void) => void ask.then(() => { again(); then?.() }, (e: Error) => toast(`Not done. ${e.message}`, undefined, 'task-failed'))
  const acts: Acts = {
    run: (s) => tried(runSchedule(s.id)),
    pause: (s) => tried(changeSchedule(s.id, { state: 'paused' }), () => toast(`Paused: ${inShort(s)}`, { label: 'Undo', run: () => acts.on(s) })),
    on: (s) => tried(changeSchedule(s.id, { state: 'on' })),
    change: (schedule) => setDoing({ what: 'change', schedule }),
    copy: (from) => setDoing({ what: 'make', from }),
    remove: (s) => tried(deleteSchedule(s.id), () => {
      if (s.id === asked) go('/schedules', { replace: true })
      toast(`Deleted: ${inShort(s)}`, { label: 'Undo', run: () => acts.restore(s) })
    }),
    skip: (s) => tried(skipNext(s.id), () => toast(`Left out: ${inShort(s)}, ${comes(s.next_at!)}`, { label: 'Undo', run: () => acts.unskip(s) })),
    unskip: (s) => tried(unskip(s.id)),
    restore: (s) => tried(restoreSchedule(s.id), () => { setWhich('all'); go(`/schedules/${s.id}`) }),
    session: (s, message) => go(`/sessions/${s.session_id}`, message ? { state: { at: message, hit: '', asked: Date.now() } } : undefined),
  }
  const close = () => setDoing(null)
  const place = PLACES.find((p) => p.id === which)!

  const row = (s: Whole) => {
    if (s.deleted_at) return <Row key={s.id} name={nameOf(s)} title={nameOf(s)} lead={<Icon icon={Trash2} />} sub={`Deleted ${ago(s.deleted_at)}`} quiet current={open?.id === s.id} onSelect={() => go(`/schedules/${s.id}`)} menu={menuOf(s, false, acts)} />
    const now = standing(s, runs(s))
    return (
      <Row key={s.id} name={nameOf(s)} title={nameOf(s)} lead={<Glyph name={now.glyph} tone={now.tone} busy={now.busy} label={now.said} />} sub={now.wrong || s.state === 'paused' ? `${now.said} · ${s.when_said}` : s.when_said} quiet={s.state !== 'on'}
        end={s.state === 'on' && s.next_at && !now.busy ? <span title={longTime(s.next_at)}>{comesShort(s.next_at)}</span> : undefined} current={open?.id === s.id} onSelect={() => go(`/schedules/${s.id}`)} menu={menuOf(s, runs(s), acts)} />
    )
  }
  // What stands where a schedule would: beside the list, or in its place where one column shows at a time.
  const blank = error && !list ? <Signal level="caution" actions={<Button size="sm" onClick={again}>Try again</Button>}>The schedules could not be read. {error}</Signal>
    : !list || asked === fresh ? <Skeleton rows={5} />
    : list.length ? <Empty icon={SearchX} title="This schedule is not here now" text="It may have been deleted. What its runs wrote is still in its session." action={<Button onClick={() => go('/schedules')}>See the others</Button>} />
    : <div className="sch-first"><Empty icon={CalendarClock} title="Work that is done without you" text="Say what should happen, and when: “Give me my email report every morning at 7”. Or give a shop’s page and a price, and Demido tells you when it is reached." action={<Button variant="primary" onClick={() => setDoing({ what: 'make' })}><Icon icon={Plus} />New schedule</Button>} /><Examples onPick={(example) => setDoing({ what: 'make', example })} /></div>
  const some = Boolean(list?.length || deleted.length)
  return (
    <Screen name="schedules" place={asked || undefined} start={asked ? 'main' : 'list'} details={open && !open.deleted_at && <ScheduleDetails schedule={open} running={runs(open)} acts={acts} />}>
      <Side icon={CalendarClock} title="Schedules"
        actions={<><Tip label="New schedule" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="New schedule" onClick={() => setDoing({ what: 'make' })}><Icon icon={Plus} /></Button></Tip><Notices /></>}
        find={list && list.length > 0 && <Find value={q} onChange={setQ} label="Search schedules" onEnter={() => { if (needle && shown[0]) go(`/schedules/${shown[0].id}`) }} />}>
        {!list && !error && <Skeleton rows={5} lead />}
        {(list ? !list.length && which !== 'deleted' : error) && <OnlyNarrow>{blank}</OnlyNarrow>}
        {list && some && (
          <List label="Schedules">
            {!needle && PLACES.filter((p) => (p.id === 'done' || p.id === 'deleted' ? which === p.id || everyOne.some((s) => isIn(s, p.id)) : true)).map((p) => (
              <Place key={p.id} icon={p.icon} name={p.name} opens={false} current={which === p.id} onSelect={() => setWhich(p.id)} count={everyOne.filter((s) => isIn(s, p.id)).length} tone={p.id === 'wrong' ? 'caution' : undefined} />
            ))}
            <FromTop words={needle} /><StayInList left={list.length} />
            {shown.length > 0
              ? <Group label={needle ? 'Found' : place.label}><Some of={shown} open={(s) => s.id === open?.id}>{row}</Some></Group>
              : needle ? <Empty compact icon={SearchX} title={`No schedule answers to “${needle}”`} text="What they do, when, their models and folders are searched." action={<Button size="sm" onClick={() => setQ('')}>Show all of them</Button>} />
              : <p className="sch-none">{place.none}</p>}
          </List>
        )}
      </Side>
      {open?.deleted_at ? <DeletedPage key={open.id} schedule={open} acts={acts} /> : open ? <SchedulePage key={open.id} schedule={open} running={runs(open)} acts={acts} /> : <Main><Inside>{blank}</Inside></Main>}
      {doing?.what === 'make' && <Make from={doing.from} example={doing.example} onClose={close} onMade={(made) => { close(); again(); setWhich('all'); setQ(''); setFresh(made.id); go(`/schedules/${made.id}`) }} />}
      {doing?.what === 'change' && <Change schedule={doing.schedule} onClose={close} onChanged={again} />}
    </Screen>
  )
}

export const feature: Feature = { id: 'schedules', title: 'Schedules', icon: CalendarClock, group: 'work', order: 1, path: 'schedules', Page: Schedules }
