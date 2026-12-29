/* What Markets keeps beside the chart (DECISIONS M24, M29, M30; research note 63): the history downloaded to this
   computer and written out as CSV, price alerts checked by the core, saved layouts, and other symbols compared
   with this one. Each is the core's; this file is how the window shows and changes it. */
import { useState } from 'react'
import { Bell, BellOff, ChartCandlestick, Copy, Download, FolderOpen, History as HistoryIcon, LayoutGrid, Pencil, Plus, RefreshCw, Save, Trash2, X } from 'lucide-react'
import { coreSend } from '@/data/core'
import { toast } from '@/data/toasts'
import { Brief, Button, ContextMenu, Dialog, Empty, Facts, Glyph, Icon, Menu, Segmented, Signal, Switch, Tip, type MenuEntry } from '@/ui'
import { isSend } from '@/ui/keys'
import { fmt } from './chart'

export interface Symbol { id: string; name: string; kind: string; from: string; intervals: number[] }
export interface History { symbol: string; interval: number; source: string; count: number; first: number | null; last: number | null; updated_at: number; asked: number; stopped_at_limit: boolean; missing: number; whole_from: number | null }
export interface Alert { id: string; symbol: string; price: number; direction: 'up' | 'down' | 'cross'; every_time: boolean; message: string; state: 'on' | 'fired' | 'off'; last_price: number | null; checked_at: number | null; fired_at: number | null; fired: number; created_at: number }
export interface Layout { id: string; name: string; layout: unknown; updated_at: number }

