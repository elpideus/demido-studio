/* Adding symbols to compare with this one (M30): their lines rebased where the chart starts, in percent. Any symbol there is. */
import { useState } from 'react'
import { X } from 'lucide-react'
import { Button, Dialog, Icon } from '@/ui'
import { isSend } from '@/ui/keys'
import { List, Row } from '@/ui/list'
import { COMPARE_COLOURS } from './colours'
import { Filters, FoundNotes, useFound, type Only } from './find'
import { KIND, longOf, type Symbol } from './kept'
import type { Market } from './market'

export function CompareDialog({ m, onClose, onStocks }: { m: Market; onClose: () => void; onStocks: () => void }) {
  const [q, setQ] = useState('')
  const [only, setOnly] = useState<Only>({ kind: null, exchange: null })
  const { compare, symbol, interval } = m
  const found = useFound(m, q, only)
  const hits = found.hits.filter((s) => s.id !== symbol && !compare.includes(s.id))
  const fits = (s: Symbol) => s.intervals.includes(interval)
  const add = (s: Symbol) => { m.remember(s); m.setCompare([...compare, s.id]); setQ('') }
  const full = compare.length >= COMPARE_COLOURS.length, best = hits.find(fits)
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={`Compare with ${symbol}`} text="Each line starts at 0% at the first candle shown, so the price axis says how far each one moved." actions={<Button onClick={onClose}>Done</Button>}>
      <div className="mkc">
        {compare.length > 0 && (
          <ul className="mkc__on">
            {compare.map((id, k) => <li key={id}><span className="mk__dot" style={{ background: COMPARE_COLOURS[k % COMPARE_COLOURS.length] }} />{id}<Button size="sm" variant="ghost" iconOnly aria-label={`Stop comparing ${id}`} onClick={() => m.setCompare(compare.filter((x) => x !== id))}><Icon icon={X} size="sm" /></Button></li>)}
          </ul>
        )}
        {full ? <p className="mkr__said">Five at most: as many as can be told apart.</p> : (
          <>
            <input className="d-input" type="search" autoFocus placeholder="Find a symbol to compare" aria-label="Find a symbol to compare" value={q} onChange={(e) => setQ(e.target.value)}
              onKeyDown={(e) => { if (isSend(e) && best) { e.preventDefault(); add(best) } else if (e.key === 'Escape' && q) { e.preventDefault(); e.stopPropagation(); setQ('') } }} />
            <Filters m={m} only={only} exchanges={found.exchanges} onOnly={setOnly} />
            <div className="mkc__hits">
              <List label="Symbols to compare">{hits.map((s) => <Row key={s.id} opens={false} name={s.id} quiet={!fits(s)} title={s.id} sub={fits(s) ? s.name : `${s.name}. It has no candles of ${longOf(interval)}.`} end={KIND[s.kind] ?? s.kind} onSelect={() => fits(s) && add(s)} />)}</List>
              <FoundNotes m={m} found={{ ...found, hits }} text={q} onStocks={onStocks} />
            </div>
          </>
        )}
      </div>
    </Dialog>
  )
}
