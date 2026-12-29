/* The strategy tester (DECISIONS M25, M26), under the chart as TradingView has it: what a `strategy(…)` script did over the
   candles, worked out by Demido's own broker in the core. An overview with the headline figures and the equity against
   buying and holding, the figures for long and short trades, every trade, and the strategy's properties. Nothing here
   places an order: it is arithmetic on past prices. */
import { useMemo, useState, type ReactNode } from 'react'
import { ArrowDown, ArrowUp, Download, FlaskConical, History } from 'lucide-react'
import { About, Button, Empty, Icon, Segmented, Signal, Tip } from '@/ui'
import { Fact, FactList } from '@/ui/list'
import { Equity } from './equity'
import { currencyOf, day, fmt, labelOf, moment, percent } from './kept'
import type { Market } from './market'
import { save } from './picture'
import { EXAMPLE_STRATEGY, type Trade } from './pine-run'
import { useRoom } from './room'

const two = (v: number) => v.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 })
const share = (v: number | null | undefined) => (v == null ? '–' : `${two(v)}%`)
const ratio = (v: number | null | undefined, figures = 2) => (v == null ? '–' : v.toFixed(figures))
const sign = (v: number) => (v > 0 ? 'up' : v < 0 ? 'down' : undefined)

/** Long and short trades' figures, worked out from the trades the core gave. */
export function side(trades: Trade[]) {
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

/** The trades as a file, as TradingView's "Export data" gives them: one row for each entry and each exit. */
export function tradesCsv(trades: Trade[], cur: string): string {
  const rows = [['Trade #', 'Type', 'Signal', 'Date/Time', `Price ${cur}`, 'Quantity', `Profit ${cur}`, 'Profit %', `Cumulative profit ${cur}`, `Run-up ${cur}`, `Drawdown ${cur}`]]
  for (const t of trades) {
    const dir = t.long ? 'long' : 'short'
    const iso = (ms: number) => new Date(ms).toISOString()
    if (t.exit) rows.push([String(t.n), `Exit ${dir}`, t.exit.signal, iso(t.exit.time), String(t.exit.price), String(t.qty), String(t.profit), String(t.profit_pct), String(t.cumulative), String(t.runup), String(t.drawdown)])
    rows.push([String(t.n), `Entry ${dir}`, t.entry.signal, iso(t.entry.time), String(t.entry.price), String(t.qty), t.exit ? '' : String(t.profit), t.exit ? '' : String(t.profit_pct), '', '', ''])
  }
  return rows.map((r) => r.map((c) => (/[",\n]/.test(c) ? `"${c.replace(/"/g, '""')}"` : c)).join(',')).join('\n') + '\n'
}

/** One figure of the overview: its value, and beside it its percent. */
function Figure({ label, value, sub, up }: { label: string; value: string; sub?: string; up?: 'up' | 'down' }) {
  return <div className="mkt__figure"><dt>{label}</dt><dd data-sign={up}>{value}{sub && <small>{sub}</small>}</dd></div>
}

type Tab = 'overview' | 'performance' | 'trades' | 'properties'
/** How many trades are put in the table at once. */
const PAGE = 200

export function Tester({ m, hidden, acts, onHistory }: { m: Market; hidden: boolean; acts: ReactNode; onHistory: () => void }) {
  const { test, editor, symbol, interval, overHistory: whole, kept } = m
  const [tab, setTab] = useState<Tab>('overview')
  const [bar, { w }] = useRoom<HTMLDivElement>()
  const words = w >= 58
  const cur = currencyOf(symbol), times = editor?.times ?? []
  const money = (v: number | null | undefined) => (v == null ? '–' : `${v < 0 ? '−' : ''}${two(Math.abs(v))} ${cur}`)
  const example = () => { m.replaceSource(EXAMPLE_STRATEGY, 'The example is in the editor.'); m.setDock('pine'); m.setRunAsk(Date.now()) }
  const f = test?.figures
  const over = whole ? 'Over the kept history' : kept ? 'Over the chart’s candles' : 'Over a longer history…'
  return (
    <section className="mkr__pine mkt" aria-label="Strategy tester" hidden={hidden}>
      <div className="mkr__dock-bar" ref={bar}>
        {test && <Segmented small label="Show" value={tab} onChange={setTab} options={[{ value: 'overview', label: 'Overview' }, { value: 'performance', label: 'Figures' }, { value: 'trades', label: 'Trades' }, { value: 'properties', label: 'Properties' }]} />}
        <span className="mkt__name">{editor?.ran.strategy ? editor.name : ''}{words && times.length > 0 && test && <span>{times.length.toLocaleString()} candles, {day(times[0]!)} to {day(times[times.length - 1]!)}</span>}</span>
        <Tip label={whole ? 'Tested over the history kept on this computer. Press for the chart’s own candles.' : kept ? 'Press to test over the history kept on this computer' : 'Download a longer history to test over'}>
          <Button size="sm" variant="ghost" iconOnly={!words} pressed={whole} aria-label={over} onClick={() => (kept ? m.setWhole(!whole) : onHistory())}><Icon icon={History} size="sm" />{words && over}</Button>
        </Tip>
        <Tip label="Save the trades as a CSV file"><Button size="sm" variant="ghost" iconOnly aria-label="Save the trades as a CSV file" disabled={!test?.trades.length} onClick={() => test && save(new Blob([tradesCsv(test.trades, cur)], { type: 'text/csv' }), `${(editor?.name ?? 'strategy').replace(/[^\w.-]+/g, '_')}_${symbol.replace('/', '-')}_${labelOf(interval)}_trades.csv`)}><Icon icon={Download} size="sm" /></Button></Tip>
        <About label="About the strategy tester" side="top"><p>What the strategy would have done with past prices, worked out by Demido. It fills orders as TradingView does by default, but is not TradingView’s: results can differ there. Past results say nothing certain about the future, and Demido gives no investment advice.</p></About>
        {acts}
      </div>
      {!test || !f ? (
        <div className="mkt__scroll">
          <Empty compact icon={FlaskConical} title="No strategy on the chart" action={<Button size="sm" variant="primary" onClick={example}>Try an example strategy</Button>}
            text="A script that begins with “strategy(…)” is tested here once it runs on the chart: its trades, its equity and its figures. Write one in the Pine editor, or ask Demido to." />
        </div>
      ) : tab === 'overview' ? (
        <div className="mkt__overview">
          <dl className="mkt__strip">
            <Figure label="Net profit" value={money(f.net_profit)} sub={percent(f.net_profit_pct)} up={sign(f.net_profit)} />
            <Figure label="Buy and hold" value={money(f.buy_hold)} sub={percent(f.buy_hold_pct)} up={sign(f.buy_hold)} />
            <Figure label="Max drawdown" value={money(f.max_drawdown)} sub={share(f.max_drawdown_pct)} up={f.max_drawdown > 0 ? 'down' : undefined} />
            <Figure label="Avg trade" value={money(f.avg_trade)} sub={percent(f.avg_trade_pct)} up={f.avg_trade == null ? undefined : sign(f.avg_trade)} />
            <Figure label="Closed trades" value={String(f.closed_trades)} sub={f.open_trades ? `${f.open_trades} open` : undefined} />
            <Figure label="Profitable" value={share(f.percent_profitable)} sub={`${f.winning} of ${f.closed_trades}`} />
            <Figure label="Profit factor" value={ratio(f.profit_factor)} up={f.profit_factor == null ? undefined : f.profit_factor >= 1 ? 'up' : 'down'} />
            <Figure label="Avg candles in a trade" value={f.avg_bars == null ? '–' : String(Math.round(f.avg_bars))} />
          </dl>
          {test.notes.map((n, k) => <Signal key={k} level="note">{n}</Signal>)}
          <Equity test={test} times={times} money={money} />
        </div>
      ) : tab === 'performance' ? <Performance m={m} money={money} /> : tab === 'trades' ? <Trades m={m} money={money} /> : (
        <div className="mkt__scroll mkt__props">
          <FactList>
            <Fact name="Initial capital">{money(test.properties.initial_capital)}</Fact>
            <Fact name="Order size">{test.properties.qty_type === 'percent_of_equity' ? `${test.properties.qty_value}% of equity` : test.properties.qty_type === 'cash' ? money(test.properties.qty_value) : `${test.properties.qty_value} ${test.properties.whole_units ? 'shares' : 'units'}`}</Fact>
            <Fact name="Pyramiding">{`${test.properties.pyramiding} ${test.properties.pyramiding === 1 ? 'order' : 'orders'}`}</Fact>
            <Fact name="Commission">{test.properties.commission_type === 'percent' ? `${test.properties.commission_value}%` : test.properties.commission_type === 'cash_per_contract' ? `${money(test.properties.commission_value)} a unit` : `${money(test.properties.commission_value)} an order`}</Fact>
            <Fact name="Slippage">{`${test.properties.slippage_ticks} ticks`}</Fact>
            <Fact name="Tick size">{String(test.properties.mintick)}</Fact>
            <Fact name="Orders filled">{test.properties.process_orders_on_close ? 'At the close of the same candle' : 'At the next candle’s open'}</Fact>
            <Fact name="Risk-free rate">{`${test.properties.risk_free_rate}% a year`}</Fact>
            <Fact name="Quantities">{test.properties.whole_units ? 'Whole shares' : 'To eight decimals'}</Fact>
          </FactList>
          <p className="mkr__said">They come from the strategy(…) line of the script, with TradingView’s defaults where it says nothing. Change them there: <code>strategy("My strategy", initial_capital=10000, commission_value=0.1)</code></p>
          {test.notes.map((n, k) => <Signal key={k} level="note">{n}</Signal>)}
        </div>
      )}
    </section>
  )
}

function Performance({ m, money }: { m: Market; money: (v: number | null | undefined) => string }) {
  const test = m.test!, f = test.figures
  const { long, short } = useMemo(() => ({ long: side(test.trades.filter((t) => t.long)), short: side(test.trades.filter((t) => !t.long)) }), [test])
  const whole = (v: number | null) => (v == null ? '–' : String(Math.round(v)))
  const rows: string[][] = [
    ['Net profit', money(f.net_profit), money(long.net), money(short.net)],
    ['Gross profit', money(f.gross_profit), money(long.gross), money(short.gross)],
    ['Gross loss', money(f.gross_loss), money(long.lost), money(short.lost)],
    ['Profit factor', ratio(f.profit_factor), ratio(long.factor), ratio(short.factor)],
    ['Commission paid', money(f.commission), '', ''],
    ['Closed trades', String(f.closed_trades), String(long.trades), String(short.trades)],
    ['Open trades', String(f.open_trades), String(long.open), String(short.open)],
    ['Open profit', money(f.open_profit), '', ''],
    ['Winning trades', String(f.winning), String(long.wins), String(short.wins)],
    ['Losing trades', String(f.losing), String(long.losses), String(short.losses)],
    ['Percent profitable', share(f.percent_profitable), share(long.profitable), share(short.profitable)],
    ['Avg trade', money(f.avg_trade), money(long.avg), money(short.avg)],
    ['Avg trade %', percent(f.avg_trade_pct), percent(long.avgPct), percent(short.avgPct)],
    ['Avg winning trade', money(f.avg_win), money(long.avgWin), money(short.avgWin)],
    ['Avg losing trade', money(f.avg_loss), money(long.avgLoss), money(short.avgLoss)],
    ['Avg win / avg loss', ratio(f.ratio_win_loss), '', ''],
    ['Largest winning trade', money(f.winning ? f.largest_win : null), money(long.largestWin), money(short.largestWin)],
    ['Largest losing trade', money(f.losing ? f.largest_loss : null), money(long.largestLoss), money(short.largestLoss)],
    ['Avg candles in a trade', whole(f.avg_bars), whole(long.bars), whole(short.bars)],
    ['Max run-up', `${money(f.max_runup)} (${share(f.max_runup_pct)})`, '', ''],
    ['Max drawdown', `${money(f.max_drawdown)} (${share(f.max_drawdown_pct)})`, '', ''],
    ['Buy and hold', `${money(f.buy_hold)} (${percent(f.buy_hold_pct)})`, '', ''],
    ['Sharpe ratio', ratio(f.sharpe, 3), '', ''],
    ['Sortino ratio', ratio(f.sortino, 3), '', ''],
  ]
  return (
    <div className="mkt__scroll">
      <table className="app-table mkt__table">
        <thead><tr><th>Figure</th><th data-num>All</th><th data-num>Long</th><th data-num>Short</th></tr></thead>
        <tbody>{rows.map(([k, ...v]) => <tr key={k}><th scope="row">{k}</th>{v.map((x, j) => <td key={j} data-num>{x}</td>)}</tr>)}</tbody>
      </table>
      <p className="mkr__said">Sharpe and Sortino come from monthly returns against the risk-free rate in Properties, so there are none under two months. Long and short are worked out from the closed trades.</p>
    </div>
  )
}

function Trades({ m, money }: { m: Market; money: (v: number | null | undefined) => string }) {
  const [newest, setNewest] = useState(true)
  const [n, setN] = useState(PAGE)
  const trades = m.test!.trades
  if (!trades.length) return <div className="mkt__scroll"><Empty compact icon={FlaskConical} title="No trades" text="The strategy placed no order over these candles." /></div>
  const all = newest ? [...trades].reverse() : trades
  return (
    <div className="mkt__scroll">
      <table className="app-table mkt__table mkt__trades">
        <thead>
          <tr>
            <th aria-sort={newest ? 'descending' : 'ascending'}><button type="button" className="mkt__sort" onClick={() => setNewest(!newest)} aria-label={newest ? 'Newest first: press for the oldest' : 'Oldest first: press for the newest'}># <Icon icon={newest ? ArrowDown : ArrowUp} size="sm" /></button></th>
            <th>Type</th><th>Signal</th><th>When</th><th data-num>Price</th><th data-num data-wide>Quantity</th><th data-num>Profit</th><th data-num data-wide>Total so far</th><th data-num data-wide>Run-up</th><th data-num data-wide>Drawdown</th>
          </tr>
        </thead>
        {all.slice(0, n).map((t) => {
          const value = t.qty * t.entry.price || 1, way = t.long ? 'long' : 'short'
          return (
            <tbody key={t.n} className="mkt__trade" onClick={() => m.showTrade(t.entry.time)}>
              <tr>
                <td rowSpan={2}><button type="button" className="mkt__sort" aria-label={`Show trade ${t.n} on the chart`}>{t.n}</button></td>
                <td>{t.exit ? `Exit ${way}` : 'Still open'}</td>
                <td className="mkt__signal">{t.exit?.signal ?? '–'}</td>
                <td>{t.exit ? moment(t.exit.time, m.interval) : '–'}</td>
                <td data-num>{t.exit ? fmt(t.exit.price) : '–'}</td>
                <td rowSpan={2} data-num data-wide>{t.qty.toLocaleString(undefined, { maximumFractionDigits: 8 })}</td>
                <td rowSpan={2} data-num data-sign={sign(t.profit)}>{money(t.profit)}<small>{percent(t.profit_pct)}</small></td>
                <td rowSpan={2} data-num data-wide data-sign={sign(t.cumulative)}>{t.exit ? money(t.cumulative) : '–'}</td>
                <td rowSpan={2} data-num data-wide>{money(t.runup)}<small>{share((t.runup / value) * 100)}</small></td>
                <td rowSpan={2} data-num data-wide>{money(t.drawdown)}<small>{share((t.drawdown / value) * 100)}</small></td>
              </tr>
              <tr>
                <td>Entry {way}</td>
                <td className="mkt__signal">{t.entry.signal}</td>
                <td>{moment(t.entry.time, m.interval)}</td>
                <td data-num>{fmt(t.entry.price)}</td>
              </tr>
            </tbody>
          )
        })}
      </table>
      {n < all.length && <Button size="sm" onClick={() => setN(n + PAGE)}>Show {Math.min(PAGE, all.length - n)} more of {all.length.toLocaleString()}</Button>}
    </div>
  )
}
