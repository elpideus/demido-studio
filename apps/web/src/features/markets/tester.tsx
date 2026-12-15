/* The strategy tester (DECISIONS M25, M26), under the chart as TradingView has it: what a `strategy(…)` script did
   over the candles, worked out by Demido's own broker in the core. An overview with the headline figures and the
   equity against buying and holding, the figures for long and short trades, every trade, and the strategy's
   properties. Nothing here places an order: it is arithmetic on past prices. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { Download, FlaskConical, History, X } from 'lucide-react'
import { Brief, Button, Empty, Facts, Icon, Segmented, Signal, Tip } from '@/ui'
import { fmt } from './chart'

export interface Fill { bar: number; time: number; price: number; signal: string }
export interface Trade { n: number; long: boolean; entry: Fill; exit: Fill | null; qty: number; profit: number; profit_pct: number; runup: number; drawdown: number; cumulative: number; bars: number }
export interface Properties { initial_capital: number; qty_type: string; qty_value: number; pyramiding: number; commission_type: string; commission_value: number; slippage_ticks: number; mintick: number; process_orders_on_close: boolean; risk_free_rate: number; whole_units: boolean }
export interface Figures {
  net_profit: number; net_profit_pct: number; gross_profit: number; gross_loss: number; profit_factor: number | null
  closed_trades: number; winning: number; losing: number; even: number; percent_profitable: number | null
  avg_trade: number | null; avg_trade_pct: number | null; avg_win: number | null; avg_loss: number | null; ratio_win_loss: number | null
  largest_win: number; largest_loss: number; max_drawdown: number; max_drawdown_pct: number; max_runup: number; max_runup_pct: number
  buy_hold: number; buy_hold_pct: number; commission: number; open_profit: number; open_trades: number
  sharpe: number | null; sortino: number | null; avg_bars: number | null; long_trades: number; long_net: number; short_trades: number; short_net: number
}
export interface Backtest { properties: Properties; figures: Figures; equity: number[]; buy_hold: number[]; trades: Trade[]; notes: string[] }

/** The quote currency a symbol's prices are in: what follows the slash, and dollars for a stock. */
export const currencyOf = (symbol: string) => (symbol.includes('/') ? symbol.split('/')[1] : 'USD')

