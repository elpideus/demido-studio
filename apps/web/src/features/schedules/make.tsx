/* Making a schedule from a sentence, which is shown back as it was understood before anything is kept (DECISIONS J1), and
   changing one. Its model and its folder are those of the session its runs are in, and are changed there. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { coreSend } from '@/data/core'
import { useDraft } from '@/data/drafts'
import { useLocal } from '@/data/local-models'
import { useModelChoices } from '@/data/model-choices'
import { costsMoney } from '@/data/providers'
import { useReal } from '@/data/real-sessions'
import { changeSchedule, makeSchedule, understand, type Schedule, type Understood, type When } from '@/data/schedules'
import { toast } from '@/data/toasts'
import { useCalled } from '@/features/voice/where'
import { Button, Dialog, Select, Signal } from '@/ui'
import { Fact, FactList } from '@/ui/list'
import { Typed, WhenEditor } from './when'
import { inShort, wrongIn } from './words'

/** What of a schedule can be set by hand. `limit`: dollars a month, as typed; empty for none of its own. */
interface Plan { what: string; when: When; model: string; folder: string; limit: string }
/** A schedule with the model and the folder its session has now. */
export interface Whole extends Schedule { folder: string | null }
const planOf = (s: Whole): Plan => ({ what: s.what, when: s.when, model: s.model, folder: s.folder ?? '', limit: s.limit_month_usd?.toString() ?? '' })
const dollarsIn = (limit: string) => (limit.trim() === '' ? null : Number(limit))
const price = (typed: string) => (/^(\d+([.,]\d{0,2})?|[.,]\d{1,2})?$/.test(typed.trim()) ? typed.trim().replace(',', '.') : null)

const EXAMPLES = ['Give me my email report every morning at 7', 'Every Friday at 17:00, list what changed in my reports', 'Tell me when this costs less than 80: https://']

function Fields({ set, change, monitor }: { set: Plan; change: (part: Partial<Plan>) => void; monitor: boolean }) {
  const choices = useModelChoices()
  const called = useCalled()
  const sessions = useReal((s) => s.list)
  const folders = useMemo(() => [...new Set(sessions?.flatMap((s) => (s.folder ? [s.folder] : [])))], [sessions])
  const gone = set.model && !choices.some((c) => c.value === set.model)
  return (
    <>
      {!monitor && <label className="d-field"><span className="d-field__label">What to do</span><textarea className="d-input" rows={3} dir="auto" value={set.what} onChange={(e) => change({ what: e.target.value })} /></label>}
      <div className="d-field"><span className="d-field__label">When</span><WhenEditor value={set.when} onChange={(when) => change({ when })} /></div>
      {(choices.length > 0 || gone) && (
        <div className="d-field"><span className="d-field__label">Model</span>
          <Select label="Model" value={set.model} onChange={(model) => change({ model })} options={[...choices, ...(gone ? [{ value: set.model, label: `${called(set.model)}, not here now` }] : [])]} />
          {monitor && <span className="d-field__help">Only used for a page that says no price of its own.</span>}</div>
      )}
      {costsMoney(set.model) && (
        <label className="d-field"><span className="d-field__label">The most it may cost in a month, in dollars</span>
          <Typed className="d-input sch-when__number" inputMode="decimal" placeholder="No limit" value={set.limit} read={price} onChange={(limit) => change({ limit })} />
          <span className="d-field__help">When it is spent, runs are left out until the next month. Empty: no limit of its own.</span></label>
      )}
      {!monitor && (
        <label className="d-field"><span className="d-field__label">A folder it may read and change</span>
          <input className="d-input d-input--mono" list="sch-folders" spellCheck={false} placeholder="None. Or its full path: /home/you/Reports" value={set.folder} onChange={(e) => change({ folder: e.target.value })} />
          <datalist id="sch-folders">{folders.map((f) => <option key={f} value={f} />)}</datalist></label>
      )}
    </>
  )
}

/** How a monitor's price is read (J5), for the two places that say it. */
export const HOW_READ = 'Demido reads the price from the data the shop’s page publishes for search engines, and compares it itself. You are told once, when it becomes true.'

