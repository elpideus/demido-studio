/* Making a schedule from a sentence, which is shown back as it was understood before anything is kept (DECISIONS J1), or from
   a ready-made example; and changing one. Its model and its folder are those of the session its runs are in, and are changed
   there. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { coreSend } from '@/data/core'
import { useDraft } from '@/data/drafts'
import { useLocal } from '@/data/local-models'
import { useModelChoices } from '@/data/model-choices'
import { useCalled } from '@/data/model-names'
import { costsMoney } from '@/data/providers'
import { useReal } from '@/data/real-sessions'
import { changeSchedule, makeSchedule, understand, type ChangedSchedule, type Price, type Schedule, type Source, type Tell, type Watch, type When } from '@/data/schedules'
import { toast } from '@/data/toasts'
import { goesTo } from '@/features/sessions/controls'
import { Button, Dialog, Segmented, Select, Signal } from '@/ui'
import { DateField } from '@/ui/date'
import { plural } from '@/ui/format'
import { Examples, unwritten, type Example } from './examples'
import { GivesEditor, isPage, wrongGiven } from './gives'
import { soon, Typed, WhenEditor, whole } from './when'
import { inShort, wrongIn } from './words'

/** What of a schedule can be set by hand. `limit`: dollars a month, as typed; empty for none of its own. `until`: how it
    ends, by `ends_at` or `most_runs`, which are kept for when the person comes back to them. */
interface Plan {
  what: string; when: When; model: string; folder: string; limit: string
  watch: Watch | null; gives: Source[]; only_new: boolean; tell: Tell
  until: 'none' | 'day' | 'runs'; ends_at: number | null; most_runs: string
}
/** A schedule with the model and the folder its session has now. */
export interface Whole extends Schedule { folder: string | null }
const EMPTY: Plan = { what: '', when: { kind: 'daily', at: '08:00' }, model: '', folder: '', limit: '', watch: null, gives: [], only_new: false, tell: 'all', until: 'none', ends_at: null, most_runs: '10' }
const planOf = (s: Whole): Plan => ({
  what: s.what, when: s.when, model: s.model, folder: s.folder ?? '', limit: s.limit_month_usd?.toString() ?? '', watch: s.watch, gives: s.gives, only_new: s.only_new, tell: s.tell,
  until: s.ends_at !== null ? 'day' : s.most_runs !== null ? 'runs' : 'none', ends_at: s.ends_at, most_runs: String(s.most_runs ?? 10),
})
const planFor = (e: Example): Partial<Plan> => ({ what: e.what, when: e.when, watch: e.watch ?? null, gives: e.gives ?? [], only_new: e.only_new ?? false })
const dollarsIn = (limit: string) => (limit.trim() === '' ? null : Number(limit))
const price = (typed: string) => (/^(\d+([.,]\d{0,2})?|[.,]\d{1,2})?$/.test(typed.trim()) ? typed.trim().replace(',', '.') : null)
const endOf = (day: number) => new Date(day).setHours(23, 59, 59, 999)
/** What the core is sent of a plan: not its model and folder, which are its session's. */
const ends = (p: Plan) => (p.when.kind === 'once' ? 'none' : p.until)
const sentOf = (p: Plan) => ({
  what: p.what.trim(), when: p.when, limit_month_usd: costsMoney(p.model) ? dollarsIn(p.limit) : null, watch: p.watch && { ...p.watch, url: p.watch.url.trim() }, gives: p.watch ? [] : p.gives, only_new: p.gives.length > 0 && p.only_new, tell: p.tell,
  ends_at: ends(p) === 'day' ? p.ends_at : null, most_runs: ends(p) === 'runs' ? Number(p.most_runs) : null,
})

/** What keeps a plan from being made, for beside its fields. Not to run, or nothing to do, needs no words. */
function wrongPlan(p: Plan): string | null {
  if (p.watch) return !isPage(p.watch.url) ? 'Give the page’s address: https://…' : priceOf(p.watch.price) === '' ? 'Give the price to compare with.' : null
  const open = unwritten(p.what)
  return open ? `Write what belongs in ${open[0]} first.` : wrongGiven(p.gives)
}
/** The same of its end. `done`: how many runs it has had. */
function wrongEnd(p: Plan, done: number): string | null {
  if (ends(p) === 'runs') return Number(p.most_runs) > done ? null : `It has had ${plural(done, 'run')} already. Give a higher number.`
  return ends(p) !== 'day' ? null : p.ends_at === null ? 'Give a day.' : p.ends_at <= Date.now() ? 'That day has passed.' : null
}
const canBe = (p: Plan, done = 0) => !wrongIn(p.when) && !wrongPlan(p) && !wrongEnd(p, done) && Boolean(p.watch || p.what.trim())

