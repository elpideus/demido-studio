/* Alerts (M29, M38), checked by the core whether this window is open or not: the list in the panel, and the dialog that sets
   or changes one: on a price, a line drawn on the chart, a change in percent, how much is traded, or an indicator. */
import { useEffect, useMemo, useState } from 'react'
import { Activity, Bell, BellOff, ChartColumn, ChartCandlestick, Pencil, Percent, Slash, Trash2, type LucideIcon } from 'lucide-react'
import { coreSend } from '@/data/core'
import { toast } from '@/data/toasts'
import { Button, Dialog, Empty, Icon, Segmented, Select, Signal, Switch, type MenuEntry } from '@/ui'
import { DateField } from '@/ui/date'
import { fullDay, moment, shortTime } from '@/ui/format'
import { List, Row } from '@/ui/list'
import type { Moment } from './drawings'
import { InputFields } from './indicator-dialog'
import { nameOf, runScript, scriptOf } from './indicators'
import { DAY, fmt, longOf, volume, type Alert, type AlertAbout, type AlertKind, type Inputs, type NewAlert } from './kept'
import type { Market } from './market'
import type { Ran } from './pine-run'

/** An alert to set or change: on which symbol, and at which price to begin with. `points`: of a line it is to be on. */
export interface AlertAsk { symbol: string; price: number; alert?: Alert; points?: [Moment, Moment] }

const WAY: Record<Alert['direction'], string> = { cross: 'Crossing', up: 'Crossing up', down: 'Crossing down' }
const KINDS: Record<AlertKind, { label: string; icon: LucideIcon }> = { price: { label: 'Price', icon: Bell }, line: { label: 'Your line', icon: Slash }, percent: { label: 'Change in percent', icon: Percent }, volume: { label: 'How much is traded', icon: ChartColumn }, indicator: { label: 'Indicator', icon: Activity } }
const OVER: { value: number; label: string; said: string }[] = [{ value: 60, label: 'In an hour', said: 'in an hour' }, { value: 240, label: 'In four hours', said: 'in four hours' }, { value: 1440, label: 'Since the last day’s close', said: 'today' }, { value: 10080, label: 'In a week', said: 'in a week' }, { value: 43200, label: 'In 30 days', said: 'in 30 days' }]
const plain = (v: number) => String(Number(v.toPrecision(8)))

/** What an alert waits for, in a few words. `named`: an indicator by its id. */
export function wordsOf(a: Pick<Alert, 'kind' | 'about' | 'price' | 'direction'>, named: (of: string) => string): string {
  const { about } = a
  switch (a.kind) {
    case 'percent': return `${a.direction === 'up' ? 'Up' : a.direction === 'down' ? 'Down' : 'Moved'} ${plain(a.price)}% ${OVER.find((o) => o.value === about.over)?.said ?? ''}`
    case 'volume': return `${about.usual ? `Traded ${plain(a.price)} times the usual` : `Traded over ${volume(a.price)}`}, ${longOf(about.interval ?? 1440)}`
    case 'indicator': return `${about.line ?? ''}${named(about.script ?? '') && named(about.script ?? '') !== about.line ? ` of ${named(about.script ?? '')}` : ''} ${WAY[a.direction].toLowerCase()} ${about.against === 'price' ? 'the price' : about.against ?? plain(a.price)}, ${longOf(about.interval ?? 1440)}`
    case 'line': return `${WAY[a.direction]} your line`
    default: return `${WAY[a.direction]} ${fmt(a.price)}`
  }
}
const stateOf = (a: Alert) => {
  const rang = a.fired ? `rang ${a.fired} ${a.fired === 1 ? 'time' : 'times'}` : ''
  if (a.state === 'on') return [rang || (a.every_time ? 'every time' : a.ends_at ? '' : 'once'), a.ends_at ? `until ${fullDay(a.ends_at)}` : ''].filter(Boolean).join(', ')
  return a.state === 'fired' ? `rang${a.fired_at ? ` ${shortTime(a.fired_at)}` : ''}` : a.state === 'ended' ? 'ended' : 'off'
}
const shortName = (m: Pick<Market, 'builtIn' | 'scripts'>) => (of: string) => { const s = scriptOf(of, m.builtIn, m.scripts); return s ? nameOf(s.name, undefined) : '' }

