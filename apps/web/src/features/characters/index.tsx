/* Characters (DECISIONS E): kept by the core. A session started with one, or set to one from its
   message box, is told its instructions after Demido's own, as the person's, and answers with its model,
   thinking and temperature where it has them. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { useNavigate, useParams } from 'react-router'
import { AudioLines, Copy, Download, ImagePlus, MessageSquare, MoreHorizontal, Pencil, Play, Plus, SearchX, Trash2, Upload, UserRound } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { changeCharacter, deleteCharacter, fileOf, importCharacter, initials, makeCharacter, pictureOf, removePicture, setPicture, useCharacters, watchCharacters, type Character, type NewCharacter } from '@/data/characters'
import { answers } from '@/data/find'
import { voiceStatus, type VoiceStatus } from '@/data/voice'
import { useModelChoices } from '@/data/model-choices'
import { newSession } from '@/data/real-sessions'
import { toast } from '@/data/toasts'
import { Brief, Button, ContextMenu, Dialog, Empty, Facts, Icon, Menu, Page, Select, Signal, Skeleton, Slider, Switch, type MenuEntry } from '@/ui'
import { plural } from '@/ui/format'
import { Find } from '@/ui/list'
import { useSearched, useThingShown } from '@/ui/searched'

const BLANK: NewCharacter = { name: '', about: '', model: null, thinking: null, temperature: null, instructions: '', voice: null }

/** Its picture, or its initials (E6). */
export function Avatar({ c, size }: { c: Character | null; size?: 'sm' | 'lg' }) {
  const src = c ? pictureOf(c) : null
  return <span className={`d-avatar${size ? ` d-avatar--${size}` : ''}`}>{src ? <img src={src} alt="" /> : initials(c?.name ?? '?')}</span>
}

/** Voice mode's voices, as the Voice page names them. */
function useVoices(): VoiceStatus['voices'] {
  const [voices, setVoices] = useState<VoiceStatus['voices']>([])
  useEffect(() => { voiceStatus().then((s) => setVoices(s.voices), () => {}) }, [])
  return voices
}

/** Downloads a character's file: a character card (E9). */
function download(c: Character) {
  const a = document.createElement('a')
  a.href = fileOf(c)
  a.download = ''
  document.body.append(a)
  a.click()
  a.remove()
}
const MOST = 8000

