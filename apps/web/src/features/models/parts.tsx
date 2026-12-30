/* What the pages of Models share: what a model can do, at a glance; how full the graphics card is; the bar of a download;
   asking for a name. */
import { useState, type ReactNode } from 'react'
import type { LucideIcon } from 'lucide-react'
import { useCard } from '@/data/card'
import { useLocal, type LocalModel } from '@/data/local-models'
import { Button, Dialog, Icon } from '@/ui'
import { memory } from '@/ui/format'
import { Fact, FactList, Fold } from '@/ui/list'
import { gb, notWhole } from './words'

/** One thing a model can or cannot do. `on`: it can; `null`: not known yet. */
export interface Can { icon: LucideIcon; on: boolean | null; name: string; text: ReactNode }
export function CanDo({ all }: { all: Can[] }) {
  return (
    <ul className="mdl-can">
      {all.map((c) => <li key={c.name} data-off={c.on ? undefined : ''}><Icon icon={c.icon} /><b>{c.name}</b><small>{c.text}</small></li>)}
    </ul>
  )
}

export function Bar({ part, label, unknown }: { part: number; label: string; unknown?: boolean }) {
  const n = Math.min(100, Math.max(0, part))
  return <div className="d-meter" role="meter" aria-valuenow={Math.floor(n)} aria-valuemin={0} aria-valuemax={100} aria-label={label} data-indeterminate={unknown ? '' : undefined}><span style={{ '--d-meter': `${n}%` } as React.CSSProperties} /></div>
}

/** Asks for a name. It stays open when what was asked did not work: why is said beside it. */
export function NameDialog({ title, text, label, value = '', placeholder, go, onGo, onClose }: { title: string; text?: string; label: string; value?: string; placeholder?: string; go: string; onGo: (name: string) => Promise<boolean>; onClose: () => void }) {
  const [typed, setTyped] = useState(value)
  const [busy, setBusy] = useState(false)
  const save = async () => {
    if (!typed.trim() || busy) return
    setBusy(true)
    const done = await onGo(typed.trim())
    setBusy(false)
    if (done) onClose()
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title} text={text}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!typed.trim() || busy} onClick={() => void save()}>{go}</Button></>}>
      <form onSubmit={(e) => { e.preventDefault(); void save() }}>
        <input className="d-input" autoFocus aria-label={label} placeholder={placeholder} maxLength={60} value={typed} onFocus={(e) => e.target.select()} onChange={(e) => setTyped(e.target.value)} />
      </form>
    </Dialog>
  )
}

/** Whether all of it fits on the card beside the memory kept free, as measured, or by its file until it was. */
export function fitsHere(m: LocalModel, card: number, margin: number): { yes: boolean; words: string } {
  if (notWhole(m)) return { yes: false, words: 'not a whole model' }
  const takes = m.needs_mb ?? m.size / 1024 / 1024
  const spare = card * 1024 - margin - takes
  const apart = m.setup.experts_in_memory || m.setup.ffn_in_memory
  return spare < 0 || apart ? { yes: false, words: apart ? 'in part, the rest beside it' : 'not all of it' } : { yes: true, words: `yes, ${gb(spare)} to spare` }
}

/** The graphics card: what is on it now, and whether this model fits. */
export function CardMemory({ m }: { m: LocalModel }) {
  const card = useCard()
  const margin = useLocal((s) => s.list?.engine.margin_mb) ?? 0
  const loaded = useLocal((s) => s.list?.models)?.filter((x) => x.state === 'loaded') ?? []
  if (!card) return null
  const mine = m.state === 'loaded' ? (m.needs_mb ?? 0) / 1024 : 0
  const others = loaded.filter((x) => x.id !== m.id).reduce((n, x) => n + (x.needs_mb ?? 0), 0) / 1024
  const rest = Math.max(0, card.used - mine - others)
  const part = (n: number) => ({ '--d-part': `${Math.min(100, (n / card.total) * 100)}%` }) as React.CSSProperties
  return (
    <Fold id="models.memory" title="Graphics card" end={`${card.used.toFixed(1)} of ${memory(card.total)}`}>
      <div className="d-budget"><div className="d-budget__bar" role="img" aria-label={`Graphics memory: ${card.used.toFixed(1)} of ${memory(card.total)} in use`}>
        {mine > 0 && <span data-part="model" style={part(mine)} />}
        {others > 0 && <span data-part="agent" style={part(others)} />}
        {rest > 0 && <span data-part="aux" style={part(rest)} />}
      </div></div>
      <FactList>
        <Fact name="Fits">{fitsHere(m, card.total, margin).words}</Fact>
        <Fact name={mine > 0 ? 'This model' : 'It needs'}>{m.needs_mb !== null ? gb(m.needs_mb) : 'not measured yet'}</Fact>
        {others > 0 && <Fact name="Other models">{memory(others)}</Fact>}
        {rest >= 0.05 && <Fact name="Everything else">{memory(rest)}</Fact>}
        <Fact name="Kept free">{gb(margin)}</Fact>
      </FactList>
    </Fold>
  )
}
