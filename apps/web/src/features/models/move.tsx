/* Moving models to another folder or disk: what it means is said before anything is touched, how far it is while it goes,
   and what came of it. It goes on when the dialog is closed (DECISIONS K43). */
import { useEffect, useMemo, useState } from 'react'
import { readFolders, useLocal, type LocalModel, type ModelFolders } from '@/data/local-models'
import { farOf, moveModels, planMove, stopMoving, useCare, type MovePlan, type Moving } from '@/data/model-care'
import { nameOf } from '@/data/model-names'
import { Button, Dialog, Select, Signal, Skeleton } from '@/ui'
import { plural, shortSize } from '@/ui/format'
import { Bar } from './parts'

const OTHER = '\0other'
const names = (ids: string[]) => ids.map((id) => nameOf(id).name).join(', ')

/** What is moved, and how far: in the dialog, and on the page of the model it is at. */
export function MovingBar({ m }: { m: Moving }) {
  const far = Math.floor(farOf(m))
  return (
    <div className="mdl-loading"><span>{m.step === 'checking' ? 'Reading it again to be sure' : 'Moving'}{m.now ? ` ${nameOf(m.now).name}` : ''}: {far}%{m.models.length > 1 ? `, ${m.moved.length} of ${plural(m.models.length, 'model')} there` : ''}</span><Bar part={far} label="Moving" /></div>
  )
}

function Ended({ m }: { m: Moving }) {
  const left = m.models.filter((id) => !m.moved.includes(id))
  return m.state === 'done'
    ? <p>{names(m.moved)} {m.moved.length === 1 ? 'is' : 'are'} in <code>{m.to}</code> now.{m.unloaded.length > 0 && ` ${names(m.unloaded)} ${m.unloaded.length === 1 ? 'was' : 'were'} unloaded for it, and loads again when it is needed.`}</p>
    : <Signal level="caution">{m.problem ?? 'The move was stopped.'} {m.moved.length > 0 && `${names(m.moved)} ${m.moved.length === 1 ? 'is' : 'are'} there. `}{left.length > 0 && `${names(left)} ${left.length === 1 ? 'is' : 'are'} where ${left.length === 1 ? 'it was' : 'they were'}.`}</Signal>
}

function Plan({ plan }: { plan: MovePlan }) {
  if (plan.problem) return <Signal level="caution">{plan.problem}</Signal>
  const says = [
    plan.same_disk ? 'It is on the same disk, so this takes a moment.' : `${shortSize(plan.size)} to copy${plan.room !== null ? `, with ${shortSize(plan.room)} free there` : ''}. Each is read again there before the one here goes.`,
    plan.new_folder ? 'The folder becomes one of your folders of models.' : null,
    plan.unloads.length ? `${names(plan.unloads)} ${plan.unloads.length === 1 ? 'is' : 'are'} loaded, and ${plan.unloads.length === 1 ? 'is' : 'are'} unloaded first.` : null,
    plan.leaves.length ? `A program that reads its models in ${plan.leaves.join(' and ')} will not find ${plan.models.length === 1 ? 'it' : 'them'} there any more.` : null,
  ].filter(Boolean)
  return <ul className="mdl-says">{says.map((s) => <li key={s}>{s}</li>)}</ul>
}

