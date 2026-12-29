/* A character written: its picture, its name, what it is for and what it is told. A new one, a copy, or one that is there. What
   is typed is kept until it is saved, so a press beside the dialog loses nothing. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { ImagePlus } from 'lucide-react'
import { changeCharacter, makeCharacter, pictureOf, readCharacters, removePicture, setPicture, useCharacters, type Character, type NewCharacter } from '@/data/characters'
import { useDraft } from '@/data/drafts'
import { toast } from '@/data/toasts'
import { Button, Dialog, Icon, Signal } from '@/ui'
import { Face } from '@/ui/list'
import { count } from '@/ui/format'
import { HowItAnswers, partsOf } from './answers'

const NAME = 60
/** The most letters it can be told, as the core has it. */
export const MOST = 8000
const BLANK: NewCharacter = { name: '', about: '', model: null, thinking: null, temperature: null, instructions: '', voice: null }
/** What is being written: a new one, a copy of one, or one that is there. */
export type Writing = { new: true } | { copy: Character } | { change: Character }

export function Editor({ writing, onClose, onDone }: { writing: Writing; onClose: () => void; onDone: (c: Character) => void }) {
  const there = 'change' in writing ? writing.change : null, from = 'copy' in writing ? writing.copy : null
  const [none] = useState<NewCharacter>(() => (from ? { ...partsOf(from), name: `${from.name.slice(0, NAME - 7)} (copy)` } : there ? partsOf(there) : BLANK))
  const name = `character/${there?.id ?? (from ? `copy/${from.id}` : 'new')}`
  const [c, setC] = useDraft<NewCharacter>(name, none)
  // Typed before, and not saved: said, since it is not what the character is.
  const [resumed, setResumed] = useState(() => JSON.stringify(c) !== JSON.stringify(none))
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const source = there ?? from
  const had = source && pictureOf(source)
  // A picture chosen now, or the one it had taken away: given to the core when it is saved.
  const [picture, setChosen] = useState<File | null>(null)
  const [without, setWithout] = useState(false)
  const preview = useMemo(() => (picture ? URL.createObjectURL(picture) : null), [picture])
  useEffect(() => () => { if (preview) URL.revokeObjectURL(preview) }, [preview])
  const shown = preview ?? (without ? null : had)
  const change = (part: Partial<NewCharacter>) => setC((was) => ({ ...was, ...part }))
  // Made, though its picture was not taken: trying again changes it, and does not make another.
  const made = useRef<Character | null>(null)
  const save = async () => {
    if (busy || !c.name.trim()) return
    setBusy(true)
    try {
      // How it answers is changed on its page: as it is now, not as it was when this was opened.
      const now = there && (useCharacters.getState().list?.find((x) => x.id === there.id) ?? there)
      const kept = now ? await changeCharacter(now.id, { ...partsOf(now), name: c.name, about: c.about, instructions: c.instructions }) : made.current ? await changeCharacter(made.current.id, c) : (made.current = await makeCharacter(c))
      if (picture) await setPicture(kept.id, picture)
      else if (there && without && had) await removePicture(kept.id)
      else if (from && had && !without) await setPicture(kept.id, await fetch(had).then((r) => r.blob()))
      setC(none)
      toast(there ? `${kept.name} is changed.` : `${kept.name} is ready.`, undefined, 'task-done')
      await readCharacters()
      onDone(kept)
    } catch (e) {
      setProblem((e as Error).message)
      setBusy(false)
    }
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={there ? `Change ${there.name}` : from ? `Copy ${from.name}` : 'New character'}
      actions={<><Button onClick={() => { setC(none); onClose() }}>Cancel</Button><Button variant="primary" disabled={busy || !c.name.trim()} onClick={() => void save()}>{busy ? 'Saving…' : there ? 'Save' : 'Make it'}</Button></>}>
      <form className="chr-form" onSubmit={(e) => { e.preventDefault(); void save() }}>
        {resumed && <Signal level="note" actions={<Button size="sm" onClick={() => { setC(none); setResumed(false) }}>{there ? 'Back to how it is' : 'Begin again'}</Button>}>This is what you had typed before, and not saved.</Signal>}
        <div className="chr-form__face">
          <Face size="xl" name={c.name || '?'} seed={there?.id ?? c.name} picture={shown} />
          <div className="app-row">
            <label className="d-button d-button--sm"><Icon icon={ImagePlus} size="sm" />{shown ? 'Another picture…' : 'Choose a picture…'}
              <input className="chr-form__file" type="file" accept="image/png,image/jpeg,image/webp,image/gif" onChange={(e) => { const f = e.target.files?.[0]; if (f) { setChosen(f); setWithout(false) } e.target.value = '' }} /></label>
            {shown && <Button size="sm" variant="ghost" onClick={() => { setChosen(null); setWithout(true) }}>No picture</Button>}
          </div>
        </div>
        <label className="d-field"><span className="d-field__label">Name</span><input className="d-input" autoFocus dir="auto" maxLength={NAME} value={c.name} onChange={(e) => change({ name: e.target.value })} placeholder="Mira" /></label>
        <label className="d-field"><span className="d-field__label">What it is for, in a few words</span><input className="d-input" dir="auto" value={c.about} onChange={(e) => change({ about: e.target.value })} placeholder="Reads long documents and answers with sources" /></label>
        <label className="d-field">
          <span className="d-field__label chr-form__count">What it is told <small>{count(c.instructions.length)} of {count(MOST)}</small></span>
          <textarea className="d-input" rows={9} dir="auto" maxLength={MOST} value={c.instructions} onChange={(e) => change({ instructions: e.target.value })} placeholder={'You help me read contracts.\nAnswer first, then the reasons. Say where in the text you found it.'} />
          <span className="d-field__help">Who it is, how it speaks, what to do and what to leave. Short and plain works best with a small model.</span>
        </label>
        {!there && <HowItAnswers value={c} onChange={change} />}
        {problem && <Signal level="caution">{problem}</Signal>}
      </form>
    </Dialog>
  )
}
