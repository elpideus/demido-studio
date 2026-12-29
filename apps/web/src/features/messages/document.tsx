/* A file that came with a message: one that can be looked at here opens in a window of its own (DECISIONS I45), and is saved
   by the button beside it; any other is saved. */
import { useContext, type ReactNode } from 'react'
import { Download } from 'lucide-react'
import { HoldContext } from '@/data/holds'
import { lookOf, showFile } from '@/desktop/viewers'
import { Icon } from '@/ui'
import './document.css'

/** `at`: where it is read from; `save`: where it is saved from. Neither for one that is not here yet. */
export function Document({ name, at, save, children }: { name: string; at?: string; save?: string; children: ReactNode }) {
  const from = useContext(HoldContext)
  const look = lookOf(name)
  if (!look || !at) return <a className="wa__doc" href={save} download={name}>{children}<Icon icon={Download} size="sm" /></a>
  return (
    <div className="wa__doc" data-look="">
      <button type="button" className="wa__doc-look" aria-label={`Look at ${name}`} onClick={() => showFile({ url: at, name, look, save }, from)}>{children}</button>
      <a className="wa__doc-save" href={save} download={name} aria-label={`Save ${name} on this computer`} title="Save it on this computer"><Icon icon={Download} size="sm" /></a>
    </div>
  )
}
