/* Under the chart: how much of it is shown and how its prices are spaced; and the place the Pine editor and the strategy
   tester share, whose height is dragged. */
import { useId, useState, type ReactNode } from 'react'
import { CalendarSearch, ChevronDown, Code, FlaskConical } from 'lucide-react'
import { Button, Dialog, Icon, Menu, Tip } from '@/ui'
import { DateField } from '@/ui/date'
import { Edge, useRoom } from '@/ui/room'
import { day, DAY } from './kept'
import { SPANS, type Dock, type Market } from './market'

export function Foot({ m, follows, onHistory }: { m: Market; follows: boolean; onHistory: () => void }) {
  const [bar, { w }] = useRoom<HTMLDivElement>()
  const [going, setGoing] = useState(false)
  const row = w >= 62, words = w >= 40
  // Not while others are on their way: a button that goes grey loses the keyboard.
  const none = Boolean(m.data) && !m.candles.length
  const tab = (id: Exclude<Dock, null>, label: string, short: string, icon: typeof Code, dot?: boolean) => (
    <Button size="sm" variant="ghost" pressed={m.dock === id} aria-expanded={m.dock === id} aria-label={label} onClick={() => m.setDock(m.dock === id ? null : id)}><Icon icon={icon} size="sm" />{words ? label : short}{dot && <span className="mkr__dot" title="A strategy is on the chart" />}</Button>
  )
  return (
    <div ref={bar} className="mkr__foot" role="toolbar" aria-label="How much is shown">
      {row ? SPANS.map((s) => <button key={s.id} type="button" className="mkr__span" aria-pressed={m.span?.id === s.id} disabled={none} onClick={() => m.showSpan(s.id)}>{s.label}</button>)
        : <Menu side="top" items={[{ kind: 'label', label: 'Show the last' }, ...SPANS.map((s) => ({ label: s.label, checked: m.span?.id === s.id, onSelect: () => m.showSpan(s.id) }))]} trigger={<Button size="sm" variant="ghost" disabled={none} aria-label="How far back">{SPANS.find((s) => s.id === m.span?.id)?.label ?? 'Show'}<Icon icon={ChevronDown} size="sm" /></Button>} />}
      <Tip label="Go to a date"><Button size="sm" variant="ghost" iconOnly disabled={none} aria-label="Go to a date" onClick={() => setGoing(true)}><Icon icon={CalendarSearch} size="sm" /></Button></Tip>
      <Tip label="Equal steps on the price axis are equal percents"><button type="button" className="mkr__span" aria-pressed={m.log} onClick={() => m.setLog(!m.log)}>Log</button></Tip>
      <Tip label={follows ? 'The price axis follows the candles. Drag it to set your own.' : 'Have the price axis follow the candles again'}><button type="button" className="mkr__span" aria-pressed={follows} disabled={none} onClick={() => m.chart.current?.follow()}>Auto</button></Tip>
      <span className="mkr__gap" />
      {tab('pine', 'Pine editor', 'Pine', Code)}
      {tab('tester', 'Strategy tester', 'Tester', FlaskConical, Boolean(m.test))}
      {going && <GoTo m={m} onClose={() => setGoing(false)} onHistory={onHistory} />}
    </div>
  )
}

function GoTo({ m, onClose, onHistory }: { m: Market; onClose: () => void; onHistory: () => void }) {
  const first = m.times[0] ?? 0
  const [at, setAt] = useState<number | null>(new Date(m.times[Math.floor(m.times.length / 2)] ?? Date.now()).setHours(0, 0, 0, 0))
  const early = at !== null && at < first - DAY
  const id = useId()
  const go = () => { if (at !== null && !early) { m.setSpan(null); m.chart.current?.goTo(Math.max(first, at)); onClose() } }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Go to a date" actions={<><Button onClick={onClose}>Cancel</Button>{early ? <Button variant="primary" onClick={() => { onClose(); onHistory() }}>Open History</Button> : <Button variant="primary" disabled={at === null} onClick={go}>Go</Button>}</>}>
      <form onSubmit={(e) => { e.preventDefault(); go() }}>
        <div className="d-field">
          <label className="d-field__label" htmlFor={id}>Date</label>
          <DateField id={id} autoFocus max={Date.now()} at={at} onChange={setAt} />
          <span className="d-field__help">{early ? `The chart begins on ${day(first)}. Download more in History, then show what is kept.` : `The chart begins on ${day(first)}.`}</span>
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
