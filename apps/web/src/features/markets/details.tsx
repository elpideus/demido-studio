/* The open symbol in figures: its day, its year, how far it moved over weeks and months, and where its prices come from. */
import { useMemo } from 'react'
import { Signal } from '@/ui'
import { candleTime, count } from '@/ui/format'
import { Fact, FactList } from '@/ui/list'
import { day, fmt, KIND, percent, volume, wayOf } from './kept'
import { changeOf, PERIODS, quoteOf, since, type Quote } from './lists'
import type { Market } from './market'

export function Moved({ by, className }: { by: number; className?: string }) {
  return <span className={className ?? 'mk__change'} data-moved={wayOf(by)}>{percent(by)}</span>
}

/** Where the price is between the lowest and the highest. */
function Between({ name, low, high, at }: { name: string; low: number; high: number; at: number }) {
  if (!(high > low)) return null
  const where = Math.max(0, Math.min(100, ((at - low) / (high - low)) * 100))
  return (
    <div className="mkd__between">
      <span>{fmt(low)}</span><span className="mkd__name">{name}</span><span>{fmt(high)}</span>
      <span className="mkd__track" role="img" aria-label={`${name}: from ${fmt(low)} to ${fmt(high)}, now ${fmt(at)}`}><i style={{ insetInlineStart: `${where}%` }} /></span>
    </div>
  )
}

/** Who gives the prices, and how they come. */
function fromOf(m: Market): string {
  const { sym, data, overHistory } = m
  if (sym?.kind === 'stock') return 'Tiingo, with your token: daily and weekly prices adjusted for splits and dividends, shorter ones from regular hours. Kept 5 to 30 minutes, because its free plan answers 50 requests an hour.'
  const how = m.isLive ? 'They come by themselves, as it is traded.' : ['currency', 'metal'].includes(sym?.kind ?? '') && sym?.intervals.length === 1 ? 'One rate for each working day, published in the afternoon.' : 'Asked again every 30 seconds while this is open.'
  return `${overHistory ? 'The history kept on this computer, up to the candle being made now' : `${data?.from ?? ''}. A public feed: no account, no key`}. ${how}`
}

export function Figures({ m }: { m: Market }) {
  const { last, candles, sym, data, kept, overHistory, interval } = m
  /** Looking back: a week ago is a week before then. */
  const then = m.replay.at !== null
  // One that is not watched and not asked for by the day: its daily candles are on the chart, or nothing is said of its days.
  const own = useMemo(() => (interval === 1440 && candles.length > 1 ? quoteOf(candles, then ? candles[candles.length - 1]!.t : undefined) : null), [interval, candles, then])
  if (!last) return null
  const asked = m.quotes[m.symbol], q: Quote | null = then ? own : asked && !Number.isNaN(asked.last) ? asked : own
  /** Its prices come from where it is traded or set: said once. */
  const direct = Boolean(sym?.exchange && data?.from.replace(/^the /, '').startsWith(sym.exchange))
  const old = sym?.kind === 'stock' && data && data.age_ms > 30 * 60_000 && !overHistory
  return (
    <>
      {q && (
        <>
          <Between name={then ? 'That day' : 'Today'} low={q.low} high={q.high} at={q.last} />
          <Between name={then ? 'In the year before' : 'In a year'} low={q.bottom} high={q.top} at={q.last} />
          <dl className="mkd__spans">{PERIODS.map((p) => { const by = since(q, p.id); return by !== null && <div key={p.id}><dt>{p.label}</dt><dd><Moved by={by} /></dd></div> })}</dl>
        </>
      )}
      <FactList>
        {q && <Fact name={then ? 'That day' : 'Today'}><Moved by={changeOf(q)} /></Fact>}
        {q?.was != null && <Fact name="Previous close">{fmt(q.was)}</Fact>}
        <Fact name={q ? 'Opened at' : 'Open'}>{fmt(q ? q.open : last.o)}</Fact>
        {!q && <><Fact name="High">{fmt(last.h)}</Fact><Fact name="Low">{fmt(last.l)}</Fact></>}
        {(q ? q.volume : last.v) > 0 && <Fact name={!q ? 'Volume' : then ? 'Traded that day' : 'Traded today'}>{volume(q ? q.volume : last.v)}</Fact>}
        {q && q.usual > 0 && <Fact name="Traded usually" title="In a day: the mean of the last 30">{volume(q.usual)}</Fact>}
        {sym && <Fact name="Kind">{KIND[sym.kind] ?? sym.kind}</Fact>}
        {sym?.exchange && <Fact name="Exchange" title={direct ? fromOf(m) : undefined}>{sym.exchange}</Fact>}
        {data?.from && !direct && <Fact name="Prices from" title={fromOf(m)}>{data.from.replace(/ \(.*\)$/, '')}</Fact>}
        <Fact name="Last candle">{candleTime(last.t, interval)}</Fact>
        {kept && <Fact name="Kept here" title={`${count(kept.count)} candles, from ${day(kept.first)} to ${day(kept.last)}`}>{`${count(kept.count)} candles`}</Fact>}
      </FactList>
      {sym?.kind === 'token' && <p className="mkr__said">A token that follows the share’s price, traded day and night. It is not the share, and its price can differ from it.</p>}
      {old && <Signal level="note">These prices are {Math.round(data.age_ms / 60_000)} minutes old: this hour’s requests to Tiingo are almost used.</Signal>}
      <p className="mkr__said">Demido charts and tests. It places no trades and gives no investment advice.</p>
    </>
  )
}
