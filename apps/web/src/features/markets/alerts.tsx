/* Price alerts (M29), checked by the core whether this window is open or not: the list in the panel, and the dialog that
   sets or changes one, as TradingView's does for a price. */
import { useState } from 'react'
import { Bell, BellOff, ChartCandlestick, Pencil, Trash2 } from 'lucide-react'
import { coreSend } from '@/data/core'
import { toast } from '@/data/toasts'
import { Button, Dialog, Empty, Icon, Segmented, Select, type MenuEntry } from '@/ui'
import { shortTime } from '@/ui/format'
import { List, Row } from '@/ui/list'
import { fmt, type Alert } from './kept'
import type { Market } from './market'
import type { AlertAsk } from './watch'

const WAY: Record<Alert['direction'], string> = { cross: 'Crossing', up: 'Crossing up', down: 'Crossing down' }
const stateOf = (a: Alert) => (a.state === 'on' ? (a.fired ? `rang ${a.fired} ${a.fired === 1 ? 'time' : 'times'}` : a.every_time ? 'every time' : 'once') : a.state === 'fired' ? `rang${a.fired_at ? ` ${shortTime(a.fired_at)}` : ''}` : 'off')

export function Alerts({ m, onChange }: { m: Market; onChange: (a: Alert) => void }) {
  if (!m.alerts.length) return <Empty compact icon={Bell} title="No alerts" text="Demido can tell you when a price is reached. Press + here, or beside the prices on the chart." />
  return (
    <>
      <List label="Alerts">
        {m.alerts.map((a) => {
          const on = a.state === 'on', words = `${WAY[a.direction]} ${fmt(a.price)}`
          const items: MenuEntry[] = [
            { label: 'Change…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => onChange(a) },
            { label: 'Open the chart', lead: <Icon icon={ChartCandlestick} size="sm" />, onSelect: () => m.setSymbol(a.symbol) },
            on ? { label: 'Turn off', lead: <Icon icon={BellOff} size="sm" />, onSelect: () => void m.changeAlert(a.id, { state: 'off' }) } : { label: a.state === 'fired' ? 'Turn on again' : 'Turn on', lead: <Icon icon={Bell} size="sm" />, onSelect: () => void m.changeAlert(a.id, { state: 'on' }) },
            { kind: 'sep' },
            { label: 'Remove', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => void m.removeAlert(a) },
          ]
          return <Row key={a.id} opens={false} quiet={!on} menu={items} menuLabel={`More for the alert on ${a.symbol}`} name={`${a.symbol} ${words}`} lead={<Icon icon={on ? Bell : BellOff} size="sm" label={on ? 'On' : 'Off'} />} title={a.symbol} end={fmt(a.price)} sub={a.message || WAY[a.direction]} badge={<span className="mkr__state">{stateOf(a)}</span>} onSelect={() => m.setSymbol(a.symbol)} />
        })}
      </List>
      <p className="mkr__said">Checked while Demido runs, also with this window closed: crypto each minute, stocks every 5 minutes, currencies each hour.</p>
    </>
  )
}

export function AlertDialog({ ask: { symbol, price, alert }, onClose, onDone }: { ask: AlertAsk; onClose: () => void; onDone: () => void }) {
  const [level, setLevel] = useState(String(alert?.price ?? Number(price.toPrecision(6))))
  const [direction, setDirection] = useState<Alert['direction']>(alert?.direction ?? 'cross')
  const [every, setEvery] = useState(alert?.every_time ?? false)
  const [message, setMessage] = useState(alert?.message ?? '')
  const [busy, setBusy] = useState(false)
  const value = Number(level.replace(',', '.'))
  const ok = level.trim() !== '' && Number.isFinite(value) && value > 0
  const save = async () => {
    if (!ok || busy) return
    setBusy(true)
    const how = { price: value, direction, every_time: every, message }
    try {
      await (alert ? coreSend<Alert>('PATCH', `/markets/alerts/${alert.id}`, { ...how, state: 'on' }) : coreSend<Alert>('POST', '/markets/alerts', { symbol, ...how }))
      onDone()
      toast(`${alert ? 'Changed' : 'Set'}: ${symbol} ${WAY[direction].toLowerCase()} ${fmt(value)}.`, undefined, 'task-done')
      onClose()
    } catch (e) { toast(`The alert was not set. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(false)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={alert ? `Alert on ${symbol}` : `New alert on ${symbol}`}
      text="Demido checks it while it runs, also with this window closed, and tells you here and on the desktop. Nothing is traded."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !ok} onClick={() => void save()}>{alert ? 'Save' : 'Set the alert'}</Button></>}>
      <form className="mkr__form" onSubmit={(e) => { e.preventDefault(); void save() }}>
        <div className="mkr__pair">
          <div className="d-field"><span className="d-field__label">When the price is</span><Select label="When the price is" value={direction} onChange={setDirection} options={(['cross', 'up', 'down'] as const).map((d) => ({ value: d, label: WAY[d] }))} /></div>
          <label className="d-field"><span className="d-field__label">Price</span><input className="d-input d-input--mono" inputMode="decimal" autoFocus value={level} onChange={(e) => setLevel(e.target.value)} aria-invalid={!ok} /></label>
        </div>
        <div className="d-field"><span className="d-field__label">Tell me</span><Segmented small label="Tell me" value={every ? 'every' : 'once'} onChange={(v) => setEvery(v === 'every')} options={[{ value: 'once', label: 'Only once' }, { value: 'every', label: 'Every time' }]} /></div>
        <label className="d-field">
          <span className="d-field__label">Message</span>
          <input className="d-input" placeholder={`${symbol} ${WAY[direction].toLowerCase()} ${ok ? fmt(value) : '…'}`} value={message} maxLength={300} onChange={(e) => setMessage(e.target.value)} />
          <span className="d-field__help">Said with the price when it rings.</span>
        </label>
        <button type="submit" hidden />
      </form>
    </Dialog>
  )
}
