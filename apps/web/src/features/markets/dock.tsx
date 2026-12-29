/* Under the chart: how much of it is shown and how its prices are spaced; and the place the Pine editor and the strategy
   tester share, whose height is dragged. */
import { useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react'
import { CalendarSearch, ChevronDown, Code, FlaskConical } from 'lucide-react'
import { setSetting, useSetting } from '@/data/settings'
import { Button, Dialog, Icon, Menu, Tip } from '@/ui'
import { day, DAY } from './kept'
import { SPANS, type Dock, type Market } from './market'
import { useRoom } from './room'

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
  const text = (t: number) => { const d = new Date(t); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}` }
  const [at, setAt] = useState(text(m.times[Math.floor(m.times.length / 2)] ?? Date.now()))
  const [y, mo, d] = at.split('-').map(Number)
  const time = y && mo && d ? new Date(y, mo - 1, d).getTime() : NaN
  const early = time < first - DAY
  const go = () => { if (!Number.isNaN(time) && !early) { m.setSpan(null); m.chart.current?.goTo(Math.max(first, time)); onClose() } }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Go to a date" actions={<><Button onClick={onClose}>Cancel</Button>{early ? <Button variant="primary" onClick={() => { onClose(); onHistory() }}>Open History</Button> : <Button variant="primary" disabled={Number.isNaN(time)} onClick={go}>Go</Button>}</>}>
      <form className="mkr__form" onSubmit={(e) => { e.preventDefault(); go() }}>
        <label className="d-field">
          <span className="d-field__label">Date</span>
          <input className="d-input" type="date" autoFocus max={text(Date.now())} value={at} onChange={(e) => setAt(e.target.value)} />
          <span className="d-field__help">{early ? `The chart begins on ${day(first)}. Download more in History, then show what is kept.` : `The chart begins on ${day(first)}.`}</span>
        </label>
      </form>
    </Dialog>
  )
}

const LEAST = 9, MOST = 48, USUAL = 20

/** Holds the editor and the tester. Both stay: the one behind keeps running. */
export function DockPlace({ open, children }: { open: boolean; children: ReactNode }) {
  const kept = useSetting<number>('ui.height.markets', USUAL)
  const height = Math.min(MOST, Math.max(LEAST, Number(kept) || USUAL))
  const edge = useRef<HTMLDivElement>(null)
  const put = (rem: number) => edge.current?.closest<HTMLElement>('.mkr__body')?.style.setProperty('--mkr-dock', `${rem}rem`)
  useLayoutEffect(() => { put(height) }, [height])
  const keep = (rem: number) => { const to = Math.round(Math.min(MOST, Math.max(LEAST, rem)) * 4) / 4; put(to); setSetting('ui.height.markets', to === USUAL ? undefined : to) }
  const grab = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return
    e.preventDefault()
    const el = e.currentTarget, from = e.clientY, rem = parseFloat(getComputedStyle(el.ownerDocument.documentElement).fontSize) || 16
    // As high as it is now: a low window may give it less than was asked for.
    const was = (el.parentElement?.clientHeight ?? 0) / rem || height
    let now = was
    el.setPointerCapture(e.pointerId)
    el.setAttribute('data-held', '')
    const move = (ev: globalThis.PointerEvent) => { now = Math.min(MOST, Math.max(LEAST, was - (ev.clientY - from) / rem)); put(now) }
    const end = () => { el.removeEventListener('pointermove', move); el.removeEventListener('lostpointercapture', end); el.removeAttribute('data-held'); if (now !== was) keep(now) }
    el.addEventListener('pointermove', move)
    el.addEventListener('lostpointercapture', end)
  }
  const press = (e: KeyboardEvent) => {
    const to = ({ ArrowUp: height + 1, ArrowDown: height - 1, Home: MOST, End: LEAST } as Record<string, number>)[e.key]
    if (to !== undefined) { e.preventDefault(); keep(to) }
  }
  return (
    <div className="mkr__dock" hidden={!open}>
      <div ref={edge} className="mkr__edge" role="separator" aria-orientation="horizontal" aria-label="Height of what is under the chart" tabIndex={0} aria-valuenow={Math.round(height)} aria-valuemin={LEAST} aria-valuemax={MOST} onPointerDown={grab} onKeyDown={press} onDoubleClick={() => keep(USUAL)} />
      {children}
    </div>
  )
}