const two = (v: number) => v.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 })
const money = (v: number | null | undefined, cur: string) => (v == null ? '–' : `${v < 0 ? '−' : ''}${two(Math.abs(v))} ${cur}`)
const percent = (v: number | null | undefined, signed = true) => (v == null ? '–' : `${signed && v > 0 ? '+' : v < 0 ? '−' : ''}${two(Math.abs(v))}%`)
const when = (t: number) => new Date(t).toLocaleString(undefined, { year: 'numeric', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' })
const sign = (v: number) => (v > 0 ? 'up' : v < 0 ? 'down' : undefined)

/** Long and short trades' figures, worked out from the trades the core gave, as the Performance tab shows them. */
function side(trades: Trade[]) {
  const closed = trades.filter((t) => t.exit)
  const wins = closed.filter((t) => t.profit > 0), losses = closed.filter((t) => t.profit < 0)
  const sum = (ts: Trade[]) => ts.reduce((a, t) => a + t.profit, 0)
  const gross = sum(wins), lost = -sum(losses)
  const avg = (ts: Trade[], f: (t: Trade) => number) => (ts.length ? ts.reduce((a, t) => a + f(t), 0) / ts.length : null)
  return {
    trades: closed.length, wins: wins.length, losses: losses.length, net: sum(closed), gross, lost,
    factor: lost > 0 ? gross / lost : null, profitable: closed.length ? (wins.length / closed.length) * 100 : null,
    avg: avg(closed, (t) => t.profit), avgPct: avg(closed, (t) => t.profit_pct), avgWin: avg(wins, (t) => t.profit), avgLoss: avg(losses, (t) => t.profit),
    largestWin: wins.length ? Math.max(...wins.map((t) => t.profit)) : null, largestLoss: losses.length ? Math.min(...losses.map((t) => t.profit)) : null,
    bars: avg(closed, (t) => t.bars), open: trades.length - closed.length,
  }
}

/** The equity at each candle's close against buying and holding, drawn at its real size. */
function Equity({ test, times, cur }: { test: Backtest; times: number[]; cur: string }) {
  const box = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ w: 0, h: 0 })
  const [at, setAt] = useState<number | null>(null)
  const [hold, setHold] = useState(true)
  useEffect(() => {
    if (!box.current) return
    const ro = new ResizeObserver(([e]) => setSize({ w: Math.floor(e.contentRect.width), h: Math.floor(e.contentRect.height) }))
    ro.observe(box.current)
    return () => ro.disconnect()
  }, [])
  const n = test.equity.length
  if (n < 2) return <Empty compact icon={FlaskConical} title="Too few candles" text="An equity curve needs two candles at least." />
  const AXIS = 76, TOP = 8, BOTTOM = 20
  const W = Math.max(1, size.w - AXIS), H = Math.max(1, size.h - TOP - BOTTOM)
  const lines = hold ? [test.equity, test.buy_hold] : [test.equity]
  let lo = Math.min(...lines.flat()), hi = Math.max(...lines.flat())
  const pad = (hi - lo) * 0.06 || Math.abs(hi) * 0.01 || 1
  lo -= pad; hi += pad
  const X = (i: number) => (i / (n - 1)) * W
  const Y = (v: number) => TOP + ((hi - v) / (hi - lo)) * H
  // One point per half pixel is all the eye can see; years of minutes would otherwise be tens of thousands.
  const every = Math.max(1, Math.floor(n / (W * 2)))
  const path = (vs: number[]) => {
    let d = ''
    for (let i = 0; i < n; i += every) d += `${d ? 'L' : 'M'}${X(i).toFixed(1)} ${Y(vs[i]).toFixed(1)}`
    return `${d}L${X(n - 1).toFixed(1)} ${Y(vs[n - 1]).toFixed(1)}`
  }
  const start = test.properties.initial_capital
  const ticks = Array.from({ length: 4 }, (_, k) => lo + ((hi - lo) * (k + 0.5)) / 4)
  const i = at ?? n - 1
  const dateOf = (k: number) => (times[k] ? new Date(times[k]).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: '2-digit' }) : '')
  return (
    <div className="mkt__equity">
      <div className="mkt__equity-head">
        <span className="mkt__key" data-kind="equity">Equity <b className="d-mono">{money(test.equity[i], cur)}</b></span>
        {hold && <span className="mkt__key" data-kind="hold">Buy and hold <b className="d-mono">{money(test.buy_hold[i], cur)}</b></span>}
        <span className="d-text-tertiary d-type-caption">{dateOf(i)}</span>
        <span className="app-spacer" />
        <label className="mkt__check"><input type="checkbox" checked={hold} onChange={(e) => setHold(e.target.checked)} /> Buy and hold</label>
      </div>
      <div className="mkt__equity-box" ref={box} onPointerMove={(e) => { const r = e.currentTarget.getBoundingClientRect(); const x = e.clientX - r.left; setAt(x <= W ? Math.max(0, Math.min(n - 1, Math.round((x / W) * (n - 1)))) : null) }} onPointerLeave={() => setAt(null)}>
        {size.w > 0 && (
          <svg width={size.w} height={size.h} role="img" aria-label={`Equity from ${money(start, cur)} to ${money(test.equity[n - 1], cur)}${hold ? `, against buying and holding to ${money(test.buy_hold[n - 1], cur)}` : ''}`}>
            {ticks.map((t) => <g key={t}><line className="mk__grid" x1={0} x2={W} y1={Y(t)} y2={Y(t)} /><text className="mk__tick" x={W + 8} y={Y(t) + 4}>{fmt(t)}</text></g>)}
            {start > lo && start < hi && <line className="mkt__start" x1={0} x2={W} y1={Y(start)} y2={Y(start)} />}
            <path className="mkt__fill" d={`${path(test.equity)}L${W} ${Y(Math.max(lo, Math.min(hi, start)))}L0 ${Y(Math.max(lo, Math.min(hi, start)))}Z`} />
            {hold && <path className="mkt__line" data-kind="hold" d={path(test.buy_hold)} />}
            <path className="mkt__line" data-kind="equity" d={path(test.equity)} />
            {[0, Math.floor((n - 1) / 2), n - 1].map((k) => <text key={k} className="mk__tick" x={Math.max(30, Math.min(W - 30, X(k)))} y={size.h - 5} textAnchor="middle">{dateOf(k)}</text>)}
            {at != null && <line className="mkt__cross" x1={X(at)} x2={X(at)} y1={TOP} y2={TOP + H} />}
          </svg>
        )}
      </div>
    </div>
  )
}

