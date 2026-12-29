/* The places of Files, at its left: the vaults, the folders the person added, each session's folder. What can be done with one
   is behind a right click on it, and behind its name when it is open. A thing let go on a place is put at its top. */
import { useState } from 'react'
import { useNavigate } from 'react-router'
import { BookOpen, ClipboardCopy, HardDrive, House, MessageSquare, MessageSquareText, Network, PenLine, Plus, RefreshCw, Unlink, X } from 'lucide-react'
import { addPlace, forgetPlace, importVault, keepInStep, newVault, readPlaces, renamePlace, stepNow, whereOf, type Place } from '@/data/places'
import { toast } from '@/data/toasts'
import { Button, Dialog, Glyph, Icon, Signal, Tip, Toggle, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { plural } from '@/ui/format'
import { Place as PlaceLine } from '@/ui/list'
import { NameIt } from './ask'
import { letGoIn, useDropMark } from './ops'

export const PLACE_SIGN = { vault: BookOpen, folder: HardDrive, session: MessageSquare }
export const PLACE_KIND = { vault: 'Vault of notes', folder: 'Folder of this computer', session: "A session's folder" }

const step = (place: Place) => void stepNow(place.id)
  .then((s) => toast(s.came.length + s.went.length + s.conflicts.length ? `${s.came.length} came, ${s.went.length} went${s.conflicts.length ? `, ${s.conflicts.length} kept as both` : ''}.` : 'They are in step.'), (e: Error) => toast(e.message, undefined, 'task-failed'))
  .finally(() => void readPlaces())

/** What can be done with a place, and what is asked for it. */
export function usePlaceActs(place: Place | null, onChanged: () => void) {
  const navigate = useNavigate()
  const [asking, setAsking] = useState<'rename' | 'step' | 'forget' | null>(null)
  const p = place
  const list: (MenuEntry | false | null)[] = !p ? [] : [
    p.kind === 'vault' && { label: 'Open in the Vault', lead: <Icon icon={Network} size="sm" />, onSelect: () => navigate(`/vault/${encodeURIComponent(p.id)}`) },
    p.kind === 'session' && { label: 'Open its session', lead: <Icon icon={MessageSquareText} size="sm" />, onSelect: () => navigate(`/sessions/${encodeURIComponent(whereOf(p))}`) },
    { label: 'Copy its path', lead: <Icon icon={ClipboardCopy} size="sm" />, onSelect: () => void copyText(p.path) },
    p.kind !== 'session' && { label: 'Rename…', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => setAsking('rename') },
    p.kind === 'vault' && p.own && { label: p.keep_in_step ? 'Kept in step with…' : 'Keep in step with an Obsidian vault…', lead: <Icon icon={RefreshCw} size="sm" />, onSelect: () => setAsking('step') },
    Boolean(p.keep_in_step) && { label: 'Step now', onSelect: () => step(p) },
    p.kind !== 'session' && p.id !== 'vault' && { kind: 'sep' },
    p.kind !== 'session' && p.id !== 'vault' && { label: 'Forget it…', hint: 'touches nothing in it', lead: <Icon icon={Unlink} size="sm" />, danger: true, onSelect: () => setAsking('forget') },
  ]
  const dialogs = p && <>
    {asking === 'rename' && <NameIt title={`Rename ${p.name}`} text="What Files calls it. The folder keeps its own name." label="Its name here" initial={p.name} action="Rename" onClose={() => setAsking(null)}
      done={async (name) => { try { await renamePlace(p.id, name); onChanged(); return null } catch (e) { return (e as Error).message } }} />}
    {asking === 'step' && <KeepInStep place={p} onClose={() => setAsking(null)} onDone={onChanged} />}
    {asking === 'forget' && (
      <Dialog open onOpenChange={(o) => !o && setAsking(null)} title={`Forget ${p.name}?`} text={`Files no longer shows it. Nothing in ${p.path} is touched: add it again whenever you like.`}
        actions={<><Button onClick={() => setAsking(null)}>Cancel</Button><Button variant="danger" onClick={() => void forgetPlace(p.id).then(() => { setAsking(null); onChanged() }, (e: Error) => toast(e.message, undefined, 'task-failed'))}>Forget it</Button></>} />
    )}
  </>
  return { items: list.filter((m): m is MenuEntry => Boolean(m)), dialogs }
}

export function PlaceItem({ place, current, onGo, onChanged }: { place: Place; current: boolean; onGo: () => void; onChanged: () => void }) {
  const acts = usePlaceActs(place, onChanged)
  const drop = useDropMark((e) => void letGoIn(e, whereOf(place), '', place.name))
  return (
    <div className="files__drop" data-missing={place.missing ? '' : undefined} {...drop}>
      <PlaceLine icon={PLACE_SIGN[place.kind]} name={place.name} current={current} onSelect={onGo} menu={acts.items} end={
        place.missing ? <Tip label={`Not there now: ${place.path}`}><span className="files__mark"><Glyph name="task-needs-input" label="Not there now" /></span></Tip>
          : place.keep_in_step ? (place.in_step?.held
            ? <Tip label={`Not kept in step now. ${place.in_step.held.message}`}><span className="files__mark"><Glyph name="task-needs-input" tone="caution" label="Not kept in step now" /></span></Tip>
            : <Tip label={`Kept in step with ${place.keep_in_step}`}><span className="files__mark"><Icon icon={RefreshCw} size="sm" /></span></Tip>)
          : place.obsidian ? <span className="files__mark">Obsidian</span> : undefined} />
      {acts.dialogs}
    </div>
  )
}

/** The person's home folder, offered once: added, or not asked again. */
export function HomeOffer({ home, onAdd, onNo }: { home: string; onAdd: () => void; onNo: () => void }) {
  return (
    <div className="files__offer">
      <Icon icon={House} /><Tip label={home}><span className="files__name">Home folder</span></Tip>
      <Tip label="Add it to Files"><Button size="sm" variant="ghost" iconOnly aria-label="Add the home folder" onClick={onAdd}><Icon icon={Plus} size="sm" /></Button></Tip>
      <Tip label="Not now"><Button size="sm" variant="ghost" iconOnly aria-label="Do not offer the home folder" onClick={onNo}><Icon icon={X} size="sm" /></Button></Tip>
    </div>
  )
}

/** Keeps a vault of Demido's in step with an Obsidian vault elsewhere, both ways, or stops. */
function KeepInStep({ place, onClose, onDone }: { place: Place; onClose: () => void; onDone: () => void }) {
  const [path, setPath] = useState(place.keep_in_step ?? '')
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const go = async (stop: boolean) => {
    setBusy(true)
    try { await keepInStep(place.id, stop ? '' : path.trim()); onDone(); onClose() } catch (e) { setProblem((e as Error).message) } finally { setBusy(false) }
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`Keep ${place.name} in step`}
      text="With an Obsidian vault on this computer, both ways: what changes on one side is copied to the other as it happens. A note changed on both sides is kept as both; one deleted on one side goes to the other's trash, never for good. Obsidian's own settings stay where they are."
      actions={<>
        {place.keep_in_step && <Button variant="ghost" disabled={busy} onClick={() => void go(true)}>Stop</Button>}
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="primary" disabled={busy || !path.trim()} onClick={() => void go(false)}>{busy ? 'Stepping…' : 'Keep in step'}</Button>
      </>}>
      <form className="app-stack files__ask" onSubmit={(e) => { e.preventDefault(); if (!busy && path.trim()) void go(false) }}><label className="d-field"><span className="d-field__label">The Obsidian vault's folder</span><input className="d-input d-input--mono" autoFocus value={path} placeholder="/home/you/Documents/My vault" onChange={(e) => { setPath(e.target.value); setProblem(null) }} /></label></form>
      {problem && <Signal level="caution">{problem}</Signal>}
    </Dialog>
  )
}

