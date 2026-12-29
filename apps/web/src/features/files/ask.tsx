/* What is asked in a dialog about a file: a name, or whether it goes for good. */
import { useEffect, useRef, useState } from 'react'
import { deleteFile, type FolderEntry } from '@/data/session-files'
import { toast } from '@/data/toasts'
import { Button, Dialog, Signal } from '@/ui'

/** A name asked for in a dialog: for a new file, or a new place. `done` gives the core's words when it says no. The name at the
    end of the path is chosen, without its ending, ready to be typed over. */
export function NameIt({ title, text, initial, action, done, onClose, label = 'Where, in the folder' }: { title: string; text: string; initial: string; action: string; done: (name: string) => Promise<string | null>; onClose: () => void; label?: string }) {
  const [name, setName] = useState(initial)
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const box = useRef<HTMLInputElement>(null)
  useEffect(() => {
    const from = initial.lastIndexOf('/') + 1, dot = initial.lastIndexOf('.')
    box.current?.setSelectionRange(from, dot > from ? dot : initial.length)
  }, [initial])
  const go = async () => {
    if (!name.trim() || busy) return
    setBusy(true)
    const said = await done(name.trim())
    setBusy(false)
    if (said) setProblem(said)
    else onClose()
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title} text={text}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!name.trim() || busy} onClick={() => void go()}>{action}</Button></>}>
      <form className="app-stack files__ask" onSubmit={(e) => { e.preventDefault(); void go() }}>
        <label className="d-field"><span className="d-field__label">{label}</span><input ref={box} className="d-input" spellCheck={false} autoComplete="off" autoFocus value={name} onChange={(e) => { setName(e.target.value); setProblem(null) }} /></label>
        {problem && <Signal level="caution">{problem}</Signal>}
      </form>
    </Dialog>
  )
}

/** Asks before something too big to keep is deleted for good: it cannot be put back. */
export function ForGood({ session, entry, why, onDone, onClose }: { session: string; entry: FolderEntry; why: string; onDone: () => void; onClose: () => void }) {
  const [problem, setProblem] = useState<string | null>(null)
  const go = async () => {
    try {
      await deleteFile(session, entry.path, true)
      toast(`${entry.name} deleted for good.`, undefined, 'task-done')
      onDone()
    } catch (e) {
      setProblem((e as Error).message)
    }
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`Delete ${entry.name} for good?`}
      text={`${why} Deleted for good, it cannot be put back, by Demido or from your system's trash.`}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="danger" onClick={() => void go()}>Delete for good</Button></>}>
      {problem && <Signal level="caution">{problem}</Signal>}
    </Dialog>
  )
}