/** A new schedule; `from`: a copy of this one, to be changed before it is made. */
export function Make({ from, onClose, onMade }: { from?: Whole; onClose: () => void; onMade: (made: Schedule) => void }) {
  const [kept, keep] = useDraft('schedule/new', '')
  const [copied, setCopied] = useState(from?.said ?? '')
  const [text, setText] = from ? [copied, setCopied] : [kept, keep]
  const [read, setRead] = useState<Understood | null>(from ? { what: from.what, when: from.when, when_said: from.when_said, watch: from.watch, watch_said: from.watch_said, notes: [] } : null)
  const [set, setSet] = useState<Plan | null>(from ? planOf(from) : null)
  // How often a sentence was understood: what was set for the one before is not for this one.
  const [times, setTimes] = useState(0)
  const [problem, setProblem] = useState<string | null>(null)
  const [making, setMaking] = useState(false)
  const choices = useModelChoices()
  const loaded = useLocal((s) => s.list?.models.find((m) => m.state === 'loaded')?.id)
  const usual = loaded ?? choices[0]?.value ?? ''
  useEffect(() => { if (usual) setSet((s) => (s && !s.model ? { ...s, model: usual } : s)) }, [usual])
  // Read a moment after the typing stops. A copy is what it is a copy of until its sentence is changed.
  const known = useRef(from?.said)
  const box = useRef<HTMLTextAreaElement>(null)
  useEffect(() => {
    if (text === known.current) return
    known.current = undefined
    if (!text.trim()) { setRead(null); setSet(null); setProblem(null); return }
    let late = false
    const t = setTimeout(() => {
      understand(text).then((u) => {
        if (late) return
        setRead(u); setProblem(null); setTimes((n) => n + 1)
        setSet((s) => ({ model: usual, folder: '', limit: '', ...s, what: u.what, when: u.when ?? { kind: 'daily', at: '08:00' } }))
      }, (e: Error) => { if (!late) setProblem(e.message) })
    }, 350)
    return () => { late = true; clearTimeout(t) }
  }, [text]) // eslint-disable-line react-hooks/exhaustive-deps
  const monitor = Boolean(read?.watch)
  const ready = read && set && !wrongIn(set.when) && (monitor || set.what.trim())
  const make = async () => {
    if (!ready) return
    setMaking(true)
    try {
      const made = await makeSchedule({ said: text.trim(), what: set.what.trim(), when: set.when, watch: read.watch, model: set.model || null, folder: monitor ? null : set.folder.trim() || null, limit_month_usd: costsMoney(set.model) ? dollarsIn(set.limit) : null })
      if (!from) keep('')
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
        <textarea ref={box} className="d-input" rows={2} autoFocus dir="auto" aria-label="What should happen, and when" placeholder={EXAMPLES[0]} value={text} onChange={(e) => setText(e.target.value)} />
        {!text.trim() && <div className="sch-form__examples" role="group" aria-label="Examples">{EXAMPLES.map((e) => <Button key={e} size="sm" onClick={() => { setText(e); box.current?.focus() }}>{e}</Button>)}</div>}
        {read && set && (
          <section className="sch-form__read" aria-label="As it was understood">
            <h3>Understood as</h3>
            {read.watch && <><FactList><Fact name="Watches for">{read.watch_said}</Fact><Fact name="Page">{read.watch.url}</Fact></FactList><p className="sch-note">{HOW_READ}</p></>}
            <Fields key={times} set={set} change={(part) => setSet({ ...set, ...part })} monitor={monitor} />
            {read.notes.map((n) => <Signal key={n} level="note">{n}</Signal>)}
          </section>
        )}
        {read && !monitor && <Signal level="caution">It runs by itself, may use every tool, and does not ask you first. A small model can be led astray by what it reads in a page or a mail. What each run did is in its session.</Signal>}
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
  const when = same(now.when, was.when) ? undefined : now.when
  const change = { what: !s.watch && now.what.trim() !== was.what ? now.what.trim() : undefined, when, limit_month_usd: now.limit !== was.limit ? dollarsIn(now.limit) : undefined, state: when && s.state === 'done' ? ('on' as const) : undefined }
  if (Object.values(change).some((v) => v !== undefined)) await changeSchedule(s.id, change)
}

export function Change({ schedule: s, onClose, onChanged }: { schedule: Whole; onClose: () => void; onChanged: () => void }) {
  // As it was when this was opened: what a run changes meanwhile is not what the person changed.
  const [was] = useState(() => planOf(s))
  // One that ran once has no time to come: it is asked for a new one.
  const [set, setSet] = useState<Plan>(() => (s.state === 'done' && s.when.kind === 'once' ? { ...was, when: { kind: 'once', at_ms: Math.ceil(Date.now() / 3_600_000 + 1) * 3_600_000 } } : was))
  const [problem, setProblem] = useState<string | null>(null)
  const [saving, setSaving] = useState(false)
  const monitor = Boolean(s.watch)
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
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={s.state === 'done' ? 'Run it again' : monitor ? 'Change the monitor' : 'Change the schedule'} text={<span className="sch-said" dir="auto">You said: “{s.said}”</span>}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={saving || same(set, was) || Boolean(wrongIn(set.when)) || (!monitor && !set.what.trim())} onClick={() => void save()}>Save</Button></>}>
      <div className="sch-form">
        {s.watch && <><FactList><Fact name="Watches for">{s.watch_said}</Fact><Fact name="Page">{s.watch.url}</Fact></FactList><p className="sch-note">To watch another page or price, copy this monitor and say it anew.</p></>}
        <Fields set={set} change={(part) => setSet({ ...set, ...part })} monitor={monitor} />
        {problem && <Signal level="caution">{problem}</Signal>}
      </div>
    </Dialog>
  )
}
