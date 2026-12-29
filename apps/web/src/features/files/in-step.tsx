/* How keeping a vault in step with another stands (DECISIONS I10): held, with why and what the person may decide, or
   some files that could not be. Shown where the vault is: whole in Files, and in the Vault's narrow list as one line that
   opens it. Nothing is deleted or copied while it is held, so what is asked here can wait. */
import { useEffect, useState } from 'react'
import { CoreProblem } from '@/data/core'
import { HELD_SAID, keepInStep, readPlaces, stepNow, type Place } from '@/data/places'
import { toast } from '@/data/toasts'
import { Button, Dialog, Glyph, Signal } from '@/ui'

const files = (n: number) => (n === 1 ? '1 file' : `${n.toLocaleString()} files`)

export function InStep({ place, brief = false }: { place: Place; brief?: boolean }) {
  const [open, setOpen] = useState(false)
  const [asking, setAsking] = useState(false)
  const [busy, setBusy] = useState(false)
  const now = place.in_step
  const held = now?.held
  const nothing = !place.keep_in_step || !now || (!held && !now.left.length)
  // Put right by itself while it was being looked at: the next time is another story, and is not opened unasked.
  useEffect(() => { if (nothing) { setOpen(false); setAsking(false) } }, [nothing])
  if (nothing) return null
  const deletes = held ? held.deletes_here + held.deletes_there : 0
  const go = async (yes?: string) => {
    setBusy(true)
    try {
      const done = await stepNow(place.id, yes)
      setAsking(false)
      setOpen(false)
      if (!done.left.length) toast(`${place.name} is in step again.`, undefined, 'task-done')
    } catch (e) {
      // Held still, or anew because more is gone by now: what is shown here says it, once it is read again.
      if (yes) { setAsking(false); toast(e instanceof CoreProblem && e.status === 409 ? 'Nothing was deleted: more changed meanwhile. Look at it again.' : `Nothing was deleted. ${(e as Error).message}`, undefined, 'task-failed') }
    } finally {
      await readPlaces()
      setBusy(false)
    }
  }
  const stop = () => void keepInStep(place.id, '').then(readPlaces, (e: Error) => toast(e.message, undefined, 'task-failed'))
  const size = brief ? undefined : ('sm' as const)
  const acts = held && (
    <>
      {held.go_on && <Button size={size} disabled={busy} onClick={() => (deletes ? setAsking(true) : void go(held.go_on!))}>{deletes ? 'Go on…' : 'Go on'}</Button>}
      <Button size={size} variant={held.go_on ? 'ghost' : undefined} disabled={busy} onClick={() => void go()}>{busy ? 'Looking…' : 'Look again'}</Button>
      <Button size={size} variant="ghost" disabled={busy} onClick={stop}>Stop keeping it in step</Button>
    </>
  )
  const left = now.left.length > 0 && (
    <ul className="d-disclosure__body in-step__files">
      {now.left.map((l) => <li key={l.path}><span className="d-mono">{l.path}</span><span className="d-text-secondary">{l.why}</span></li>)}
      {now.left_in_all > now.left.length && <li className="d-text-tertiary">and {(now.left_in_all - now.left.length).toLocaleString()} more</li>}
    </ul>
  )
  const leftSaid = `${files(now.left_in_all)} could not be kept in step`
  return (
    <div className="in-step" data-brief={brief ? '' : undefined}>
      {brief ? (
        <button type="button" className="in-step__brief" onClick={() => setOpen(true)}>
          <Glyph name="task-needs-input" tone="caution" />
          <span><b>{held ? 'Not kept in step now' : leftSaid}</b>{held && <small>{HELD_SAID[held.why] ?? held.message}</small>}</span>
        </button>
      ) : (
        <>
          {held && <Signal level="caution" actions={acts}><strong>{place.name} is not kept in step now.</strong> {held.message}</Signal>}
          {left && <details className="d-disclosure"><summary>{leftSaid}</summary>{left}</details>}
        </>
      )}
      {open && !asking && (
        <Dialog open onOpenChange={(o) => !o && setOpen(false)} title={held ? `${place.name} is not kept in step now` : leftSaid} text={held?.message}
          actions={acts || <Button onClick={() => setOpen(false)}>Close</Button>}>
          {held && left ? <><p>{leftSaid}:</p>{left}</> : left}
        </Dialog>
      )}
      {asking && held?.go_on && (
        <Dialog open onOpenChange={(o) => !o && setAsking(false)} title={`Delete ${files(deletes)}?`}
          text={[
            held.deletes_here ? `${files(held.deletes_here)} in Demido's vault, kept for 30 days to be put back.` : '',
            held.deletes_there ? `${files(held.deletes_there)} in ${place.keep_in_step}, moved to its .trash folder.` : '',
            'Only go on if you deleted them on the other side yourself.',
          ].filter(Boolean).join(' ')}
          actions={<><Button onClick={() => setAsking(false)}>Cancel</Button><Button variant="danger" disabled={busy} onClick={() => void go(held.go_on!)}>{busy ? 'Deleting…' : `Delete ${files(deletes)}`}</Button></>}>
          <ul className="in-step__files in-step__files--asked">
            {held.some.map((p) => <li key={p}><span className="d-mono">{p}</span></li>)}
            {deletes > held.some.length && <li className="d-text-tertiary">and {(deletes - held.some.length).toLocaleString()} more</li>}
          </ul>
        </Dialog>
      )}
    </div>
  )
}
