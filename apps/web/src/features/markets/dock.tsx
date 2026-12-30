/* Under the chart: how much of it is shown and how its prices are spaced; and the place the Pine editor and the strategy
   tester share, whose height is dragged. */
import { useId, useState, type ReactNode } from 'react'
import { CalendarSearch, ChevronDown, Code, FlaskConical } from 'lucide-react'
import { Button, Dialog, Glyph, Icon, Menu, Tip } from '@/ui'
import { DateField } from '@/ui/date'
import { Edge, useRoom } from '@/ui/room'
import { day, longOf } from './kept'
import { SPANS, type Dock, type Market } from './market'

export function Foot({ m, follows, onDate }: { m: Market; follows: boolean; onDate: () => void }) {
  const [bar, { w }] = useRoom<HTMLDivElement>()
  const row = w >= 64, words = w >= 42
  const comparing = m.compare.length > 0
  // Not while others are on their way: a button that goes grey loses the keyboard.
  const none = Boolean(m.data) && !m.candles.length
  const tab = (id: Exclude<Dock, null>, label: string, short: string, icon: typeof Code, dot?: boolean) => (
    <Button size="sm" variant="ghost" pressed={m.dock === id} aria-expanded={m.dock === id} aria-label={label} onClick={() => m.setDock(m.dock === id ? null : id)}><Icon icon={icon} size="sm" />{words ? label : short}{dot && <span className="mkr__dot" title="A strategy is on the chart" />}</Button>
  )
  return (
    <div ref={bar} className="mkr__foot" role="toolbar" aria-label="How much is shown">
      {row ? SPANS.map((s) => <button key={s.id} type="button" className="mkr__span" aria-pressed={m.span?.id === s.id} disabled={none} onClick={() => m.showSpan(s.id)}>{s.label}</button>)
        : <Menu side="top" items={[{ kind: 'label', label: 'Show the last' }, ...SPANS.map((s) => ({ label: s.label, checked: m.span?.id === s.id, onSelect: () => m.showSpan(s.id) }))]} trigger={<Button size="sm" variant="ghost" disabled={none} aria-label="How far back">{SPANS.find((s) => s.id === m.span?.id)?.label ?? 'Show'}<Icon icon={ChevronDown} size="sm" /></Button>} />}
      <Tip label={<>Go to a date <kbd className="d-kbd">Alt+G</kbd></>}><Button size="sm" variant="ghost" iconOnly disabled={none} aria-label="Go to a date" onClick={onDate}><Icon icon={CalendarSearch} size="sm" /></Button></Tip>
      <Tip label={comparing ? 'While symbols are compared, the axis is in percent' : 'How far it moved since the first candle shown, in percent'}><button type="button" className="mkr__span" aria-label="Percent" aria-pressed={comparing || m.scale === 'percent'} disabled={none || comparing} onClick={() => m.setScale(m.scale === 'percent' ? 'normal' : 'percent')}>%</button></Tip>
      <Tip label="Equal steps on the price axis are equal percents"><button type="button" className="mkr__span" aria-pressed={m.scale === 'log'} disabled={none} onClick={() => m.setScale(m.scale === 'log' ? 'normal' : 'log')}>Log</button></Tip>
      <Tip label={follows ? 'The price axis follows the candles. Drag it to set your own.' : 'Have the price axis follow the candles again'}><button type="button" className="mkr__span" aria-pressed={follows} disabled={none} onClick={() => m.chart.current?.follow()}>Auto</button></Tip>
      <span className="mkr__gap" />
      {tab('pine', 'Pine editor', 'Pine', Code)}
      {tab('tester', 'Strategy tester', 'Tester', FlaskConical, Boolean(m.test))}
    </div>
  )
}

/** Goes to a date: what came before the chart's first candle is read as far as it takes. */
export function GoTo({ m, onClose }: { m: Market; onClose: () => void }) {
  const first = m.times[0] ?? 0, { past } = m.series
  const [at, setAt] = useState<number | null>(new Date(m.times[Math.floor(m.times.length / 2)] ?? Date.now()).setHours(0, 0, 0, 0))
  const [busy, setBusy] = useState(false)
  const [where, setWhere] = useState<'first' | 'far' | 'failed' | null>(null)
  const id = useId()
  const go = async () => {
    if (at === null || busy) return
    setBusy(true); setWhere(null)
    const got = await m.goTo(at)
    setBusy(false)
    if (got === 'there') onClose()
    else setWhere(got)
  }
  const refused = where === 'far' ? `That is very far back for candles of ${longOf(m.interval)}. Choose a longer timeframe first.` : where === 'failed' ? 'What came before could not be read. Try again in a moment.' : where === 'first' ? past.note ?? `There is nothing so early. The first candle there is: ${day(first)}.` : null
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Go to a date" actions={<><Button onClick={onClose}>{refused ? 'Close' : 'Cancel'}</Button><Button variant="primary" disabled={at === null || busy} onClick={() => void go()}>{busy && <Glyph name="task-running" busy />}{busy ? 'Reading…' : 'Go'}</Button></>}>
      <form onSubmit={(e) => { e.preventDefault(); void go() }}>
        <div className="d-field">
          <label className="d-field__label" htmlFor={id}>Date</label>
          <DateField id={id} autoFocus time={m.interval < 1440} max={Date.now()} at={at} onChange={(t) => { setAt(t); setWhere(null) }} />
          <span className="d-field__help" role={refused ? 'alert' : undefined}>{refused ?? (past.first ? `The first candle there is: ${day(first)}.` : `Read so far: from ${day(first)}. What came before is read when you go there.`)}</span>
        </div>
      </form>
    </Dialog>
  )
}

/** Holds the editor and the tester. Both stay: the one behind keeps running. */
export function DockPlace({ open, children }: { open: boolean; children: ReactNode }) {
  return (
    <div className="mkr__dock" hidden={!open}>
      <Edge side="top" saved="ui.height.markets" sets="--mkr-dock" on=".mkr__body" least={9} most={48} usual={20} label="Height of what is under the chart" />
      {children}
    </div>
  )
}