/** The price a monitor compares with, as typed. `null`: it needs none. */
const priceOf = (p: Price) => (p.kind === 'below' ? (p.below > 0 ? String(p.below) : '') : p.kind === 'above' ? (p.above > 0 ? String(p.above) : '') : null)
const priced = (kind: Price['kind'], n: number): Price => (kind === 'below' ? { kind, below: n } : kind === 'above' ? { kind, above: n } : { kind })

function WatchEditor({ value, onChange }: { value: Watch; onChange: (watch: Watch) => void }) {
  const at = priceOf(value.price)
  return (
    <>
      <label className="d-field"><span className="d-field__label">The shop’s page</span>
        <input className="d-input" type="url" spellCheck={false} placeholder="https://" value={value.url} onChange={(e) => onChange({ ...value, url: e.target.value })} /></label>
      <div className="d-field"><span className="d-field__label">Tell me when its price</span>
        <div className="sch-when__row">
          <Segmented small label="Tell me when its price" value={value.price.kind} onChange={(kind) => onChange({ ...value, price: priced(kind, Number(at ?? 0)) })} options={[{ value: 'below', label: 'is under' }, { value: 'above', label: 'is over' }, { value: 'drops', label: 'gets lower' }]} />
          {at !== null && <Typed className="d-input sch-when__number" inputMode="decimal" aria-label="The price" placeholder="80" value={at} read={price} onChange={(n) => onChange({ ...value, price: priced(value.price.kind, Number(n)) })} />}
        </div>
        <span className="d-field__help">{HOW_READ}</span></div>
    </>
  )
}

/** `done`: the runs it has had. `finish`: what an example leaves open is to be written first. */
function Fields({ set, done = 0, finish, change }: { set: Plan; done?: number; finish?: boolean; change: (part: Partial<Plan>) => void }) {
  const choices = useModelChoices()
  const called = useCalled()
  const sessions = useReal((s) => s.list)
  const folders = useMemo(() => [...new Set(sessions?.flatMap((s) => (s.folder ? [s.folder] : [])))], [sessions])
  const gone = set.model && !choices.some((c) => c.value === set.model)
  const monitor = Boolean(set.watch), once = set.when.kind === 'once', wrong = wrongPlan(set), ending = wrongEnd(set, done)
  // It is chosen, to be written over.
  const what = useRef<HTMLTextAreaElement>(null)
  useEffect(() => { const open = finish && unwritten(set.what); if (open) { what.current?.focus(); what.current?.setSelectionRange(open.index, open.index + open[0].length) } }, []) // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <>
      {set.watch ? <WatchEditor value={set.watch} onChange={(watch) => change({ watch })} />
        : <label className="d-field"><span className="d-field__label">What to do</span><textarea ref={what} className="d-input" rows={3} dir="auto" value={set.what} onChange={(e) => change({ what: e.target.value })} /></label>}
      <div className="d-field"><span className="d-field__label">When</span><WhenEditor value={set.when} onChange={(when) => change({ when })} /></div>
      {!once && (
        <div className="d-field"><span className="d-field__label">Until</span>
          <div className="sch-when__row">
            <Segmented small label="Until" value={set.until} onChange={(until) => change({ until, ...(until === 'day' && set.ends_at === null ? { ends_at: endOf(Date.now() + 30 * 86_400_000) } : {}) })} options={[{ value: 'none', label: 'I stop it' }, { value: 'day', label: 'A day' }, { value: 'runs', label: 'So many runs' }]} />
            {set.until === 'day' && <DateField label="The last day" min={Date.now()} at={set.ends_at} onChange={(day) => change({ ends_at: day === null ? null : endOf(day) })} />}
            {set.until === 'runs' && <Typed className="d-input sch-when__number" inputMode="numeric" aria-label="How many runs" value={set.most_runs} read={(typed) => (Number(typed) <= 10_000 ? whole(typed) : null)} onChange={(most_runs) => change({ most_runs })} />}
            {set.until === 'runs' && done > 0 && <span>in all, {done} done</span>}
          </div>
          {ending && <p className="d-field__error" role="alert">{ending}</p>}</div>
      )}
      {!monitor && <div className="d-field"><span className="d-field__label">What it is given</span><GivesEditor value={set.gives} onlyNew={set.only_new} folders="sch-folders" onChange={change} /></div>}
      {(choices.length > 0 || gone) && (
        <div className="d-field"><span className="d-field__label">Model</span>
          <Select label="Model" value={set.model} onChange={(model) => change({ model })} options={[...choices, ...(gone ? [{ value: set.model, label: `${called(set.model)}, not here now` }] : [])]} />
          {set.model && !gone && <span className="d-field__help">{goesTo(set.model, monitor ? 'the page’s text' : 'what it is given and what it reads')}.{monitor && ' Only used for a page that says no price of its own.'}</span>}</div>
      )}
      {costsMoney(set.model) && (
        <label className="d-field"><span className="d-field__label">The most it may cost in a month, in dollars</span>
          <Typed className="d-input sch-when__number" inputMode="decimal" placeholder="No limit" value={set.limit} read={price} onChange={(limit) => change({ limit })} />
          <span className="d-field__help">When it is spent, runs are left out until the next month. Empty: no limit of its own.</span></label>
      )}
      {!monitor && (
        <label className="d-field"><span className="d-field__label">A folder it may read and change</span>
          <input className="d-input d-input--mono" list="sch-folders" spellCheck={false} placeholder="None. Or its full path: /home/you/Reports" value={set.folder} onChange={(e) => change({ folder: e.target.value })} /></label>
      )}
      <datalist id="sch-folders">{folders.map((f) => <option key={f} value={f} />)}</datalist>
      <div className="d-field"><span className="d-field__label">Tell me of</span>
        <div className="sch-when__row"><Segmented small label="Tell me of" value={set.tell} onChange={(tell) => change({ tell })} options={[{ value: 'all', label: monitor ? 'The price, and what goes wrong' : 'Every run' }, { value: 'trouble', label: 'Only what goes wrong' }, { value: 'never', label: 'Nothing' }]} /></div>
        <span className="d-field__help">What each run did is on its page in any case. That it paused itself is always said.</span></div>
      {wrong && <p className="d-field__error" role="alert">{wrong}</p>}
    </>
  )
}

