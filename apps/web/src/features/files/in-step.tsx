/* How keeping a vault in step with another stands (DECISIONS I10): held, with why and what the person may decide, or
   some files that could not be. Shown where the vault is: in Files and in the Vault. Nothing is deleted or copied while
   it is held, so what is asked here can wait. */
import { useState } from 'react'
import { keepInStep, readPlaces, stepNow, type Place } from '@/data/places'
import { toast } from '@/data/store'
import { Button, Dialog, Signal } from '@/ui'

const files = (n: number) => (n === 1 ? '1 file' : `${n.toLocaleString()} files`)

export function InStep({ place }: { place: Place }) {
  const [asking, setAsking] = useState(false)
  const [busy, setBusy] = useState(false)
  const now = place.in_step
  const held = now?.held
  if (!place.keep_in_step || !now || (!held && !now.left.length)) return null
  const deletes = held ? held.deletes_here + held.deletes_there : 0
  const go = async (yes?: string) => {
    setBusy(true)
    try {
      const done = await stepNow(place.id, yes)
      setAsking(false)
      if (!done.left.length) toast(`${place.name} is in step again.`, undefined, 'task-done')
    } catch (e) {
      // Held still, or anew because more is gone by now: what is shown here says it, once it is read again.
      if (yes) { setAsking(false); toast(`Nothing was deleted. ${(e as Error).message}`, undefined, 'task-failed') }
    } finally {
      await readPlaces()
      setBusy(false)
    }
  }
  const stop = () => void keepInStep(place.id, '').then(readPlaces, (e: Error) => toast(e.message, undefined, 'task-failed'))
  return (
    <div className="in-step">
      {held && (
        <Signal level="caution" actions={<>
          {held.go_on && <Button size="sm" disabled={busy} onClick={() => (deletes ? setAsking(true) : void go(held.go_on!))}>{deletes ? 'Go on…' : 'Go on'}</Button>}
          <Button size="sm" variant={held.go_on ? 'ghost' : undefined} disabled={busy} onClick={() => void go()}>{busy ? 'Looking…' : 'Look again'}</Button>
          <Button size="sm" variant="ghost" disabled={busy} onClick={stop}>Stop keeping it in step</Button>
        </>}>
          <strong>{place.name} is not kept in step now.</strong> {held.message}
        </Signal>
      )}
      {now.left.length > 0 && (
        <details className="d-disclosure">
          <summary>{files(now.left_in_all)} could not be kept in step</summary>
          <ul className="d-disclosure__body in-step__files">
            {now.left.map((l) => <li key={l.path}><span className="d-mono">{l.path}</span><span className="d-text-secondary">{l.why}</span></li>)}
            {now.left_in_all > now.left.length && <li className="d-text-tertiary">and {(now.left_in_all - now.left.length).toLocaleString()} more</li>}
          </ul>
        </details>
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
