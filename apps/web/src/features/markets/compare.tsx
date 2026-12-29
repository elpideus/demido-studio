/* Adding symbols to compare with this one (M30): their lines rebased where the chart starts, in percent. */
import { useState } from 'react'
import { X } from 'lucide-react'
import { Button, Dialog, Icon } from '@/ui'
import { isSend } from '@/ui/keys'
import { List, Row } from '@/ui/list'
import { COMPARE_COLOURS } from './colours'
import { matching } from './find'
import { KIND } from './kept'
import type { Market } from './market'

export function CompareDialog({ m, onClose }: { m: Market; onClose: () => void }) {
  const [q, setQ] = useState('')
  const { compare, symbol } = m
  const hits = matching(m.symbols, q).filter((s) => s.id !== symbol && !compare.includes(s.id))
  const add = (id: string) => { m.setCompare([...compare, id]); setQ('') }
  const full = compare.length >= COMPARE_COLOURS.length
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`Compare with ${symbol}`} text="Each line starts at 0% at the first candle shown, so the price axis says how far each one moved." actions={<Button onClick={onClose}>Done</Button>}>
      <div className="mkc">
        {compare.length > 0 && (
          <ul className="mkc__on">
            {compare.map((id, k) => <li key={id}><span className="mk__dot" style={{ background: COMPARE_COLOURS[k % COMPARE_COLOURS.length] }} />{id}<Button size="sm" variant="ghost" iconOnly aria-label={`Stop comparing ${id}`} onClick={() => m.setCompare(compare.filter((x) => x !== id))}><Icon icon={X} size="sm" /></Button></li>)}
          </ul>
        )}
        {full ? <p className="mkr__said">Five at most: as many as can be told apart.</p> : (
          <>
            <input className="d-input" type="search" autoFocus placeholder="Find a symbol to compare" aria-label="Find a symbol to compare" value={q} onChange={(e) => setQ(e.target.value)}
              onKeyDown={(e) => { if (isSend(e) && hits[0]) { e.preventDefault(); add(hits[0].id) } else if (e.key === 'Escape' && q) { e.preventDefault(); e.stopPropagation(); setQ('') } }} />
            <div className="mkc__hits">
              {hits.length ? <List label="Symbols to compare">{hits.map((s) => <Row key={s.id} opens={false} name={s.id} title={s.id} sub={s.name} end={KIND[s.kind] ?? s.kind} onSelect={() => add(s.id)} />)}</List> : <p className="mkr__none">No symbol matches “{q.trim()}”.</p>}
            </div>
          </>
        )}
      </div>
    </Dialog>
  )
}