/** Adds a place, makes a vault, or imports an Obsidian vault. */
export function AddPlace({ how, home, onClose, onAdded }: { how: 'place' | 'vault' | 'import'; home: string | null; onClose: () => void; onAdded: (p: Place) => void }) {
  const [path, setPath] = useState(how === 'place' ? (home ?? '') : '')
  const [name, setName] = useState('')
  const [obsidian, setObsidian] = useState(false)
  const [step, setStep] = useState(true)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const go = async () => {
    setBusy(true)
    setProblem(null)
    try {
      if (how === 'vault') onAdded(await newVault(name.trim()))
      else if (how === 'import') {
        const got = await importVault(path.trim(), name.trim(), step)
        toast(`${plural(got.files, 'file')} imported into ${got.place.name}${step ? ', kept in step with the Obsidian vault from now on' : ''}.`, undefined, 'task-done')
        if (got.left.length) toast(`${plural(got.left.length, 'file')} ${got.left.length === 1 ? 'was' : 'were'} not imported: ${got.left.slice(0, 3).map((l) => `${l.path} (${l.why})`).join(', ')}${got.left.length > 3 ? ' and others' : ''}.`, undefined, 'task-failed')
        onAdded(got.place)
      } else onAdded(await addPlace(path.trim(), obsidian ? 'vault' : 'folder', name.trim()))
      onClose()
    } catch (e) {
      setProblem((e as Error).message)
    } finally {
      setBusy(false)
    }
  }
  const title = how === 'vault' ? 'A new vault' : how === 'import' ? 'Import an Obsidian vault' : 'Add a place'
  const text = how === 'vault' ? "A vault of notes in Demido's folder: Markdown read as Obsidian reads it, with links, tags and a graph."
    : how === 'import' ? "Its notes and attachments are copied into a new vault in Demido's folder; Obsidian's own settings and trash stay behind. Kept in step, what changes in either is copied to the other from then on."
    : 'A folder on the computer Demido runs on, to see and move its files here. Only the places you add are reached, and Demido\'s own folder never is.'
  const ready = how === 'vault' ? Boolean(name.trim()) : Boolean(path.trim())
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title} text={text}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !ready} onClick={() => void go()}>{busy ? (how === 'import' ? 'Copying…' : 'Adding…') : how === 'vault' ? 'Make it' : how === 'import' ? 'Import it' : 'Add it'}</Button></>}>
      <form className="app-stack files__ask" onSubmit={(e) => { e.preventDefault(); if (ready && !busy) void go() }}>
        {how !== 'vault' && <label className="d-field"><span className="d-field__label">{how === 'import' ? "The Obsidian vault's folder" : "The folder's whole path"}</span><input className="d-input d-input--mono" autoFocus value={path} placeholder={home ?? '/home/you'} onChange={(e) => { setPath(e.target.value); setProblem(null) }} /></label>}
        <label className="d-field"><span className="d-field__label">{how === 'vault' ? "The vault's name" : 'What Files calls it (optional)'}</span><input className="d-input" autoFocus={how === 'vault'} value={name} onChange={(e) => setName(e.target.value)} /></label>
        {how === 'place' && <Toggle label="An Obsidian vault: read its notes, links and tags" checked={obsidian} onChange={setObsidian} />}
        {how === 'import' && <Toggle label="Keep it in step with the Obsidian vault, both ways" checked={step} onChange={setStep} />}
        {problem && <Signal level="caution">{problem}</Signal>}
        {/* Enter sends a form with more than one field only when it has a button of its own. */}
        <button type="submit" hidden />
      </form>
    </Dialog>
  )
}
