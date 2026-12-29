/* One schedule: when it runs next, what went wrong and what to do about it, what it does, what came of its runs; and beside
   it, its rule, its model and what it may reach. */
import { useNavigate } from 'react-router'
import { CalendarClock, Copy, ExternalLink, MessageSquare, Pause, Pencil, Play, SkipForward, Trash2, Undo2 } from 'lucide-react'
import { useCalled } from '@/data/model-names'
import { openOutside } from '@/data/outside'
import { costsMoney, dollars, useProviders } from '@/data/providers'
import { vaultLocked } from '@/features/providers/keys'
import { byProgram, goesTo } from '@/features/sessions/controls'
import { Inside, Part } from '@/features/tools/part'
import { useGone } from '@/features/voice/where'
import { Button, Glyph, Icon, Signal, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { ago, count, dayMonth, longTime, plural, shortTime, stamp } from '@/ui/format'
import { Fact, FactList, Fold } from '@/ui/list'
import { Main } from '@/ui/screen'
import { iconOf, useSourceNames } from './gives'
import { HOW_READ, type Whole } from './make'
import { Runs } from './runs'
import { advice, comes, nameOf, shortIn, standing, toCome } from './words'

/** What can be done with a schedule, wherever it is asked for. */
export interface Acts {
  run: (s: Whole) => void
  pause: (s: Whole) => void
  on: (s: Whole) => void
  change: (s: Whole) => void
  copy: (s: Whole) => void
  remove: (s: Whole) => void
  /** Leaves the next run out, and takes it back in. */
  skip: (s: Whole) => void
  unskip: (s: Whole) => void
  restore: (s: Whole) => void
  /** Its session; at the answer of one run, when there is one. */
  session: (s: Whole, message?: string) => void
}

/** Whether its next run can be left out: one that runs once has no other, and one that waits is late already. */
const canSkip = (s: Whole, running: boolean) => s.state === 'on' && s.next_at !== null && !s.waits_since && s.when.kind !== 'once' && !running

export function menuOf(s: Whole, running: boolean, acts: Acts): MenuEntry[] {
  if (s.deleted_at) return [
    { label: 'Bring it back', lead: <Icon icon={Undo2} size="sm" />, onSelect: () => acts.restore(s) },
    { label: 'Open its session', lead: <Icon icon={MessageSquare} size="sm" />, onSelect: () => acts.session(s) },
  ]
  return [
    { label: running ? 'Running now' : 'Run now', lead: <Icon icon={Play} size="sm" />, disabled: running, onSelect: () => acts.run(s) },
    s.state === 'on' ? { label: 'Pause', lead: <Icon icon={Pause} size="sm" />, onSelect: () => acts.pause(s) }
      : s.state === 'paused' ? { label: 'Turn on', lead: <Icon icon={CalendarClock} size="sm" />, onSelect: () => acts.on(s) }
      : { label: 'Run it again…', lead: <Icon icon={CalendarClock} size="sm" />, onSelect: () => acts.change(s) },
    ...(canSkip(s, running) ? [{ label: 'Leave out the next run', lead: <Icon icon={SkipForward} size="sm" />, onSelect: () => acts.skip(s) }] : []),
    { kind: 'sep' },
    { label: 'Open its session', lead: <Icon icon={MessageSquare} size="sm" />, onSelect: () => acts.session(s) },
    { label: 'Change…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => acts.change(s) },
    { label: 'Make a copy…', lead: <Icon icon={Copy} size="sm" />, onSelect: () => acts.copy(s) },
    { kind: 'sep' },
    { label: 'Delete', lead: <Icon icon={Trash2} size="sm" />, danger: true, disabled: running, onSelect: () => acts.remove(s) },
  ]
}

/** When it comes, in a sentence. */
function nextSaid(s: Whole, running: boolean): string {
  if (running) return s.last_run?.state === 'running' ? `Running since ${shortTime(s.last_run.started_at)}` : 'Running now'
  if (s.state === 'paused') return 'Paused: it does not run until you turn it on'
  if (s.state === 'done' || !s.next_at) return 'It does not run again'
  if (s.waits_since) return `Due since ${stamp(s.waits_since)}. ${s.waits_for && !standing(s, running).wrong ? `${s.waits_for} ` : ''}It runs as soon as it can`
  return `Runs next ${comes(s.next_at)}`
}
const amount = (n: number | null, currency: string | null) => (n === null ? null : `${count(n, 2)}${currency ? ` ${currency}` : ''}`)
/** How it ends by itself, when it does. */
const endSaid = (s: Whole) => (s.ends_at !== null ? `After ${dayMonth(s.ends_at)}` : s.most_runs !== null ? `After ${plural(s.most_runs, 'run')}, ${count(s.runs_done)} done` : null)
const TOLD: Record<Whole['tell'], string> = { all: 'Every run', trouble: 'Only what goes wrong', never: 'Nothing' }

/** What each run is given of what is new, one under the other. */
function Given({ schedule: s }: { schedule: Whole }) {
  const names = useSourceNames(s.gives)
  if (!names.length) return null
  return (
    <div className="sch-given">
      <span>Each run is given{s.only_new ? ', and there is none without something new' : ''}:</span>
      <ul>{names.map((n, i) => <li key={i} title={n.whole}><Icon icon={iconOf(s.gives[i]!)} size="sm" /><span dir="auto">{n.name}</span></li>)}</ul>
    </div>
  )
}

export function SchedulePage({ schedule: s, running, acts }: { schedule: Whole; running: boolean; acts: Acts }) {
  const now = standing(s, running)
  const help = now.wrong ? advice(s) : null
  const navigate = useNavigate()
  const called = useCalled()
  // Said before the next run fails for it. A monitor needs its model only where a page says no price.
  const missing = useGone(s.model), gone = !running && s.state !== 'done' && !s.watch && (missing || byProgram(s.model))
  const locked = useProviders((p) => vaultLocked(p.vault)), waits = !running && s.state === 'on' && !s.watch && costsMoney(s.model) && locked
  const price = s.watched && amount(s.watched.last, s.watched.currency), first = s.watched && amount(s.watched.first, s.watched.currency)
  return (
    <Main title={nameOf(s)} sub={s.when_said} menu={menuOf(s, running, acts)}
      actions={s.state === 'on'
        ? <><Button size="sm" onClick={() => acts.pause(s)}><Icon icon={Pause} size="sm" />Pause</Button><Button size="sm" variant="primary" disabled={running} onClick={() => acts.run(s)}><Icon icon={Play} size="sm" />{running ? 'Running' : 'Run now'}</Button></>
        : <><Button size="sm" disabled={running} onClick={() => acts.run(s)}><Icon icon={Play} size="sm" />{running ? 'Running' : 'Run now'}</Button>
            <Button size="sm" variant="primary" onClick={() => (s.state === 'paused' ? acts.on(s) : acts.change(s))}>{s.state === 'paused' ? 'Turn on' : 'Run it again…'}</Button></>}>
      <Inside>
        <div className="sch-start">
          <p className="sch-next"><Glyph name={now.glyph} tone={now.tone} busy={now.busy} label={now.said} size="1.25rem" /><span>{nextSaid(s, running)}</span></p>
          {now.wrong && help && (
            <Signal level="caution" actions={<>
              {help.act === 'change' && <Button size="sm" onClick={() => acts.change(s)}>Change it…</Button>}
              {help.act?.startsWith('/') && <Button size="sm" onClick={() => navigate(help.act!)}>{help.act === '/settings/tools' ? 'Open the settings' : 'Open its limit'}</Button>}
              {help.act === 'page' && s.watch && <Button size="sm" onClick={() => openOutside(s.watch!.url)}>Open the page</Button>}
              <Button size="sm" onClick={() => acts.session(s, s.last_run?.message_id ?? undefined)}>Open its session</Button>
            </>}>
              <p>{now.said}: {now.wrong}</p><p>{help.text}{s.state === 'paused' ? ' Then turn it on again.' : ''}</p>
            </Signal>
          )}
          {s.skipped_at !== null && s.skipped_at > Date.now() && s.state !== 'paused' && <Signal level="note" actions={<Button size="sm" onClick={() => acts.unskip(s)}>Take it back in</Button>}>You left out the run {comes(s.skipped_at)}.</Signal>}
          {gone && <Signal level="caution" actions={<Button size="sm" onClick={() => acts.change(s)}>Choose another…</Button>}>{missing ? `Its model, ${called(s.model)}, is not on this computer, nor among those chosen in Providers. It cannot run without one.` : `${called(s.model)} is a program for your own use, and runs no schedules.`}</Signal>}
          {waits && <Signal level="note" actions={<Button size="sm" onClick={() => navigate('/providers/keys')}>Unlock the keys</Button>}>The keys are locked, so {called(s.model)} cannot be asked. It waits, and runs once they are unlocked.</Signal>}
        </div>
        <Part title={s.watch ? 'What it watches' : 'What it does'} end={<Button size="sm" onClick={() => acts.change(s)}>Change…</Button>}>
          {s.watch
            ? <div className="d-card sch-does">
                {price && <p className="sch-price"><strong>{price}</strong>{first && first !== price && <span>{first} when it first looked</span>}</p>}
                <button type="button" className="sch-link" title={s.watch.url} onClick={() => openOutside(s.watch!.url)}><span>{s.watch.url}</span><Icon icon={ExternalLink} size="sm" /></button>
                <p className="sch-note">{HOW_READ}</p>
              </div>
            : <div className="d-card sch-does"><p dir="auto">{s.what}</p><Given schedule={s} /></div>}
          {s.said.trim() !== s.what.trim() && <p className="part__note" dir="auto">You said: “{s.said}”</p>}
        </Part>
        <Part title="What came of it"><Runs key={s.id} schedule={s} onOpen={(message) => acts.session(s, message)} /></Part>
      </Inside>
    </Main>
  )
}

export function ScheduleDetails({ schedule: s, running, acts }: { schedule: Whole; running: boolean; acts: Acts }) {
  const called = useCalled()
  const next = s.state === 'on' && !s.waits_since ? s.next_at : null, ends = endSaid(s), paid = costsMoney(s.model)
  const folder = s.folder?.split(/[\\/]/).filter(Boolean).at(-1) ?? s.folder
  return (
    <>
      <Fold id="schedules.when" title="When">
        <FactList>
          {next && !running && <Fact name="Next" title={longTime(next)}>{shortIn(next)}</Fact>}
          {next && toCome(s).map((at, i) => <Fact key={at} name={i ? '' : 'Then'} title={longTime(at)}>{shortIn(at)}</Fact>)}
          {s.last_run && <Fact name="Last" title={longTime(s.last_run.started_at)}>{shortIn(s.last_run.started_at)}</Fact>}
          {ends && s.state !== 'done' && <Fact name="Ends" title={s.ends_at !== null ? longTime(s.ends_at) : undefined}>{ends}</Fact>}
          <Fact name="Made" title={longTime(s.created_at)}>{shortTime(s.created_at)}</Fact>
        </FactList>
        <p className="sch-note">{s.when_said}. A run missed while this computer was asleep is made up for once.</p>
        {canSkip(s, running) && <div><Button size="sm" onClick={() => acts.skip(s)}>Leave out the next run</Button></div>}
      </Fold>
      <Fold id="schedules.model" title="Model">
        <FactList>
          <Fact name="Name">{called(s.model)}</Fact>
          {(paid || s.spent_month_usd > 0) && <Fact name="This month">{dollars(s.spent_month_usd)}</Fact>}
          {paid && <Fact name="At most">{s.limit_month_usd === null ? 'No limit of its own' : `${dollars(s.limit_month_usd)} a month`}</Fact>}
        </FactList>
        <p className="sch-note">{goesTo(s.model)}.{s.watch ? ' It is only used for a page that says no price of its own.' : ''}</p>
        <div><Button size="sm" onClick={() => acts.change(s)}>Change…</Button></div>
      </Fold>
      <Fold id="schedules.may" title="What it may do">
        {!s.watch && <FactList>
          <Fact name="Tools">All of them</Fact>
          <Fact name="Asks you">Never</Fact>
          <Fact name="Folder" title={s.folder ?? undefined}>{folder ?? 'None'}</Fact>
        </FactList>}
        <p className="sch-note">{s.watch ? 'It reads one page and tells you. It uses no tools.' : 'It runs by itself, so nobody is there to be asked. What each run did is in its session.'}</p>
        {s.folder && <div><Button size="sm" onClick={() => void copyText(s.folder!)}>Copy the folder’s path</Button></div>}
      </Fold>
      <Fold id="schedules.told" title="What you are told">
        <FactList><Fact name="In a notice">{s.watch && s.tell === 'all' ? 'The price, and trouble' : TOLD[s.tell]}</Fact></FactList>
        <p className="sch-note">What each run did is here in any case. That it paused itself is always said.</p>
        <div><Button size="sm" onClick={() => acts.change(s)}>Change…</Button></div>
      </Fold>
    </>
  )
}

/** One that was deleted: what it was, and the way back while there is one. */
export function DeletedPage({ schedule: s, acts }: { schedule: Whole; acts: Acts }) {
  const left = Math.max(1, Math.ceil((s.deleted_at! + 30 * 86_400_000 - Date.now()) / 86_400_000))
  return (
    <Main title={nameOf(s)} sub={s.when_said} menu={menuOf(s, false, acts)}
      actions={<><Button size="sm" onClick={() => acts.session(s)}>Open its session</Button><Button size="sm" variant="primary" onClick={() => acts.restore(s)}><Icon icon={Undo2} size="sm" />Bring it back</Button></>}>
      <Inside>
        <div className="sch-start"><p className="sch-next"><Icon icon={Trash2} /><span>Deleted {ago(s.deleted_at!)}</span></p>
          <p className="sch-note">It does not run. It can be brought back with its runs for {plural(left, 'more day', 'more days')}. Its session stays in any case.</p></div>
        <Part title={s.watch ? 'What it watched' : 'What it did'}><div className="d-card sch-does"><p dir="auto">{s.watch ? s.watch.url : s.what}</p></div></Part>
      </Inside>
    </Main>
  )
}
