/* Larger and smaller, for pictures and PDFs: one small bar at the bottom of what is shown. */
import type { ReactNode } from 'react'
import { Maximize, ZoomIn, ZoomOut } from 'lucide-react'
import { Button, Icon, Tip } from '@/ui'

export const STEPS = [0.1, 0.25, 0.33, 0.5, 0.67, 0.8, 1, 1.25, 1.5, 2, 3, 4, 6, 8]

export function Zoom({ at, onStep, onWhole, whole, note, children }: { at: number; onStep: (way: 1 | -1) => void; onWhole: () => void; whole: string; note?: string; children?: ReactNode }) {
  return (
    <div className="files__zoom" role="toolbar" aria-label="How large">
      {note && <span className="files__zoom-note">{note}</span>}
      <Tip label="Smaller"><Button variant="ghost" size="sm" iconOnly aria-label="Smaller" disabled={at <= STEPS[0]!} onClick={() => onStep(-1)}><Icon icon={ZoomOut} size="sm" /></Button></Tip>
      <span className="files__zoom-at" aria-live="polite">{Math.round(at * 100)}%</span>
      <Tip label="Larger"><Button variant="ghost" size="sm" iconOnly aria-label="Larger" disabled={at >= STEPS.at(-1)!} onClick={() => onStep(1)}><Icon icon={ZoomIn} size="sm" /></Button></Tip>
      <Tip label={whole}><Button variant="ghost" size="sm" iconOnly aria-label={whole} onClick={onWhole}><Icon icon={Maximize} size="sm" /></Button></Tip>
      {children}
    </div>
  )
}
