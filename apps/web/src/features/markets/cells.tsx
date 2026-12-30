/* The charts of the window (M41): one, or several beside and over one another, each with its symbol and timeframe. One is in
   use: what stands around the charts is about it. All have the same kind of candles, price scale and indicators. */
import { useCallback, useEffect, useMemo, useState } from 'react'
import { ChartCandlestick } from 'lucide-react'
import { toast } from '@/data/toasts'
import { Button, Empty, Signal, Skeleton, type MenuEntry } from '@/ui'
import type { AlertAsk } from './alerts'
import { Chart, type Compared } from './chart'
import { COMPARE_COLOURS } from './colours'
import { lineOf } from './drawings'
import { useWorked } from './indicators'
import { longOf, SPLITS, type Candle, type Cell } from './kept'
import type { Market } from './market'
import { drawerOf, type OnChart } from './pine-run'
import type { Shown } from './scene'
import { useSeries, type Series } from './series'
import type { Drawing, Point } from './shapes'

/** What the charts ask of the window around them. */
export interface CellAsks {
  onAlert: (ask: AlertAsk) => void
  onWords: (of: { symbol: string; interval: number; times: number[] } & ({ at: Point } | { drawing: Drawing })) => void
  onSet: (key: string) => void
  onType: (text: string) => void
  onFollows: (on: boolean) => void
  menu: (price: number) => MenuEntry[]
  /** Whether the keyboard was on the chart before this one. */
  keyboard: React.RefObject<boolean>
}

export function Cells({ m, asks }: { m: Market; asks: CellAsks }) {
  return (
    <div className="mk__cells" data-split={m.split}>
      {m.cells.map((c, k) => <OneChart key={k} m={m} cell={c} which={k} asks={asks} />)}
    </div>
  )
}

function OneChart({ m, cell, which, asks }: { m: Market; cell: Cell; which: number; asks: CellAsks }) {
  const { symbol, interval } = cell
  const active = which === m.active, several = SPLITS[m.split].n > 1
  const series = useSeries(symbol, interval, cell.whole && m.has(cell), m.replay.at, active ? m.series : null)
  const { here, data, candles, times, past, problem, again } = series
  const worked = useWorked(series, m.indicators, m.builtIn, m.scripts)
  const editor = active ? m.editor : null
  const shown: Shown[] = useMemo(() => {
    const of = (o: OnChart, hidden: boolean, wrong?: string | null) => ({ key: o.key, name: o.name, hidden, wrong, drawer: drawerOf(o, candles) })
    return [...worked.map((w) => of(w, Boolean(m.indicators.find((i) => i.key === w.key)?.hidden), (w as { error?: string | null }).error)), ...(editor ? [of(editor, m.hideEditor)] : [])]
  }, [worked, editor, m.hideEditor, m.indicators, candles])
  const [compared, gather] = useCompared(cell.compare, series, (id) => {
    toast(`${id} cannot be compared at this timeframe.`, undefined, 'task-failed')
    m.setCell({ compare: cell.compare.filter((x) => x !== id) }, which)
  }, m)
  const drawings = useMemo(() => m.placedOn(symbol, times, interval), [m.placedOn, symbol, times, interval])
  /** What an alert is on, as a line on this chart: a price, or a line of the person's, which is drawn already. */
  const alerts = useMemo(() => m.alerts.filter((a) => a.symbol === symbol && a.state === 'on' && a.kind === 'price'), [m.alerts, symbol])
  const last = candles[candles.length - 1], quote = m.quotes[symbol]
  const title = `${symbol}, ${longOf(interval)}`
  const daily = interval < 1440 && m.look.before && m.replay.at === null ? quote?.was ?? null : null
  // A rate is told once a day, and a stock's day ends when its exchange says: only what is traded all day has an end to count to.
  const closes = last && m.replay.at === null && (m.isFollowed(cell)) ? last.t + interval * 60_000 : null
  const asked = { symbol, interval, times }
  return (
    <section className="mk__cell" data-active={several && active ? '' : undefined} aria-label={several ? `Chart ${which + 1}: ${title}` : undefined} onPointerDownCapture={() => m.setActive(which)} onFocusCapture={() => m.setActive(which)}>
      {gather}
      {candles.length > 0 ? (
        <Chart key={here} all={candles} times={times} tf={{ label: longOf(interval), minutes: interval }} type={m.type} hollow={m.colours.style === 'hollow'} scale={m.scale} look={m.look} shown={shown} marks={active ? m.marks : undefined} compare={compared} focus={active ? m.focus : null}
          handle={active ? m.chart : undefined} held={active ? asks.keyboard : undefined} since={active && m.span ? m.span.since : undefined} onMoved={() => m.span && active && m.setSpan(null)} onFollows={active ? asks.onFollows : undefined}
          tool={m.tool} onTool={m.setTool} drawings={drawings} onDrawings={(now) => m.drawOn(symbol, now, times, interval)} onDrawing={(id, to) => m.setDrawing(symbol, id, to)} hideDrawings={m.hideDrawings}
          onWords={(at) => asks.onWords({ ...asked, ...('id' in at ? { drawing: at } : { at }) })} onLineAlert={(id) => { const d = m.drawnOn(symbol).find((x) => x.id === id), points = d && lineOf(d); if (points && last) asks.onAlert({ symbol, price: last.c, points }) }}
          alerts={alerts} onAlert={(price) => asks.onAlert({ symbol, price })} onAlertMove={(id, price) => void m.changeAlert(id, { price: Number(price.toPrecision(6)) })}
          onAlertPick={(id) => { const a = m.alerts.find((x) => x.id === id); if (a) asks.onAlert({ symbol, price: a.price, alert: a }) }}
          title={title} named={several} onHide={m.hide} onRemove={m.remove} onSet={asks.onSet} onUncompare={(id) => m.setCell({ compare: cell.compare.filter((x) => x !== id) }, which)} menu={asks.menu} onLetter={asks.onType} onNext={m.next}
          before={past} onOlder={() => void series.older()} closes={closes} close={daily} onReplay={(t) => { m.setTool('cursor'); m.replay.start(t) }} />
      ) : (
        <div className="mkr__cover">
          {problem && !data ? <Signal level="caution" actions={<Button size="sm" onClick={() => void again()}>Try again</Button>}>The prices of {symbol} could not be read. {problem}</Signal>
            : !data ? <Skeleton rows={5} /> : <Empty icon={ChartCandlestick} title="No candles" text="The feed has none for this timeframe. Choose another one above." />}
        </div>
      )}
    </section>
  )
}

