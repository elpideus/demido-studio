/* The panel at the right: the watchlist, the open symbol in figures, and the alerts, each in a fold. */
import { ArrowDown, ArrowUp, ArrowUpDown, Bell, ChartCandlestick, CirclePlus, Plus, Star, StarOff } from 'lucide-react'
import { Button, Empty, Icon, Menu, Signal, Tip, type MenuEntry } from '@/ui'
import { count } from '@/ui/format'
import { Fact, FactList, Fold, List, Row } from '@/ui/list'
import { Alerts } from './alerts'
import { COMPARE_COLOURS } from './colours'
import { day, fmt, KIND, percent, volume, type Alert } from './kept'
import type { Market, Order } from './market'

/** An alert to set or change: on which symbol, and at which price to begin with. */
export interface AlertAsk { symbol: string; price: number; alert?: Alert }

const ORDERS: { value: Order; label: string }[] = [{ value: 'own', label: 'As I put them' }, { value: 'name', label: 'By name' }, { value: 'change', label: 'By how far they moved' }]

export function Moved({ by, className }: { by: number; className?: string }) {
  return <span className={className ?? 'mk__change'} data-moved={by > 0 ? 'up' : by < 0 ? 'down' : undefined}>{percent(by)}</span>
}

export function Watching({ m, onAlert }: { m: Market; onAlert: (a: AlertAsk) => void }) {
  const { symbol, last } = m
  const on = m.alerts.filter((a) => a.state === 'on').length
  return (
    <>
      <Fold id="markets.watch" title="Watchlist" end={m.watch.length > 1 ? (
        <Menu align="end" items={[{ kind: 'label', label: 'Order' }, ...ORDERS.map((o) => ({ label: o.label, checked: o.value === m.order, onSelect: () => m.setOrder(o.value) }))]}
          trigger={<Button size="sm" variant="ghost" iconOnly aria-label="Order of the watchlist"><Icon icon={ArrowUpDown} size="sm" /></Button>} />
      ) : undefined}>
        {m.watch.length === 0 ? <Empty compact icon={Star} title="Nothing watched" text="Find a symbol above the chart and press its star." /> : (
          <div className="mkr__watch"><List label="Watchlist">{m.watched.map((id) => <Watched key={id} id={id} m={m} onAlert={onAlert} />)}</List></div>
        )}
      </Fold>
      {last && <Fold id="markets.figures" title={symbol}><Figures m={m} /></Fold>}
      <Fold id="markets.alerts" title="Alerts" end={<span className="mkr__end">{on > 0 && <span className="mkr__n">{on} on</span>}
        <Tip label={`Alert on ${symbol}…`}><Button size="sm" variant="ghost" iconOnly aria-label={`New alert on ${symbol}`} disabled={!last} onClick={() => last && onAlert({ symbol, price: last.c })}><Icon icon={Plus} size="sm" /></Button></Tip></span>}>
        <Alerts m={m} onChange={(a) => onAlert({ symbol: a.symbol, price: a.price, alert: a })} />
      </Fold>
    </>
  )
}

function Watched({ id, m, onAlert }: { id: string; m: Market; onAlert: (a: AlertAsk) => void }) {
  const s = m.symbols.find((x) => x.id === id), q = m.quotes[id], at = m.watch.indexOf(id)
  const none = !q || Number.isNaN(q.last)
  const alert = m.alerts.some((a) => a.symbol === id && a.state === 'on')
  const items: MenuEntry[] = [
    { label: 'Open', lead: <Icon icon={ChartCandlestick} size="sm" />, onSelect: () => m.setSymbol(id) },
    { label: 'Compare with this chart', lead: <Icon icon={CirclePlus} size="sm" />, disabled: id === m.symbol || m.compare.includes(id) || m.compare.length >= COMPARE_COLOURS.length, onSelect: () => m.setCompare([...m.compare, id]) },
    { label: 'Alert on it…', lead: <Icon icon={Bell} size="sm" />, disabled: none, onSelect: () => q && onAlert({ symbol: id, price: q.last }) },
    ...(m.order === 'own' ? [{ kind: 'sep' }, { label: 'Move up', lead: <Icon icon={ArrowUp} size="sm" />, disabled: at === 0, onSelect: () => m.moveWatch(id, -1) }, { label: 'Move down', lead: <Icon icon={ArrowDown} size="sm" />, disabled: at === m.watch.length - 1, onSelect: () => m.moveWatch(id, 1) }] as MenuEntry[] : []),
    { kind: 'sep' },
    { label: 'Take off the watchlist', lead: <Icon icon={StarOff} size="sm" />, onSelect: () => m.star(id) },
  ]
  return (
    <Row name={id} opens={false} current={id === m.symbol} menu={items} onSelect={() => m.setSymbol(id)}
      title={<span className="mkr__row">{id}{alert && <Icon icon={Bell} size="sm" label="has an alert" />}</span>}
      sub={s?.name ?? '–'}
      end={<span className="mkr__quote" title={q?.why}>{none ? (q ? '–' : '…') : fmt(q.last)}</span>}
      badge={none ? undefined : <Moved by={q.change} />} />
  )
}

/** The symbol in figures: of the last candle, of all that is shown, and of the weeks and months before. */
function Figures({ m }: { m: Market }) {
  const { last, candles, sym, data, kept, overHistory } = m
  if (!last) return null
  let high = -Infinity, low = Infinity
  for (const c of candles) { if (c.h > high) high = c.h; if (c.l < low) low = c.l }
  const q = m.quotes[m.symbol]
  const from = sym?.kind === 'stock'
    ? 'Tiingo, with your token: daily and weekly prices adjusted for splits and dividends, shorter ones from regular hours. Kept 5 to 30 minutes, because its free plan answers 50 requests an hour.'
    : overHistory ? 'The history kept on this computer, up to the candle being made now. Asked again every 30 seconds while this is open.' : `${data?.from ?? ''}. A public feed: no account, no key. Asked again every 30 seconds while this is open.`
  const past = [['Past week', q?.week], ['Past month', q?.month], ['Past year', q?.year]] as const
  return (
    <>
      <FactList>
        <Fact name="Open">{fmt(last.o)}</Fact>
        <Fact name="High">{fmt(last.h)}</Fact>
        <Fact name="Low">{fmt(last.l)}</Fact>
        {last.v > 0 && <Fact name="Volume">{volume(last.v)}</Fact>}
        <Fact name={overHistory ? 'Highest kept' : 'Highest shown'}>{fmt(high)}</Fact>
        <Fact name={overHistory ? 'Lowest kept' : 'Lowest shown'}>{fmt(low)}</Fact>
        {past.map(([name, by]) => by != null && <Fact key={name} name={name}><Moved by={by} /></Fact>)}
        {sym && <Fact name="Kind">{KIND[sym.kind] ?? sym.kind}</Fact>}
        {data?.from && <Fact name="From" title={from}>{data.from.replace(/ \(.*\)$/, '')}</Fact>}
        {kept && <Fact name="Kept here" title={`${count(kept.count)} candles, from ${day(kept.first)} to ${day(kept.last)}`}>{`${count(kept.count)} candles`}</Fact>}
      </FactList>
      {sym?.kind === 'stock' && data && data.age_ms > 30 * 60_000 && !overHistory && <Signal level="note">These prices are {Math.round(data.age_ms / 60_000)} minutes old: this hour’s requests to Tiingo are almost used.</Signal>}
      <p className="mkr__said">Demido charts and tests. It places no trades and gives no investment advice.</p>
    </>
  )
}