export function Alerts({ m, onChange }: { m: Market; onChange: (a: Alert) => void }) {
  if (!m.alerts.length) return <Empty compact icon={Bell} title="No alerts" text="Demido can tell you when a price is reached, when it moved far, or when an indicator turns. Press + here, or beside the prices on the chart." />
  const said = m.live.streams.some((s) => s.state === 'on')
  return (
    <>
      <List label="Alerts">
        {m.alerts.map((a) => {
          const on = a.state === 'on', words = wordsOf(a, shortName(m))
          const items: MenuEntry[] = [
            { label: 'Change…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => onChange(a) },
            { label: 'Open the chart', lead: <Icon icon={ChartCandlestick} size="sm" />, onSelect: () => m.setSymbol(a.symbol) },
            on ? { label: 'Turn off', lead: <Icon icon={BellOff} size="sm" />, onSelect: () => void m.changeAlert(a.id, { state: 'off' }) } : { label: a.state === 'off' ? 'Turn on' : 'Turn on again', lead: <Icon icon={Bell} size="sm" />, onSelect: () => void m.changeAlert(a.id, { state: 'on' }) },
            { kind: 'sep' },
            { label: 'Remove', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => void m.removeAlert(a) },
          ]
          return (
            <Row key={a.id} opens={false} quiet={!on} menu={items} menuLabel={`More for the alert on ${a.symbol}`} name={`${a.symbol} ${words}`} lead={<Icon icon={on ? KINDS[a.kind]?.icon ?? Bell : BellOff} size="sm" label={on ? 'On' : 'Off'} />} title={a.symbol} sub={a.message ? `${words} · ${a.message}` : words} badge={<span className="mkr__state">{stateOf(a)}</span>} onSelect={() => m.setSymbol(a.symbol)}>
              {a.note && <span className="mkr__note">{a.note}</span>}
            </Row>
          )
        })}
      </List>
      <p className="mkr__said">Checked while Demido runs, also with this window closed: crypto {said ? 'as it is traded' : 'each minute'}, stocks every 5 minutes, currencies each hour.</p>
    </>
  )
}

type Ends = 'never' | 'day' | 'week' | 'month' | 'date'
/** The end of a day, some days from now. */
const endOf = (at: number) => new Date(at).setHours(23, 59, 0, 0)
const number = (text: string) => (text.trim() === '' ? NaN : Number(text.replace(',', '.')))

export function AlertDialog({ m, ask: { symbol, price, alert, points }, onClose, onDone }: { m: Market; ask: AlertAsk; onClose: () => void; onDone: () => void }) {
  const about = alert?.about ?? {}
  const [kind, setKind] = useState<AlertKind>(alert?.kind ?? (points ? 'line' : 'price'))
  const intervals = m.symbolOf(symbol)?.intervals ?? [1440], daily = intervals.length === 1, rates = ['currency', 'metal'].includes(m.symbolOf(symbol)?.kind ?? '') && daily
  /** The level of each kind: another kind begins with one of its own. */
  const [levels, setLevels] = useState<Record<AlertKind, string>>({ price: plain(Number(price.toPrecision(6))), line: '0', percent: '5', volume: '3', indicator: '0', ...(alert ? { [alert.kind]: String(alert.price) } : null) })
  const [direction, setDirection] = useState<Alert['direction']>(alert?.direction ?? 'cross')
  const [every, setEvery] = useState(alert?.every_time ?? false)
  const [message, setMessage] = useState(alert?.message ?? '')
  const [over, setOver] = useState(about.over ?? 1440)
  const [interval, setInterval] = useState(about.interval ?? (intervals.includes(m.interval) ? m.interval : 1440))
  const [usual, setUsual] = useState(alert?.kind === 'volume' ? Boolean(about.usual) : true)
  const [atClose, setAtClose] = useState(alert ? Boolean(about.at_close) : true)
  const [ends, setEnds] = useState<Ends>(alert?.ends_at ? 'date' : 'never')
  const [date, setDate] = useState<number | null>(alert?.ends_at ?? Date.now() + 30 * DAY)
  const [busy, setBusy] = useState(false)
  const [refused, setRefused] = useState<string | null>(null)

  /* the indicator: which, set how, which of its lines, and what that crosses */
  const onChart = useMemo(() => m.indicators.flatMap((i) => { const s = scriptOf(i.of, m.builtIn, m.scripts); return s ? [{ value: `chart/${i.key}`, of: i.of, inputs: i.inputs, label: s.name, group: 'On the chart' }] : [] }), [m.indicators, m.builtIn, m.scripts])
  const all = [...onChart, ...m.builtIn.map((b) => ({ value: b.id, of: b.id, inputs: undefined as Inputs | undefined, label: b.name, group: 'Demido’s own' })), ...m.scripts.filter((s) => !/\bstrategy\s*\(/.test(s.source)).map((s) => ({ value: `own:${s.id}`, of: `own:${s.id}`, inputs: undefined as Inputs | undefined, label: s.name, group: 'Yours' }))]
  const [chosen, setChosen] = useState(about.script ?? onChart.find((o) => o.of !== 'volma')?.value ?? 'rsi14')
  const [inputs, setInputs] = useState<Inputs>(about.inputs ?? all.find((o) => o.value === chosen)?.inputs ?? {})
  const of = all.find((o) => o.value === chosen)?.of ?? chosen, script = scriptOf(of, m.builtIn, m.scripts)
  const [ran, setRan] = useState<{ of: string; ran: Ran | null; error: string | null } | null>(null)
  const [line, setLine] = useState(about.line ?? ''), [against, setAgainst] = useState(about.against ?? 'level')
  const what = JSON.stringify([of, interval, inputs, script?.source])
  useEffect(() => {
    if (kind !== 'indicator' || !script) return
    let alive = true
    const timer = setTimeout(() => void runScript(script.source, symbol, interval, { inputs }).then((r) => { if (alive) setRan({ of, ran: r.ran, error: r.error?.message ?? null }) }, (e: Error) => { if (alive) setRan({ of, ran: null, error: e.message }) }), 200)
    return () => { alive = false; clearTimeout(timer) }
  }, [kind, what])
  const lines = ran?.of === of ? ran.ran?.plots.map((p) => p.title) ?? [] : []
  const seen = lines.includes(line) ? line : lines[0] ?? ''
  const overlay = ran?.ran?.overlay ?? false
  const crosses = against === 'level' || against === 'price' && overlay || lines.includes(against) && against !== seen ? against : overlay ? 'price' : 'level'
  const now = ran?.ran?.plots.find((p) => p.title === seen)?.values.at(-1)

  const level = levels[kind], value = number(level)
  const until = ends === 'never' ? null : ends === 'date' ? (date === null ? NaN : ends === 'date' && alert?.ends_at === date ? date : endOf(date)) : endOf(Date.now() + { day: 1, week: 7, month: 30 }[ends] * DAY)
  const needs = kind === 'line' || kind === 'indicator' && crosses !== 'level' ? true : Number.isFinite(value) && (kind === 'indicator' || value > 0)
  const ok = needs && (until === null || until > Date.now()) && (kind !== 'indicator' || Boolean(seen))
  const made: AlertAbout = kind === 'percent' ? { over } : kind === 'volume' ? { interval, usual, at_close: atClose } : kind === 'line' ? { points: points ?? about.points }
    : kind === 'indicator' ? { script: of, line: seen, interval, at_close: atClose, ...(Object.keys(inputs).length ? { inputs } : null), ...(crosses !== 'level' ? { against: crosses } : null) } : {}
  const how = { kind, about: made, price: needs && Number.isFinite(value) ? value : 0, direction: kind === 'volume' ? ('up' as const) : direction, every_time: every, message, ends_at: until }
  const words = ok ? wordsOf(how, shortName(m)) : '…'
  const save = async () => {
    if (!ok || busy) return
    setBusy(true); setRefused(null)
    try {
      // One that becomes another kind is another alert.
      if (alert && alert.kind === kind) { const { kind: _, ...rest } = how; await coreSend<Alert>('PATCH', `/markets/alerts/${alert.id}`, { ...rest, ends_at: until ?? 0, state: 'on' }) }
      else { await coreSend<Alert>('POST', '/markets/alerts', { symbol, ...how } satisfies NewAlert); if (alert) await coreSend('DELETE', `/markets/alerts/${alert.id}`) }
      onDone()
      toast(`${alert ? 'Changed' : 'Set'}: ${symbol}, ${words[0]!.toLowerCase()}${words.slice(1)}.`, undefined, 'task-done')
      onClose()
    } catch (e) { setRefused((e as Error).message) }
    setBusy(false)
  }
  const set = (text: string) => setLevels({ ...levels, [kind]: text })
  const field = (label: string, control: React.ReactNode) => <div className="d-field"><span className="d-field__label">{label}</span>{control}</div>
  const box = (label: string, focus = true) => <label className="d-field"><span className="d-field__label">{label}</span><input className="d-input d-input--mono" inputMode="decimal" autoFocus={focus} value={level} onChange={(e) => set(e.target.value)} aria-invalid={!needs} /></label>
  const way = (label: string) => field(label, <Select label={label} value={direction} onChange={setDirection} options={(['cross', 'up', 'down'] as const).map((d) => ({ value: d, label: WAY[d] }))} />)
  const candle = field('On candles of', <Select label="On candles of" value={String(interval)} onChange={(v) => setInterval(Number(v))} options={intervals.map((i) => ({ value: String(i), label: longOf(i) }))} />)
  const kinds = (Object.keys(KINDS) as AlertKind[]).filter((k) => (k !== 'line' || points || alert?.kind === 'line') && (k !== 'volume' || !rates))
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={alert ? `Alert on ${symbol}` : `New alert on ${symbol}`}
      text="Demido checks it while it runs, also with this window closed, and tells you here and on the desktop. Nothing is traded."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !ok} onClick={() => void save()}>{alert ? 'Save' : 'Set the alert'}</Button></>}>
      <form className="mkr__alert" onSubmit={(e) => { e.preventDefault(); void save() }}>
        {field('Tell me about', <Select label="Tell me about" value={kind} onChange={(k) => { setKind(k); setRefused(null) }} options={kinds.map((k) => ({ value: k, label: KINDS[k].label }))} />)}
        {kind === 'price' && <div className="mkr__pair">{way('When the price is')}{box('Price')}</div>}
        {kind === 'line' && <>{way('When the price is')}<p className="mkr__said">The line you drew, which goes on past its ends. An alert stays where the line was when you set it.</p></>}
        {kind === 'percent' && <>
          <div className="mkr__pair">{field('When it is', <Select label="When it is" value={direction} onChange={setDirection} options={[{ value: 'cross', label: 'Up or down' }, { value: 'up', label: 'Up' }, { value: 'down', label: 'Down' }]} />)}{box('Percent')}</div>
          {field('Over', <Select label="Over" value={String(over)} onChange={(v) => setOver(Number(v))} options={OVER.filter((o) => !daily || o.value >= 1440).map((o) => ({ value: String(o.value), label: o.label }))} />)}
        </>}
        {kind === 'volume' && <>
          <div className="mkr__pair">{field('When a candle has traded', <Select label="When a candle has traded" value={usual ? 'usual' : 'amount'} onChange={(v) => { setUsual(v === 'usual'); set(v === 'usual' ? '3' : '') }} options={[{ value: 'usual', label: 'So many times the usual' }, { value: 'amount', label: 'More than an amount' }]} />)}{box(usual ? 'Times' : 'Amount')}</div>
          {candle}
          {usual && <p className="mkr__said">The usual is the mean of the 20 candles before.</p>}
        </>}
        {kind === 'indicator' && <>
          <div className="mkr__pair">{field('Which', <Select label="Which indicator" value={chosen} onChange={(v) => { setChosen(v); setInputs(all.find((o) => o.value === v)?.inputs ?? {}) }} options={all} />)}{candle}</div>
          {ran?.of === of && ran.error && <Signal level="caution">It cannot be worked out. {ran.error}</Signal>}
          {lines.length > 0 && <>
            {(ran?.ran?.inputs?.length ?? 0) > 0 && <InputFields inputs={ran!.ran!.inputs!.filter((i) => i.kind !== 'colour')} given={inputs} onChange={setInputs} />}
            <div className="mkr__pair">
              {field('Its line', <Select label="Its line" value={seen} onChange={setLine} options={lines.map((l) => ({ value: l, label: l }))} />)}
              {way('Is')}
            </div>
            <div className="mkr__pair">
              {field('What it crosses', <Select label="What it crosses" value={crosses} onChange={setAgainst} options={[{ value: 'level', label: 'A value' }, ...(overlay ? [{ value: 'price', label: 'The price' }] : []), ...lines.filter((l) => l !== seen).map((l) => ({ value: l, label: l }))]} />)}
              {crosses === 'level' && box('Value', false)}
            </div>
            {now != null && <p className="mkr__said">{seen} is {fmt(now)} now.</p>}
          </>}
        </>}
        {(kind === 'volume' || kind === 'indicator') && <div className="mkr__switch"><Switch checked={atClose} onChange={setAtClose} label="Only once the candle has closed" /><span>Only once the candle has closed<small>While it is being made it can still turn back.</small></span></div>}
        <div className="mkr__pair">
          {field('Tell me', <Segmented small label="Tell me" value={every ? 'every' : 'once'} onChange={(v) => setEvery(v === 'every')} options={[{ value: 'once', label: 'Only once' }, { value: 'every', label: 'Every time' }]} />)}
          {field('Until', <Select label="Until" value={ends} onChange={setEnds} options={[{ value: 'never', label: 'I turn it off' }, { value: 'day', label: 'Tomorrow' }, { value: 'week', label: 'In a week' }, { value: 'month', label: 'In 30 days' }, { value: 'date', label: 'A date…' }]} />)}
        </div>
        {ends === 'date' && field('Date', <DateField label="Date" min={Date.now()} at={date} onChange={setDate} />)}
        <label className="d-field">
          <span className="d-field__label">Message</span>
          <input className="d-input" placeholder={`${symbol}, ${words[0]!.toLowerCase()}${words.slice(1)}`} value={message} maxLength={300} onChange={(e) => setMessage(e.target.value)} />
          <span className="d-field__help">Said with the price when it rings.{alert?.fired_at ? ` It rang last ${moment(alert.fired_at, true)}.` : ''}</span>
        </label>
        {refused && <Signal level="caution">The alert was not set. {refused}</Signal>}
        <button type="submit" hidden />
      </form>
    </Dialog>
  )
}