/** Other symbols put on a chart's candles. The second part is drawn beside the chart: it reads them, and shows nothing. */
function useCompared(ids: string[], on: Series, onGone: (id: string) => void, m: Market): [Compared[], React.ReactNode] {
  const [read, setRead] = useState<Record<string, Candle[]>>({})
  const put = useCallback((id: string, candles: Candle[]) => setRead((r) => (r[id] === candles ? r : { ...r, [id]: candles })), [])
  const { candles, here } = on
  const lines = useMemo(() => ids.map((id, k): Compared => {
    const by = new Map((read[`${here}/${id}`] ?? []).map((c) => [c.t, c.c]))
    // A market closed at weekends keeps its last close, so the line goes on as TradingView's does.
    let last: number | null = null
    return { key: id, name: id, color: COMPARE_COLOURS[k % COMPARE_COLOURS.length]!, values: candles.map((c) => (last = by.get(c.t) ?? last)) }
  }), [ids, read, candles, here])
  return [lines, ids.map((id) => <Beside key={`${here}/${id}`} id={id} on={on} whole={on.whole && m.has({ symbol: id, interval: on.interval })} lacks={!(m.symbolOf(id)?.intervals.includes(on.interval) ?? true)} onCandles={put} onGone={onGone} />)]
}
function Beside({ id, on, whole, lacks, onCandles, onGone }: { id: string; on: Series; whole: boolean; lacks: boolean; onCandles: (id: string, candles: Candle[]) => void; onGone: (id: string) => void }) {
  const { candles, past, older } = useSeries(id, on.interval, whole)
  useEffect(() => onCandles(`${on.here}/${id}`, candles), [candles, on.here, id])
  const first = candles[0]?.t, early = on.candles[0]?.t
  // As far back as the chart it is on.
  useEffect(() => { if (first !== undefined && early !== undefined && first > early && !past.first && !past.loading && !past.failed) void older() }, [first, early, past.first, past.loading, past.failed])
  useEffect(() => { if (lacks) onGone(id) }, [lacks])
  return null
}