/** How a monitor's price is read (J5), for the two places that say it. */
export const HOW_READ = 'Demido reads the price from the data the shop’s page publishes for search engines, and compares it itself. You are told once, when it becomes true.'

/** A new schedule. `from`: a copy of this one, to be changed before it is made; `example`: begun from a ready-made one. */
export function Make({ from, example, onClose, onMade }: { from?: Whole; example?: Example; onClose: () => void; onMade: (made: Schedule) => void }) {
  const [kept, keep] = useDraft('schedule/new', '')
  const given = Boolean(from || example)
  const [own, setOwn] = useState(from?.said ?? example?.said ?? '')
  const [text, setText] = given ? [own, setOwn] : [kept, keep]
  const [set, setSet] = useState<Plan | null>(from ? planOf(from) : example ? { ...EMPTY, ...planFor(example) } : null)
  const [notes, setNotes] = useState<string[]>([])
  // How often a sentence was understood: what was set for the one before is not for this one.
  const [times, setTimes] = useState(0)
  const [picked, setPicked] = useState(Boolean(example))
  const [problem, setProblem] = useState<string | null>(null)
  const [making, setMaking] = useState(false)
  const choices = useModelChoices()
  const loaded = useLocal((s) => s.list?.models.find((m) => m.state === 'loaded')?.id)
  const usual = loaded ?? choices[0]?.value ?? ''
  useEffect(() => { if (usual) setSet((s) => (s && !s.model ? { ...s, model: usual } : s)) }, [usual])
  // Read a moment after the typing stops. A copy, or an example, is what it is until its sentence is changed.
  const known = useRef(from?.said ?? example?.said)
  useEffect(() => {
    if (text === known.current) return
    known.current = undefined
    if (!text.trim()) { setSet(null); setNotes([]); setProblem(null); return }
    let late = false
    const t = setTimeout(() => {
      understand(text).then((u) => {
        if (late) return
        setNotes(u.notes); setProblem(null); setTimes((n) => n + 1); setPicked(false)
        setSet((s) => ({
          ...EMPTY, model: usual, ...s, what: u.what, when: u.when ?? EMPTY.when, watch: u.watch, gives: u.gives,
          // Said in the sentence, or as it was set by hand.
          ...(u.ends_at === null ? {} : { until: 'day' as const, ends_at: u.ends_at }),
        }))
      }, (e: Error) => { if (!late) setProblem(e.message) })
    }, 350)
    return () => { late = true; clearTimeout(t) }
  }, [text]) // eslint-disable-line react-hooks/exhaustive-deps
  const pick = (e: Example) => { known.current = e.said; setText(e.said); setSet({ ...EMPTY, model: usual, ...planFor(e) }); setNotes([]); setProblem(null); setTimes((n) => n + 1); setPicked(true) }
  const monitor = Boolean(set?.watch), ready = set && text.trim() && canBe(set)
  const make = async () => {
    if (!ready) return
    setMaking(true)
    try {
      const made = await makeSchedule({ said: text.trim(), ...sentOf(set), model: set.model || null, folder: monitor ? null : set.folder.trim() || null })
      if (!given) keep('')
      onMade(made)
    } catch (e) {
      setProblem((e as Error).message)
      setMaking(false)
    }
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={from ? 'Copy a schedule' : 'New schedule'} text="Say what should happen, and when, as you would to a person. To watch a price, give the shop’s page."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!ready || making} onClick={() => void make()}>{making ? 'Making it…' : monitor ? 'Make the monitor' : 'Make the schedule'}</Button></>}>
      <div className="sch-form">
        <textarea className="d-input" rows={2} autoFocus={!example} dir="auto" aria-label="What should happen, and when" placeholder="Give me my email report every morning at 7" value={text} onChange={(e) => setText(e.target.value)} />
        {!text.trim() && <><p className="sch-note">Or begin with one of these, and change what you like:</p><Examples onPick={pick} /></>}
        {set && text.trim() && (
          <section className="sch-form__read" aria-label="As it was understood">
            <h3>Understood as</h3>
            <Fields key={times} set={set} finish={picked} change={(part) => setSet({ ...set, ...part })} />
            {notes.map((n) => <Signal key={n} level="note">{n}</Signal>)}
          </section>
        )}
        {set && !monitor && <Signal level="caution">It runs by itself, may use every tool, and does not ask you first. A small model can be led astray by what it reads in a page or a mail. What each run did is in its session.</Signal>}
        {problem && <Signal level="caution">{problem}</Signal>}
      </div>
    </Dialog>
  )
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b)
/** Keeps what is different, and nothing else: a rule sent again would begin to count from now. A finished one that is given a new
    time is on again. */