function Editor({ character, onClose }: { character: Character | NewCharacter; onClose: () => void }) {
  const [c, setC] = useState<NewCharacter>({ name: character.name, about: character.about, model: character.model, thinking: character.thinking, temperature: character.temperature, instructions: character.instructions, voice: character.voice })
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const choices = useModelChoices()
  const voices = useVoices()
  const id = 'id' in character ? character.id : null
  const had = 'id' in character ? pictureOf(character) : null
  // A picture chosen now, or the one it had taken away: given to the core when it is saved.
  const [picture, setPictureFile] = useState<File | null>(null)
  const [pictureGone, setPictureGone] = useState(false)
  const preview = useMemo(() => (picture ? URL.createObjectURL(picture) : null), [picture])
  useEffect(() => () => { if (preview) URL.revokeObjectURL(preview) }, [preview])
  const shown = preview ?? (pictureGone ? null : had)
  const save = async () => {
    setBusy(true)
    try {
      const kept = id ? await changeCharacter(id, c) : await makeCharacter(c)
      if (picture) await setPicture(kept.id, picture)
      else if (pictureGone && had) await removePicture(kept.id)
      toast(id ? `${kept.name} is changed.` : `${kept.name} is ready.`, undefined, 'task-done')
      onClose()
    } catch (e) { setProblem((e as Error).message) }
    setBusy(false)
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={id ? `Change ${character.name}` : 'New character'}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !c.name.trim()} onClick={() => void save()}>{id ? 'Save' : 'Make it'}</Button></>}>
      <form className="chr__form" onSubmit={(e) => { e.preventDefault(); void save() }}>
        <div className="app-row" style={{ alignItems: 'center' }}>
          <span className="d-avatar d-avatar--lg">{shown ? <img src={shown} alt="" /> : initials(c.name || '?')}</span>
          <label className="d-button d-button--sm">
            <Icon icon={ImagePlus} size="sm" />{shown ? 'Another picture…' : 'A picture…'}
            <input type="file" accept="image/png,image/jpeg,image/webp,image/gif" hidden onChange={(e) => { const f = e.target.files?.[0]; if (f) { setPictureFile(f); setPictureGone(false) } e.target.value = '' }} />
          </label>
          {shown && <Button size="sm" variant="ghost" onClick={() => { setPictureFile(null); setPictureGone(true) }}>No picture</Button>}
        </div>
        <label className="d-field"><span className="d-field__label">Name</span><input className="d-input" autoFocus maxLength={60} value={c.name} onChange={(e) => setC({ ...c, name: e.target.value })} placeholder="Mira" /></label>
        <label className="d-field"><span className="d-field__label">What it is, in a few words</span><input className="d-input" value={c.about} onChange={(e) => setC({ ...c, about: e.target.value })} placeholder="Reads long documents and answers with sources" /></label>
        <div className="chr__pair">
          <div className="d-field"><span className="d-field__label">Model</span>
            <Select label="Its model" value={c.model ?? ''} onChange={(v) => setC({ ...c, model: v || null })} options={[{ value: '', label: 'The one a new session would have' }, ...choices]} /></div>
          <div className="d-field"><span className="d-field__label">Thinking</span>
            <Select label="Whether it thinks first" value={c.thinking ?? ''} onChange={(v) => setC({ ...c, thinking: v || null })} options={[{ value: '', label: "As its model does" }, { value: 'off', label: 'Off' }, { value: 'on', label: 'On' }]} /></div>
        </div>
        <div className="d-field"><span className="d-field__label">Voice</span>
          <div className="app-row">
            <div style={{ flex: 1 }}><Select label="Its voice" value={c.voice ?? ''} onChange={(v) => setC({ ...c, voice: v || null })}
              options={[{ value: '', label: 'The one you chose for voice mode' }, ...voices.map((v, i) => ({ value: v.id, label: `Voice ${i + 1} (${v.id})${v.present ? '' : ', not downloaded'}` }))]} /></div>
            {c.voice && voices.find((v) => v.id === c.voice)?.present && <Button variant="ghost" size="sm" onClick={() => void new Audio(`/api/v1/voice/voices/${c.voice}`).play()}><Icon icon={Play} size="sm" />Hear it</Button>}
          </div>
          <span className="d-field__help">What its answers are read aloud in, and what it speaks in voice mode.</span>
        </div>
        <div className="d-field">
          <span className="d-field__label chr__temp">Temperature <Switch label="Its own temperature" checked={c.temperature !== null} onChange={(on) => setC({ ...c, temperature: on ? 0.7 : null })} /></span>
          {c.temperature === null
            ? <span className="d-field__help">Its model's own settings. Turn it on to choose: low is steady, high is varied.</span>
            : <Slider label="Temperature" min={0} max={2} step={0.05} value={c.temperature} onChange={(v) => setC({ ...c, temperature: v })} format={(v) => v.toFixed(2)} />}
        </div>
        <label className="d-field">
          <span className="d-field__label">Instructions <span className="d-text-tertiary chr__count">{c.instructions.length.toLocaleString()} / {MOST.toLocaleString()}</span></span>
          <textarea className="d-input chr__instructions" rows={8} maxLength={MOST} value={c.instructions} onChange={(e) => setC({ ...c, instructions: e.target.value })}
            placeholder={'Answer first, then the steps.\nGive your sources.'} />
          <span className="d-field__help">Told to the model after Demido's own words, as yours. Short and plain works best with a small model.</span>
        </label>
        {problem && <Signal level="caution">{problem}</Signal>}
      </form>
    </Dialog>
  )
}

