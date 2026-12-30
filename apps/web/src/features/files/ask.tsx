/* A name asked for in a dialog. (What else is asked about files: questions.tsx.) */
import { useCallback, useState } from 'react'
import { Button, Dialog, Signal } from '@/ui'

/** A name asked for in a dialog: for a new file, or a new place. `done` gives the core's words when it says no. The name at the
    end of the path is chosen, without its ending, ready to be typed over. */
export function NameIt({ title, text, initial, action, done, onClose, label = 'Where, in the folder', sample }: { title: string; text: string; initial: string; action: string; done: (name: string) => Promise<string | null>; onClose: () => void; /** What comes of the name that is typed. */ sample?: (name: string) => string; label?: string }) {
  const [name, setName] = useState(initial)
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  /** The field, once the dialog has drawn it, which is after this: the name without its ending is taken, to be written over. */
  const box = useCallback((el: HTMLInputElement | null) => {
    if (!el) return
    const from = initial.lastIndexOf('/') + 1, dot = initial.lastIndexOf('.')
    const take = () => { el.focus(); el.setSelectionRange(from, dot > from ? dot : initial.length) }
    take()
    // After another question, that one gives the keyboard back to where it was before it, once it is gone: this one waits for it.
    const t = window.setTimeout(() => { if (el.ownerDocument.activeElement !== el) take() }, 0)
    return () => window.clearTimeout(t)
  }, [initial])
  const go = async () => {
    if (!name.trim() || busy) return
    setBusy(true)
    // A space at an end is a slip where it is typed, and a part of the name where it was before.
    const said = await done(initial === initial.trim() ? name.trim() : name)
    setBusy(false)
    if (said) setProblem(said)
    else onClose()
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title} text={text}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!name.trim() || busy} onClick={() => void go()}>{action}</Button></>}>
      <form onSubmit={(e) => { e.preventDefault(); void go() }}>
        <label className="d-field"><span className="d-field__label">{label}</span><input ref={box} className="d-input" spellCheck={false} autoComplete="off" autoFocus value={name} onChange={(e) => { setName(e.target.value); setProblem(null) }} /></label>
        {sample && name.trim() && <p className="files__sample" dir="auto">{sample(name.trim())}</p>}
        {problem && <Signal level="caution">{problem}</Signal>}
      </form>
    </Dialog>
  )
}