async function keepChanges(s: Whole, was: Plan, now: Plan) {
  const model = now.model !== was.model ? now.model : undefined, folder = now.folder.trim() !== was.folder ? now.folder.trim() : undefined
  if (model !== undefined || folder !== undefined) await coreSend('PATCH', `/sessions/${encodeURIComponent(s.session_id)}`, { model, folder })
  const before = sentOf(was), after = sentOf(now)
  // Its limit belongs to a model that costs money: with another one it stays as it was, for when that comes back.
  const parts = (Object.keys(after) as (keyof typeof after)[]).filter((part) => !same(before[part], after[part]) && (part !== 'limit_month_usd' || costsMoney(now.model)) && (part !== 'what' || !s.watch))
  const change = Object.fromEntries(parts.map((part) => [part, after[part]])) as ChangedSchedule
  if (parts.length) await changeSchedule(s.id, change.when && s.state === 'done' ? { ...change, state: 'on' } : change)
}

export function Change({ schedule: s, onClose, onChanged }: { schedule: Whole; onClose: () => void; onChanged: () => void }) {
  // As it was when this was opened: what a run changes meanwhile is not what the person changed.
  const [was] = useState(() => planOf(s))
  // A finished one is asked for what lets it go on: a new time where it ran once, and no end where it had one.
  const [set, setSet] = useState<Plan>(() => (s.state !== 'done' ? was : { ...was, until: 'none', when: s.when.kind === 'once' ? { kind: 'once', at_ms: soon() } : s.when }))
  const [problem, setProblem] = useState<string | null>(null)
  const [saving, setSaving] = useState(false)
  const save = async () => {
    setSaving(true)
    try {
      await keepChanges(s, was, set)
      onChanged()
      onClose()
      const undo = () => void keepChanges(s, set, was).then(onChanged, (e: Error) => toast(`Not undone. ${e.message}`, undefined, 'task-failed'))
      toast(`Changed: ${inShort({ ...s, what: set.what })}`, s.state === 'done' ? undefined : { label: 'Undo', run: undo }, 'task-done')
    } catch (e) {
      setProblem((e as Error).message)
      setSaving(false)
    }
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={s.state === 'done' ? 'Run it again' : s.watch ? 'Change the monitor' : 'Change the schedule'} text={<span className="sch-said" dir="auto">You said: “{s.said}”</span>}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={saving || same(set, was) || !canBe(set, s.runs_done)} onClick={() => void save()}>Save</Button></>}>
      <div className="sch-form">
        <Fields set={set} done={s.runs_done} change={(part) => setSet({ ...set, ...part })} />
        {problem && <Signal level="caution">{problem}</Signal>}
      </div>
    </Dialog>
  )
}