export function Characters() {
  const navigate = useNavigate()
  const list = useCharacters((s) => s.list)
  const error = useCharacters((s) => s.error)
  const choices = useModelChoices()
  const [editing, setEditing] = useState<Character | NewCharacter | null>(null)
  const [deleting, setDeleting] = useState<Character | null>(null)
  useEffect(() => watchCharacters(), [])
  const start = async (c: Character) => {
    const id = await newSession(undefined, c.id)
    if (id) navigate(`/sessions/${id}`)
  }
  const modelName = (m: string | null) => (m ? choices.find((x) => x.value === m)?.label.replace(/, loaded$/, '') ?? m : 'the session’s')
  const [q, setQ] = useSearched()
  const page = useRef<HTMLDivElement>(null)
  const needle = q.trim()
  useThingShown(page, useParams()['*'], list !== null && !needle)
  const found = list && needle ? list.filter((c) => answers(needle, c.name, `${c.about} ${c.instructions} ${c.model ?? ''}`)) : list
  const bring = useRef<HTMLInputElement>(null)
  const bringIn = async (file: File) => {
    try {
      const { character, notes } = await importCharacter(file)
      toast(`${character.name} is brought in.${notes.length ? ` ${notes.join(' ')}` : ''}`, undefined, 'task-done')
    } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
  }
  const menu = (c: Character): MenuEntry[] => [
    { label: 'Start a session', lead: <Icon icon={MessageSquare} size="sm" />, onSelect: () => void start(c) },
    { label: 'Talk with it', lead: <Icon icon={AudioLines} size="sm" />, onSelect: () => navigate(`/voice/talk?character=${encodeURIComponent(c.id)}`) },
    { label: 'Change…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => setEditing(c) },
    { label: 'Make a copy', lead: <Icon icon={Copy} size="sm" />, onSelect: () => setEditing({ name: `${c.name} (copy)`.slice(0, 60), about: c.about, model: c.model, thinking: c.thinking, temperature: c.temperature, instructions: c.instructions, voice: c.voice }) },
    { label: 'Save as a file', lead: <Icon icon={Download} size="sm" />, onSelect: () => download(c) },
    { kind: 'sep' },
    { label: 'Delete…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setDeleting(c) },
  ]
  return (
    <Page title="Characters" lead="A name, a way of behaving, and a model." about={<><p>Start a session with a character and it is told the character's instructions, with its model, its thinking and its temperature. A session can also be set to one from its message box. Its answers are read aloud in its voice, and you can talk with it in voice mode.</p><p>A character goes out as a file and comes in from one: a character card, the form chat apps share characters in. A card from another app becomes a character with instructions made from what it says.</p></>}
      actions={<>
        <input ref={bring} type="file" accept=".png,.json,image/png,application/json" hidden onChange={(e) => { const f = e.target.files?.[0]; if (f) void bringIn(f); e.target.value = '' }} />
        <Button onClick={() => bring.current?.click()}><Icon icon={Upload} />Bring one in…</Button>
        {list && list.length > 0 && <Button variant="primary" onClick={() => setEditing(BLANK)}><Icon icon={Plus} />New character</Button>}
      </>}>
      {error && <Signal level="caution">The core did not say. {error}</Signal>}
      {!list && !error && <Skeleton rows={3} lead />}
      {list && list.length === 0 && <Empty icon={UserRound} title="No characters yet" text="A name, a model and your instructions: a session started with it follows them." action={<Button variant="primary" onClick={() => setEditing(BLANK)}><Icon icon={Plus} />New character</Button>} />}
      {list && list.length > 0 && (
        <>
        <Find value={q} onChange={setQ} label={`Search ${plural(list.length, 'character')}`} />
        {!found!.length && <Empty compact icon={SearchX} title={`No character answers to “${needle}”`} text="Their names, what is said about them, their instructions and their models are searched." action={<Button size="sm" onClick={() => setQ('')}>Show all characters</Button>} />}
        <div className="app-grid" ref={page}>
          {found!.map((c) => (
            <ContextMenu key={c.id} items={menu(c)}>
              <article className="d-card chr__card" data-thing={c.id}>
                <header className="d-card__head">
                  <Avatar c={c} size="lg" />
                  <div className="app-stack" style={{ gap: 'var(--d-space-2)', flex: 1, minWidth: 0 }}>
                    <h3 className="d-card__title">{c.name}</h3>
                    {c.about && <span className="d-card__sub">{c.about}</span>}
                  </div>
                  <Menu align="end" trigger={<Button size="sm" variant="ghost" iconOnly aria-label={`More for ${c.name}`}><Icon icon={MoreHorizontal} size="sm" /></Button>} items={menu(c)} />
                </header>
                <div className="d-card__body app-stack">
                  <Facts rows={[['Model', modelName(c.model)], ['Temperature', c.temperature === null ? 'its model’s own' : c.temperature.toFixed(2)], ['Thinking', c.thinking ?? 'as its model does'], ['Voice', c.voice ?? 'the one you chose']]} />
                  {c.instructions ? <Brief className="d-type-caption d-text-secondary chr__said" text={c.instructions} /> : <p className="d-type-caption d-text-tertiary">No instructions: only its name.</p>}
                </div>
                <footer className="d-card__foot">
                  <Button variant="primary" onClick={() => void start(c)}><Icon icon={MessageSquare} size="sm" />Start a session</Button>
                  <Button variant="ghost" onClick={() => setEditing(c)}>Change</Button>
                </footer>
              </article>
            </ContextMenu>
          ))}
        </div>
        </>
      )}
      {editing && <Editor character={editing} onClose={() => setEditing(null)} />}
      {deleting && <Dialog open onOpenChange={(o) => !o && setDeleting(null)} title={`Delete ${deleting.name}?`} text="Sessions set to it stay, with everything said in them, and are set to none."
        actions={<><Button onClick={() => setDeleting(null)}>Keep</Button><Button variant="danger" onClick={() => { const gone = deleting; setDeleting(null); void deleteCharacter(gone.id).then(() => toast(`${gone.name} is deleted.`)) }}>Delete</Button></>} />}
    </Page>
  )
}

export const feature: Feature = { id: 'characters', title: 'Characters', icon: UserRound, group: 'library', order: 2, path: 'characters', Page: Characters }