export const LABEL: Record<number, string> = { 1: '1m', 5: '5m', 15: '15m', 30: '30m', 60: '1h', 240: '4h', 1440: '1D', 10080: '1W' }
export const LONG: Record<number, string> = { 1: '1 minute', 5: '5 minutes', 15: '15 minutes', 30: '30 minutes', 60: '1 hour', 240: '4 hours', 1440: '1 day', 10080: '1 week' }
const DAY = 86_400_000
const day = (t: number | null) => (t == null ? '–' : new Date(t).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' }))
const ago = (t: number) => {
  const m = Math.round((Date.now() - t) / 60_000)
  return m < 1 ? 'just now' : m < 60 ? `${m} min ago` : m < 48 * 60 ? `${Math.round(m / 60)} h ago` : `${Math.round(m / 1440)} days ago`
}
const csvHref = (symbol: string, interval: number) => `/api/v1/markets/history/csv?symbol=${encodeURIComponent(symbol)}&interval=${interval}`

type Range = '1y' | '3y' | '5y' | 'all'
const RANGE: Record<Range, number | null> = { '1y': 365, '3y': 3 * 365, '5y': 5 * 365, all: null }

/** Downloading a symbol's history (M24): from Coinbase for crypto, the ECB for currencies, Tiingo for stocks. */
export function HistoryDialog({ symbol, sym, interval, histories, onClose, onChanged, onShow }: {
  symbol: string
  sym: Symbol | undefined
  interval: number
  histories: History[]
  onClose: () => void
  onChanged: () => void
  /** Shows a kept history on the chart. */
  onShow: (symbol: string, interval: number) => void
}) {
  const [range, setRange] = useState<Range>('1y')
  const intervals = sym?.intervals ?? [1440]
  const [every, setEvery] = useState(intervals.includes(interval) ? interval : intervals.includes(1440) ? 1440 : intervals[0])
  const [busy, setBusy] = useState(false)
  const [last, setLast] = useState<History | null>(null)
  const kept = histories.find((h) => h.symbol === symbol && h.interval === every)
  const kind = sym?.kind ?? 'crypto'
  const source = kind === 'crypto' ? 'Coinbase' : kind === 'currency' ? 'the European Central Bank' : 'Tiingo'
  const days = RANGE[range]
  // Coinbase gives 300 candles a request, and Demido asks 120 at most at a time, four a second (M24).
  const size = { 1: 1, 5: 5, 15: 15, 30: 15, 60: 60, 240: 60, 1440: 1440, 10080: 1440 }[every] ?? every
  const pages = kind === 'crypto' ? Math.ceil(((days ?? 365 * 12) * 1440) / size / 300) : 1
  const download = async (since: number | null | undefined) => {
    setBusy(true)
    try {
      const h = await coreSend<History>('POST', '/markets/history', { symbol, interval: every, since: since ?? undefined })
      setLast(h)
      onChanged()
      toast(`Kept ${h.count.toLocaleString()} candles of ${h.symbol}, ${LONG[h.interval] ?? `${h.interval} minutes`}: ${day(h.first)} to ${day(h.last)}.`, undefined, 'task-done')
    } catch (e) { toast(`Not downloaded. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(false)
  }
  const forget = async (h: History) => {
    try { await coreSend('DELETE', `/markets/history?symbol=${encodeURIComponent(h.symbol)}&interval=${h.interval}`); onChanged(); toast(`Forgot the history of ${h.symbol}, ${LABEL[h.interval] ?? h.interval}.`) } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={`History of ${symbol}`}
      text={<>Years of candles, kept on this computer, to test strategies over and to see on the chart. From {source}, asking only for what is not kept yet.</>}
      actions={<Button onClick={onClose}>Close</Button>}>
      <div className="mkh">
        <div className="mkh__ask">
          <label className="d-field">
            <span className="d-field__label">Timeframe</span>
            <select className="d-input" value={every} onChange={(e) => setEvery(Number(e.target.value))}>
              {intervals.map((i) => <option key={i} value={i}>{LONG[i] ?? `${i} minutes`}</option>)}
            </select>
          </label>
          <div className="d-field">
            <span className="d-field__label">From</span>
            <Segmented small label="How far back" value={range} onChange={setRange} options={[{ value: '1y', label: '1 year' }, { value: '3y', label: '3 years' }, { value: '5y', label: '5 years' }, { value: 'all', label: 'All' }]} />
          </div>
          <Button variant="primary" disabled={busy} onClick={() => void download(days == null ? null : Date.now() - days * DAY)}>
            <Icon icon={busy ? RefreshCw : Download} size="sm" />{busy ? 'Downloading…' : kept ? 'Download more' : 'Download'}
          </Button>
        </div>
        <p className="d-type-caption d-text-tertiary">
          {kind === 'crypto' && <>About {pages.toLocaleString()} {pages === 1 ? 'request' : 'requests'} to Coinbase{pages > 120 ? ': it stops after 120, and the next download goes on from there' : ''}. No account and no key.</>}
          {kind === 'currency' && <>One request to the European Central Bank’s daily rates (through Frankfurter), from 1999 on. Only daily candles.</>}
          {kind === 'stock' && <>Tiingo’s daily prices, with your token, adjusted for splits and dividends, from {every >= 1440 ? 'the first day it has' : 'its newest couple of thousand intraday candles only'}. One request of your 50 an hour.</>}
        </p>
        {last?.stopped_at_limit && <Signal level="note">Stopped after {last.asked} requests, as Demido does each time. Download again to go further back: it asks only for what is missing.</Signal>}
        {busy && <p className="d-type-caption"><Glyph name="task-running" busy /> Asking {source}… a long history can take half a minute.</p>}

        {kept ? (
          <section className="mkh__this" aria-label="Kept for this timeframe">
            <Facts rows={[
              ['Candles', kept.count.toLocaleString()],
              ['From', `${day(kept.first)} to ${day(kept.last)}`],
              ['Source', kept.source],
              ['Updated', ago(kept.updated_at)],
            ]} />
            {kept.missing > 0 && <Signal level="note">Some candles before {day(kept.whole_from)} are not loaded, so the chart and backtests start there. Get the newest to fill them in, where {source} still has them.</Signal>}
            <div className="mkh__acts">
              <Button size="sm" onClick={() => { onShow(symbol, every); onClose() }}><Icon icon={ChartCandlestick} size="sm" />Show on the chart</Button>
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => void download(kept.first)}><Icon icon={RefreshCw} size="sm" />Get the newest</Button>
              <a className="d-button d-button--sm d-button--ghost" href={csvHref(symbol, every)} download><Icon icon={Download} size="sm" />Download CSV</a>
              <Button size="sm" variant="ghost" onClick={() => void forget(kept)}><Icon icon={Trash2} size="sm" />Forget</Button>
            </div>
          </section>
        ) : <Empty compact icon={HistoryIcon} title={`Nothing kept of ${symbol}, ${LONG[every] ?? every}`} text="The chart shows the feed’s newest candles until a history is downloaded." />}

        {histories.length > 0 && (
          <section aria-label="Kept on this computer">
            <h3 className="d-type-headline mkh__head">Kept on this computer</h3>
            <table className="app-table mkh__table">
              <thead><tr><th>Symbol</th><th>Timeframe</th><th data-num>Candles</th><th>From</th><th>Source</th><th /></tr></thead>
              <tbody>
                {histories.map((h) => (
                  <tr key={`${h.symbol}@${h.interval}`}>
                    <td className="d-mono">{h.symbol}</td>
                    <td>{LABEL[h.interval] ?? h.interval}</td>
                    <td data-num className="d-mono">{h.count.toLocaleString()}</td>
                    <td>{day(h.first)} – {day(h.last)}</td>
                    <td>{h.source}</td>
                    <td className="mkh__row-acts">
                      <Tip label="Show on the chart"><Button size="sm" variant="ghost" iconOnly aria-label={`Show ${h.symbol} on the chart`} onClick={() => { onShow(h.symbol, h.interval); onClose() }}><Icon icon={ChartCandlestick} size="sm" /></Button></Tip>
                      <Tip label="Download CSV"><a className="d-button d-button--sm d-button--ghost d-button--icon" aria-label={`Download ${h.symbol} as CSV`} href={csvHref(h.symbol, h.interval)} download><Icon icon={Download} size="sm" /></a></Tip>
                      <Tip label="Forget it"><Button size="sm" variant="ghost" iconOnly aria-label={`Forget ${h.symbol}`} onClick={() => void forget(h)}><Icon icon={Trash2} size="sm" /></Button></Tip>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </section>
        )}
        <Brief className="d-type-caption d-text-tertiary" text="A CSV file has a row a candle: time (ISO 8601, UTC), open, high, low, close, volume. It opens in a spreadsheet, and TradingView, Python and R read it." />
      </div>
    </Dialog>
  )
}

const WAY: Record<Alert['direction'], string> = { cross: 'Crossing', up: 'Crossing up', down: 'Crossing down' }

/** Setting or changing an alert (M29), as TradingView's alert dialog does for a price. */
export function AlertDialog({ symbol, price, alert, onClose, onDone }: { symbol: string; price: number; alert?: Alert; onClose: () => void; onDone: (a: Alert) => void }) {
  const [level, setLevel] = useState(String(alert?.price ?? Number(price.toPrecision(6))))
  const [direction, setDirection] = useState<Alert['direction']>(alert?.direction ?? 'cross')
  const [every, setEvery] = useState(alert?.every_time ?? false)
  const [message, setMessage] = useState(alert?.message ?? '')
  const [busy, setBusy] = useState(false)
  const value = Number(level.replace(',', '.'))
  const ok = Number.isFinite(value) && value > 0
  const save = async () => {
    if (!ok) return
    setBusy(true)
    try {
      const a = alert
        ? await coreSend<Alert>('PATCH', `/markets/alerts/${alert.id}`, { price: value, direction, every_time: every, message, state: 'on' })
        : await coreSend<Alert>('POST', '/markets/alerts', { symbol, price: value, direction, every_time: every, message })
      onDone(a)
      toast(`${alert ? 'Changed' : 'Set'}: ${symbol} ${WAY[direction].toLowerCase()} ${fmt(value)}.`, undefined, 'task-done')
      onClose()
    } catch (e) { toast(`Not set. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(false)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={alert ? `Alert on ${symbol}` : `New alert on ${symbol}`}
      text="Demido checks it while it runs, whether this window is open or not, and tells you here and on the desktop. Nothing is traded."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !ok} onClick={() => void save()}>{alert ? 'Save' : 'Set the alert'}</Button></>}>
      <form className="app-stack mka__form" onSubmit={(e) => { e.preventDefault(); void save() }}>
        <div className="mka__pair">
          <label className="d-field">
            <span className="d-field__label">When the price is</span>
            <select className="d-input" value={direction} onChange={(e) => setDirection(e.target.value as Alert['direction'])}>
              <option value="cross">Crossing</option><option value="up">Crossing up</option><option value="down">Crossing down</option>
            </select>
          </label>
          <label className="d-field">
            <span className="d-field__label">Price</span>
            <input className="d-input d-input--mono" inputMode="decimal" autoFocus value={level} onChange={(e) => setLevel(e.target.value)} aria-invalid={!ok} />
          </label>
        </div>
        <div className="d-field">
          <span className="d-field__label">Tell me</span>
          <Segmented small label="How often" value={every ? 'every' : 'once'} onChange={(v) => setEvery(v === 'every')} options={[{ value: 'once', label: 'Only once' }, { value: 'every', label: 'Every time' }]} />
        </div>
        <label className="d-field">
          <span className="d-field__label">Message</span>
          <input className="d-input" placeholder={`${symbol} ${WAY[direction].toLowerCase()} ${ok ? fmt(value) : '…'}`} value={message} maxLength={300} onChange={(e) => setMessage(e.target.value)} />
          <span className="d-field__help">Said with the price when it fires.</span>
        </label>
      </form>
    </Dialog>
  )
}

/** The alerts, in the side column: on and off, changed, removed, and the chart each is on. */
export function AlertsList({ alerts, symbol, price, onOpen, onChanged }: { alerts: Alert[]; symbol: string; price: number | null; onOpen: (symbol: string) => void; onChanged: () => void }) {
  const [editing, setEditing] = useState<Alert | 'new' | null>(null)
  const turn = async (a: Alert, on: boolean) => {
    try { await coreSend('PATCH', `/markets/alerts/${a.id}`, { state: on ? 'on' : 'off' }); onChanged() } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
  }
  const remove = async (a: Alert) => {
    try { await coreSend('DELETE', `/markets/alerts/${a.id}`); onChanged(); toast(`Removed the alert on ${a.symbol} at ${fmt(a.price)}.`) } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
  }
  const state = (a: Alert) => (a.state === 'on' ? (a.fired ? `On · fired ${a.fired} ${a.fired === 1 ? 'time' : 'times'}` : 'On') : a.state === 'fired' ? `Fired ${a.fired_at ? ago(a.fired_at) : ''}` : 'Off')
  return (
    <div className="mka">
      <div className="mka__head">
        <Button size="sm" disabled={price == null} onClick={() => setEditing('new')}><Icon icon={Plus} size="sm" />Alert on {symbol}</Button>
      </div>
      {alerts.length === 0 ? <Empty compact icon={Bell} title="No alerts" text="Set one here, or with the + at the price axis when the pointer is over the chart." /> : (
        <ul className="d-list mka__list">
          {alerts.map((a) => (
            <li key={a.id} className="mka__item" data-state={a.state}>
              <ContextMenu items={[
                { label: 'Change…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => setEditing(a) },
                { label: 'Open the chart', lead: <Icon icon={ChartCandlestick} size="sm" />, onSelect: () => onOpen(a.symbol) },
                { kind: 'sep' },
                { label: 'Remove', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => void remove(a) },
              ]}>
                <button type="button" className="d-row mka__row" onClick={() => onOpen(a.symbol)}>
                  <span className="d-row__text">
                    <span className="d-row__title"><span className="d-mono">{a.symbol}</span> {WAY[a.direction].toLowerCase()} <span className="d-mono">{fmt(a.price)}</span></span>
                    <span className="d-row__sub">{a.message || (a.every_time ? 'Every time' : 'Only once')} · {state(a)}</span>
                  </span>
                </button>
              </ContextMenu>
              <span className="mka__acts">
                <Switch label={a.state === 'on' ? `Turn off the alert on ${a.symbol}` : `Turn on the alert on ${a.symbol}`} checked={a.state === 'on'} onChange={(on) => void turn(a, on)} />
                <Menu align="end" trigger={<Button size="sm" variant="ghost" iconOnly aria-label={`More for the alert on ${a.symbol}`}><Icon icon={a.state === 'on' ? Bell : BellOff} size="sm" /></Button>} items={[
                  { label: 'Change…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => setEditing(a) },
                  { label: 'Open the chart', lead: <Icon icon={ChartCandlestick} size="sm" />, onSelect: () => onOpen(a.symbol) },
                  { kind: 'sep' },
                  { label: 'Remove', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => void remove(a) },
                ]} />
              </span>
            </li>
          ))}
        </ul>
      )}
      <Brief className="d-type-caption d-text-tertiary mka__note" text="Checked by Demido while it runs, whether this window is open or not: crypto every minute, stocks every 5 minutes, currencies every hour (the ECB's rates change once a day). A crossing between two checks is caught from the highs and lows in between." />
      {editing && <AlertDialog symbol={editing === 'new' ? symbol : editing.symbol} price={editing === 'new' ? price ?? 0 : editing.price} alert={editing === 'new' ? undefined : editing} onClose={() => setEditing(null)} onDone={onChanged} />}
    </div>
  )
}

/** The saved layouts (M30), in a menu along the top: open one, save, save as, rename, delete. Saved by themselves
    a moment after a change while one is open, as TradingView does. */
export function LayoutMenu({ layouts, current, saving, onOpen, onSave, onRename, onDelete }: {
  layouts: Layout[]
  current: Layout | null
  saving: boolean
  onOpen: (l: Layout) => void
  /** Saves the chart as it is: in place of the open layout, or as a new one with this name. */
  onSave: (name: string | null) => Promise<boolean>
  onRename: (l: Layout, name: string) => Promise<boolean>
  onDelete: (l: Layout) => void
}) {
  const [naming, setNaming] = useState<{ title: string; value: string; done: (name: string) => Promise<boolean> } | null>(null)
  const [deleting, setDeleting] = useState<Layout | null>(null)
  const items: MenuEntry[] = [
    current
      ? { label: 'Save', lead: <Icon icon={Save} size="sm" />, hint: saving ? 'saving…' : 'saved by itself', onSelect: () => void onSave(null) }
      : { label: 'Save layout…', lead: <Icon icon={Save} size="sm" />, onSelect: () => setNaming({ title: 'Save the layout', value: 'My layout', done: (n) => onSave(n) }) },
    ...(current ? [
      { label: 'Save as a copy…', lead: <Icon icon={Copy} size="sm" />, onSelect: () => setNaming({ title: 'Save as a new layout', value: `${current.name} (copy)`, done: (n) => onSave(n) }) },
      { label: 'Rename…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => setNaming({ title: 'Rename the layout', value: current.name, done: (n) => onRename(current, n) }) },
      { label: 'Delete…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setDeleting(current) },
    ] as MenuEntry[] : []),
    ...(layouts.length ? [{ kind: 'sep' }, { kind: 'label', label: 'Open a layout' }, ...layouts.map((l) => ({ label: l.name, lead: <Icon icon={FolderOpen} size="sm" />, checked: l.id === current?.id, hint: ago(l.updated_at), onSelect: () => onOpen(l) }))] as MenuEntry[] : []),
  ]
  return (
    <>
      <Menu align="end" trigger={<Button size="sm" variant="ghost"><Icon icon={LayoutGrid} size="sm" /><span className="mkr__layout">{current?.name ?? 'Layout'}</span></Button>} items={items} />
      {naming && <NameDialog title={naming.title} value={naming.value} onClose={() => setNaming(null)} onDone={naming.done} />}
      {deleting && (
        <Dialog open onOpenChange={(o) => !o && setDeleting(null)} title={`Delete “${deleting.name}”?`} text="The layout is deleted from this computer. The chart stays as it is, and so do your scripts, alerts and histories."
          actions={<><Button onClick={() => setDeleting(null)}>Cancel</Button><Button variant="danger" onClick={() => { onDelete(deleting); setDeleting(null) }}>Delete</Button></>} />
      )}
    </>
  )
}

function NameDialog({ title, value, onClose, onDone }: { title: string; value: string; onClose: () => void; onDone: (name: string) => Promise<boolean> }) {
  const [name, setName] = useState(value)
  const done = async () => { if (name.trim() && (await onDone(name.trim()))) onClose() }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!name.trim()} onClick={() => void done()}>Save</Button></>}>
      <form className="app-stack" style={{ marginBlockStart: 'var(--d-space-12)' }} onSubmit={(e) => { e.preventDefault(); void done() }}>
        <label className="d-field"><span className="d-field__label">Name</span><input className="d-input" autoFocus maxLength={80} value={name} onFocus={(e) => e.currentTarget.select()} onChange={(e) => setName(e.target.value)} /></label>
      </form>
    </Dialog>
  )
}

/** Apart from the built-ins' own colours (orange, blue, teal and gray), so a compared line is never taken for one. */
export const COMPARE_COLOURS = ['var(--mk-purple)', 'oklch(0.7 0.19 350)', 'oklch(0.78 0.15 120)', 'oklch(0.62 0.09 60)', 'var(--d-color-text-secondary)']

/** Adding symbols to compare with this one (M30): their lines rebased where the chart starts, in percent. */
export function ComparePicker({ symbols, symbol, compare, onAdd, onRemove }: { symbols: Symbol[]; symbol: string; compare: string[]; onAdd: (id: string) => void; onRemove: (id: string) => void }) {
  const [q, setQ] = useState('')
  const needle = q.trim().toLowerCase()
  const hits = symbols.filter((s) => s.id !== symbol && !compare.includes(s.id) && (!needle || `${s.id} ${s.name}`.toLowerCase().includes(needle))).slice(0, 8)
  return (
    <div className="mkc">
      {compare.length > 0 && (
        <ul className="mkc__on">
          {compare.map((id, k) => (
            <li key={id}><span className="mk__dot" style={{ background: COMPARE_COLOURS[k % COMPARE_COLOURS.length] }} /><span className="d-mono">{id}</span>
              <button type="button" className="mk__mini" aria-label={`Stop comparing ${id}`} onClick={() => onRemove(id)}><Icon icon={X} size="sm" /></button></li>
          ))}
        </ul>
      )}
      {compare.length < COMPARE_COLOURS.length ? (
        <>
          <input className="d-input" type="search" autoFocus placeholder="Add a symbol to compare" aria-label="Add a symbol to compare" value={q} onChange={(e) => setQ(e.target.value)}
            onKeyDown={(e) => { if (isSend(e) && hits[0]) { onAdd(hits[0].id); setQ('') } e.stopPropagation() }} />
          <ul className="mkc__hits">
            {hits.map((s) => <li key={s.id}><button type="button" className="mkc__hit" onClick={() => { onAdd(s.id); setQ('') }}><span className="d-mono">{s.id}</span><span className="d-text-tertiary">{s.name}</span></button></li>)}
            {!hits.length && <li className="mkr__none">No symbol matches.</li>}
          </ul>
        </>
      ) : <p className="d-type-caption d-text-tertiary">Five at most, as many as can be told apart.</p>}
      <p className="d-type-caption d-text-tertiary">Each line starts at 0% at the first candle shown, so the price axis says how far each moved.</p>
    </div>
  )
}