/** One figure of the overview's strip: its value, and under it its percent. */
function Figure({ label, value, sub, up }: { label: string; value: string; sub?: string; up?: 'up' | 'down' }) {
  return (
    <div className="mkt__figure">
      <span className="d-type-caption d-text-tertiary">{label}</span>
      <span className="d-mono mkt__value" data-sign={up}>{value}</span>
      {sub && <span className="d-mono d-type-caption" data-sign={up}>{sub}</span>}
    </div>
  )
}

/** The trades as a file, as TradingView's "Export data" gives them: one row for each entry and each exit. */
function tradesCsv(trades: Trade[], cur: string): string {
  const rows = [['Trade #', 'Type', 'Signal', 'Date/Time', `Price ${cur}`, 'Quantity', `Profit ${cur}`, 'Profit %', `Cumulative profit ${cur}`, `Run-up ${cur}`, `Drawdown ${cur}`]]
  for (const t of trades) {
    const dir = t.long ? 'long' : 'short'
    const iso = (ms: number) => new Date(ms).toISOString()
    if (t.exit) rows.push([String(t.n), `Exit ${dir}`, t.exit.signal, iso(t.exit.time), String(t.exit.price), String(t.qty), String(t.profit), String(t.profit_pct), String(t.cumulative), String(t.runup), String(t.drawdown)])
    rows.push([String(t.n), `Entry ${dir}`, t.entry.signal, iso(t.entry.time), String(t.entry.price), String(t.qty), t.exit ? '' : String(t.profit), t.exit ? '' : String(t.profit_pct), '', '', ''])
  }
  return rows.map((r) => r.map((c) => (/[",\n]/.test(c) ? `"${c.replace(/"/g, '""')}"` : c)).join(',')).join('\n') + '\n'
}

type Tab = 'overview' | 'performance' | 'trades' | 'properties'

export function Tester({ name, test, times, symbol, interval, whole, kept, tabs, onWhole, onHistory, onFocus, onClose, onExample, hidden }: {
  /** The strategy's title, and what it gave; none while no strategy is on the chart. */
  name: string | null
  test: Backtest | null
  /** The times of the candles it ran over, for the dates of the curve. */
  times: number[]
  symbol: string
  interval: string
  /** Over the history kept on this computer, rather than the chart's newest candles. */
  whole: boolean
  /** A history of this symbol at this timeframe is kept. */
  kept: boolean
  tabs: React.ReactNode
  onWhole: (on: boolean) => void
  onHistory: () => void
  /** Brings a candle (by its time) into view on the chart. */
  onFocus: (time: number) => void
  onClose: () => void
  /** Puts an example strategy in the editor and runs it. */
  onExample: () => void
  hidden?: boolean
}) {
  const [tab, setTab] = useState<Tab>('overview')
  const [newest, setNewest] = useState(true)
  const cur = currencyOf(symbol)
  const sides = useMemo(() => (test ? { all: side(test.trades), long: side(test.trades.filter((t) => t.long)), short: side(test.trades.filter((t) => !t.long)) } : null), [test])
  const save = () => {
    if (!test) return
    const blob = new Blob([tradesCsv(test.trades, cur)], { type: 'text/csv' })
    const a = document.createElement('a')
    a.href = URL.createObjectURL(blob)
    a.download = `${(name ?? 'strategy').replace(/[^\w.-]+/g, '_')}_${symbol.replace('/', '-')}_${interval}_trades.csv`
    a.click()
    setTimeout(() => URL.revokeObjectURL(a.href), 5000)
  }
  const span = times.length ? `${times.length.toLocaleString()} candles, ${new Date(times[0]).toLocaleDateString()} to ${new Date(times[times.length - 1]).toLocaleDateString()}` : ''
  const f = test?.figures
  return (
    <section className="mk__pine mkt" aria-label="Strategy tester" hidden={hidden}>
      <div className="mk__pine-bar">
        {tabs}
        {name && <span className="d-type-headline mkt__name">{name}</span>}
        {span && <span className="d-type-caption d-text-tertiary">{span}</span>}
        <span className="app-spacer" />
        <Tip label={kept ? 'Test over the history kept on this computer, up to now' : 'Download a longer history to test over'}>
          <Button size="sm" variant="ghost" pressed={whole} onClick={() => (kept ? onWhole(!whole) : onHistory())}><Icon icon={History} size="sm" />{whole ? 'Over the kept history' : kept ? 'Over the chart’s candles' : 'A longer history…'}</Button>
        </Tip>
        <Tip label="The list of trades as a CSV file"><Button size="sm" variant="ghost" iconOnly aria-label="Save the trades as a CSV file" disabled={!test?.trades.length} onClick={save}><Icon icon={Download} size="sm" /></Button></Tip>
        <Tip label="Close the tester"><Button size="sm" variant="ghost" iconOnly aria-label="Close the tester" onClick={onClose}><Icon icon={X} size="sm" /></Button></Tip>
      </div>
      {!test || !f || !sides ? (
        <div className="mkt__none">
          <Empty compact icon={FlaskConical} title="No strategy on the chart" action={<Button size="sm" onClick={onExample}>Try an example strategy</Button>}
            text={<>A script that begins with <code>strategy(…)</code> and calls <code>strategy.entry</code> is tested here when it runs on the chart: its trades, its equity, and the figures TradingView’s tester shows. Write one in the Pine editor, or ask Demido to.</>} />
        </div>
      ) : (
        <div className="mkt__body">
          <div className="mkt__tabs">
            <Segmented small label="Show" value={tab} onChange={setTab} options={[{ value: 'overview', label: 'Overview' }, { value: 'performance', label: 'Performance' }, { value: 'trades', label: `List of trades` }, { value: 'properties', label: 'Properties' }]} />
            {test.notes.length > 0 && <span className="d-badge d-badge--outline" title={test.notes.join('\n')}>{test.notes.length} {test.notes.length === 1 ? 'note' : 'notes'}</span>}
          </div>
          {tab === 'overview' && (
            <div className="mkt__overview">
              <div className="mkt__strip">
                <Figure label="Net profit" value={money(f.net_profit, cur)} sub={percent(f.net_profit_pct)} up={sign(f.net_profit)} />
                <Figure label="Closed trades" value={String(f.closed_trades)} sub={f.open_trades ? `${f.open_trades} open` : undefined} />
                <Figure label="Percent profitable" value={percent(f.percent_profitable, false)} sub={`${f.winning} of ${f.closed_trades}`} />
                <Figure label="Profit factor" value={f.profit_factor == null ? '–' : two(f.profit_factor)} up={f.profit_factor == null ? undefined : f.profit_factor >= 1 ? 'up' : 'down'} />
                <Figure label="Max drawdown" value={money(f.max_drawdown, cur)} sub={percent(f.max_drawdown_pct, false)} up={f.max_drawdown > 0 ? 'down' : undefined} />
                <Figure label="Avg trade" value={money(f.avg_trade, cur)} sub={percent(f.avg_trade_pct)} up={f.avg_trade == null ? undefined : sign(f.avg_trade)} />
                <Figure label="Avg bars in trades" value={f.avg_bars == null ? '–' : String(Math.round(f.avg_bars))} />
                <Figure label="Buy and hold" value={money(f.buy_hold, cur)} sub={percent(f.buy_hold_pct)} up={sign(f.buy_hold)} />
              </div>
              <Equity test={test} times={times} cur={cur} />
            </div>
          )}
          {tab === 'performance' && (
            <div className="mkt__scroll">
              <table className="app-table mkt__table">
                <thead><tr><th>Figure</th><th data-num>All</th><th data-num>Long</th><th data-num>Short</th></tr></thead>
                <tbody>
                  {([
                    ['Net profit', money(f.net_profit, cur), money(sides.long.net, cur), money(sides.short.net, cur)],
                    ['Gross profit', money(f.gross_profit, cur), money(sides.long.gross, cur), money(sides.short.gross, cur)],
                    ['Gross loss', money(f.gross_loss, cur), money(sides.long.lost, cur), money(sides.short.lost, cur)],
                    ['Profit factor', f.profit_factor == null ? '–' : two(f.profit_factor), sides.long.factor == null ? '–' : two(sides.long.factor), sides.short.factor == null ? '–' : two(sides.short.factor)],
                    ['Commission paid', money(f.commission, cur), '', ''],
                    ['Closed trades', String(f.closed_trades), String(sides.long.trades), String(sides.short.trades)],
                    ['Open trades', String(f.open_trades), String(sides.long.open), String(sides.short.open)],
                    ['Open profit', money(f.open_profit, cur), '', ''],
                    ['Winning trades', String(f.winning), String(sides.long.wins), String(sides.short.wins)],
                    ['Losing trades', String(f.losing), String(sides.long.losses), String(sides.short.losses)],
                    ['Percent profitable', percent(f.percent_profitable, false), percent(sides.long.profitable, false), percent(sides.short.profitable, false)],
                    ['Avg trade', money(f.avg_trade, cur), money(sides.long.avg, cur), money(sides.short.avg, cur)],
                    ['Avg trade %', percent(f.avg_trade_pct), percent(sides.long.avgPct), percent(sides.short.avgPct)],
                    ['Avg winning trade', money(f.avg_win, cur), money(sides.long.avgWin, cur), money(sides.short.avgWin, cur)],
                    ['Avg losing trade', money(f.avg_loss, cur), money(sides.long.avgLoss, cur), money(sides.short.avgLoss, cur)],
                    ['Ratio avg win / avg loss', f.ratio_win_loss == null ? '–' : two(f.ratio_win_loss), '', ''],
                    ['Largest winning trade', money(f.winning ? f.largest_win : null, cur), money(sides.long.largestWin, cur), money(sides.short.largestWin, cur)],
                    ['Largest losing trade', money(f.losing ? f.largest_loss : null, cur), money(sides.long.largestLoss, cur), money(sides.short.largestLoss, cur)],
                    ['Avg bars in trades', f.avg_bars == null ? '–' : String(Math.round(f.avg_bars)), sides.long.bars == null ? '–' : String(Math.round(sides.long.bars)), sides.short.bars == null ? '–' : String(Math.round(sides.short.bars))],
                    ['Max run-up', `${money(f.max_runup, cur)} (${percent(f.max_runup_pct, false)})`, '', ''],
                    ['Max drawdown', `${money(f.max_drawdown, cur)} (${percent(f.max_drawdown_pct, false)})`, '', ''],
                    ['Buy and hold return', `${money(f.buy_hold, cur)} (${percent(f.buy_hold_pct)})`, '', ''],
                    ['Sharpe ratio', f.sharpe == null ? '–' : f.sharpe.toFixed(3), '', ''],
                    ['Sortino ratio', f.sortino == null ? '–' : f.sortino.toFixed(3), '', ''],
                  ] as string[][]).map(([k, ...v]) => <tr key={k}><td>{k}</td>{v.map((x, j) => <td key={j} data-num>{x}</td>)}</tr>)}
                </tbody>
              </table>
              <Brief className="d-type-caption d-text-tertiary" text="Sharpe and Sortino from monthly returns against the risk-free rate in Properties, none under two months, as TradingView works them out. Long and short columns are worked out from the closed trades." />
            </div>
          )}
          {tab === 'trades' && (
            <div className="mkt__scroll">
              {test.trades.length === 0 ? <Empty compact icon={FlaskConical} title="No trades" text="The strategy placed no order over these candles." /> : (
                <table className="app-table mkt__table mkt__trades">
                  <thead>
                    <tr>
                      <th><button type="button" className="mk__link" onClick={() => setNewest(!newest)} aria-label={newest ? 'Oldest first' : 'Newest first'}>Trade # {newest ? '↓' : '↑'}</button></th>
                      <th>Type</th><th>Signal</th><th>Date and time</th><th data-num>Price</th><th data-num>Quantity</th><th data-num>Profit</th><th data-num>Cumulative</th><th data-num>Run-up</th><th data-num>Drawdown</th>
                    </tr>
                  </thead>
                  {(newest ? [...test.trades].reverse() : test.trades).map((t) => {
                    const value = t.qty * t.entry.price || 1
                    return (
                      <tbody key={t.n} className="mkt__trade" onClick={() => onFocus(t.entry.time)} title="Show it on the chart">
                        <tr>
                          <td rowSpan={2} className="d-mono">{t.n}</td>
                          <td>{t.exit ? `Exit ${t.long ? 'long' : 'short'}` : 'Open'}</td>
                          <td>{t.exit?.signal ?? '–'}</td>
                          <td className="d-mono">{t.exit ? when(t.exit.time) : '–'}</td>
                          <td data-num className="d-mono">{t.exit ? fmt(t.exit.price) : '–'}</td>
                          <td rowSpan={2} data-num className="d-mono">{t.qty.toLocaleString(undefined, { maximumFractionDigits: 8 })}</td>
                          <td rowSpan={2} data-num className="d-mono" data-sign={sign(t.profit)}>{money(t.profit, cur)}<br /><span className="d-type-caption">{percent(t.profit_pct)}</span></td>
                          <td rowSpan={2} data-num className="d-mono" data-sign={sign(t.cumulative)}>{t.exit ? money(t.cumulative, cur) : '–'}</td>
                          <td rowSpan={2} data-num className="d-mono">{money(t.runup, cur)}<br /><span className="d-type-caption">{percent((t.runup / value) * 100, false)}</span></td>
                          <td rowSpan={2} data-num className="d-mono">{money(t.drawdown, cur)}<br /><span className="d-type-caption">{percent((t.drawdown / value) * 100, false)}</span></td>
                        </tr>
                        <tr>
                          <td>{`Entry ${t.long ? 'long' : 'short'}`}</td>
                          <td>{t.entry.signal}</td>
                          <td className="d-mono">{when(t.entry.time)}</td>
                          <td data-num className="d-mono">{fmt(t.entry.price)}</td>
                        </tr>
                      </tbody>
                    )
                  })}
                </table>
              )}
            </div>
          )}
          {tab === 'properties' && (
            <div className="mkt__scroll mkt__props">
              <Facts rows={[
                ['Initial capital', money(test.properties.initial_capital, cur)],
                ['Order size', test.properties.qty_type === 'percent_of_equity' ? `${test.properties.qty_value}% of equity` : test.properties.qty_type === 'cash' ? money(test.properties.qty_value, cur) : `${test.properties.qty_value} ${test.properties.whole_units ? 'shares' : 'units'}`],
                ['Pyramiding', `${test.properties.pyramiding} ${test.properties.pyramiding === 1 ? 'order' : 'orders'}`],
                ['Commission', test.properties.commission_type === 'percent' ? `${test.properties.commission_value}%` : test.properties.commission_type === 'cash_per_contract' ? `${money(test.properties.commission_value, cur)} a unit` : `${money(test.properties.commission_value, cur)} an order`],
                ['Slippage', `${test.properties.slippage_ticks} ticks`],
                ['Tick size', String(test.properties.mintick)],
                ['Orders filled', test.properties.process_orders_on_close ? 'At the close of the candle that placed them' : 'At the next candle’s open'],
                ['Risk-free rate', `${test.properties.risk_free_rate}% a year`],
                ['Quantities', test.properties.whole_units ? 'Whole shares' : 'To eight decimal places'],
              ]} />
              {test.notes.map((n, k) => <Signal key={k} level="note">{n}</Signal>)}
              <Brief className="d-type-caption d-text-tertiary" text="The properties come from the strategy(…) line, and TradingView's defaults where it says nothing. Change them there: strategy(&quot;My strategy&quot;, initial_capital=10000, commission_value=0.1). Demido's broker fills orders as TradingView's does by default (research note 63), but it is not TradingView's: results can differ there. Past results say nothing certain about the future, and Demido gives no investment advice." />
            </div>
          )}
        </div>
      )}
    </section>
  )
}