export function MoveDialog({ models: first, onClose }: { models: string[]; onClose: () => void }) {
  const all = useLocal((s) => s.list?.models) ?? []
  const own = useLocal((s) => s.list?.folder)
  const moving = useCare((s) => s.moving)
  const [begun, setBegun] = useState(moving?.state === 'moving')
  const [chosen, setChosen] = useState<string[]>(first)
  // One model was meant: the others are shown when the person wants some of them moved too.
  const [several, setSeveral] = useState(first.length !== 1)
  const [folders, setFolders] = useState<ModelFolders | null>(null)
  const [to, setTo] = useState<string | null>(null)
  const [typed, setTyped] = useState('')
  const [plan, setPlan] = useState<{ of: string; plan: MovePlan | null; error: string | null } | null>(null)
  const [busy, setBusy] = useState(false)
  const at = (m: LocalModel) => m.folder ?? ''
  // The folder most likely meant: the first that none of them is in, or one yet to be named.
  useEffect(() => {
    readFolders().then((f) => {
      setFolders(f)
      const now = new Set(all.filter((m) => first.includes(m.id)).map(at))
      setTo((was) => was ?? ['', ...f.folders.filter((x) => x.there).map((x) => x.path)].find((p) => first.length > 0 && !now.has(p)) ?? OTHER)
    }, () => { setFolders({ own: own ?? '', folders: [], download_to: null }); setTo((was) => was ?? OTHER) })
    // Only once, as it opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])
  useEffect(() => { useCare.setState({ shown: begun }); return () => useCare.setState({ shown: false }) }, [begun])
  const target = to === OTHER ? typed.trim() : to
  const asked = useMemo(() => (chosen.length && target !== null && (to !== OTHER || target) ? JSON.stringify([chosen, target]) : ''), [chosen, target, to])
  useEffect(() => {
    if (!asked || begun) return
    let gone = false
    const soon = setTimeout(() => {
      const [models, folder] = JSON.parse(asked) as [string[], string]
      planMove(models, folder).then((p) => { if (!gone) setPlan({ of: asked, plan: p, error: null }) }, (e: Error) => { if (!gone) setPlan({ of: asked, plan: null, error: e.message }) })
    }, to === OTHER ? 350 : 0)
    return () => { gone = true; clearTimeout(soon) }
  }, [asked, begun, to])
  const mine = asked && plan?.of === asked ? plan : null
  const go = async () => {
    setBusy(true)
    if (await moveModels(chosen, target ?? '')) setBegun(true)
    setBusy(false)
  }
  if (begun && moving) {
    const goes = moving.state === 'moving'
    return (
      <Dialog open onOpenChange={(o) => !o && onClose()} title={goes ? 'Moving' : moving.state === 'done' ? 'Moved' : 'Not all of it was moved'}
        text={goes ? 'You can close this: it goes on. Until a model is there whole, it stays where it was.' : undefined}
        actions={<>{goes && <Button variant="ghost" onClick={() => void stopMoving()}>Stop</Button>}<Button variant="primary" onClick={onClose}>Close</Button></>}>
        {goes ? <MovingBar m={moving} /> : <Ended m={moving} />}
      </Dialog>
    )
  }
  const pick = (id: string) => setChosen((was) => (was.includes(id) ? was.filter((x) => x !== id) : [...was, id]))
  const size = all.filter((m) => chosen.includes(m.id)).reduce((n, m) => n + m.size, 0)
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={first.length === 1 && chosen.length === 1 ? `Move ${nameOf(first[0]!).name}` : 'Move models'}
      text="To another folder or another disk. A model is moved whole, or stays where it is; its settings and what was tried of it go with it."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !mine?.plan || Boolean(mine.plan.problem)} onClick={() => void go()}>{busy ? 'Starting…' : chosen.length ? `Move ${shortSize(size)}` : 'Move'}</Button></>}>
      {several && (
        <ul className="mdl-pick" aria-label="Models to move">
          {all.map((m) => <li key={m.id}><label><input type="checkbox" className="d-checkbox" checked={chosen.includes(m.id)} onChange={() => pick(m.id)} /><span title={m.id}>{m.id}</span><small>{shortSize(m.size)}</small></label></li>)}
        </ul>
      )}
      {!folders || to === null ? <Skeleton rows={1} /> : (
        <label className="mdl-into"><span>Into</span>
          <Select label="Into" value={to} onChange={setTo} options={[{ value: '', label: 'Demido’s own folder' }, ...folders.folders.map((f) => ({ value: f.path, label: f.there ? f.path : `${f.path} (not there now)` })), { value: OTHER, label: 'Another folder…' }]} />
        </label>
      )}
      {to === OTHER && <input className="d-input d-input--mono" autoFocus aria-label="The folder, its whole path" placeholder="Its whole path: /mnt/disk/models" spellCheck={false} value={typed} onChange={(e) => setTyped(e.target.value)} />}
      {mine?.error && <Signal level="caution">{mine.error}</Signal>}
      {mine?.plan && <Plan plan={mine.plan} />}
      {!several && all.length > 1 && <div><Button size="sm" variant="ghost" onClick={() => setSeveral(true)}>Move others with it…</Button></div>}
    </Dialog>
  )
}
