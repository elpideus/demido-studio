/* The words of a text on the chart: asked for where it is put, and when they are changed. */
import { useState } from 'react'
import { Button, Dialog } from '@/ui'

export function WordsDialog({ value, onDone, onClose }: { value: string; onDone: (text: string) => void; onClose: () => void }) {
  const [text, setText] = useState(value)
  const ok = Boolean(text.trim())
  const go = () => { if (ok) { onDone(text.trim()); onClose() } }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Text on the chart" actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!ok} onClick={go}>{value ? 'Change' : 'Put it there'}</Button></>}>
      <label className="d-field"><span className="d-field__label">Words</span>
        <textarea className="d-input" rows={3} autoFocus maxLength={400} value={text} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); go() } }} />
        <span className="d-field__help">It stays at this time and price.</span>
      </label>
    </Dialog>
  )
}
