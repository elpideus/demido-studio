/* What Demido's own Pine-compatible engine gives back for a script, and how that is put on the chart's candles. */
import { fmt, volume, type Candle } from './kept'
import type { Drawer } from './plot'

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

/** Something a script lets the person set. */
export interface Input { name: string; kind: 'int' | 'float' | 'bool' | 'text' | 'source' | 'colour'; value: string | number | boolean; default: string | number | boolean; min: number | null; max: number | null; step: number | null; options: (string | number)[] }
export interface PlotRan { title: string; color: string; values: (number | null)[]; style?: 'line' | 'step' | 'area' | 'columns' | 'dots'; width?: number }
export interface Ran { title: string; overlay: boolean; plots: PlotRan[]; hlines: { price: number; title: string; color: string }[]; strategy: Backtest | null; inputs?: Input[] }
export interface PineError { line: number; col: number; message: string }
export interface PineRan { ran: Ran | null; error: PineError | null; times: number[] }
export interface Written { session: string; source: string; tries: number; ran: Ran | null; error: string | null; mended: string[] }
/** A script on the chart: a built-in, a kept one, or the one in the editor. */
export interface OnChart { key: string; name: string; ran: Ran; times: number[] }
/** Between which of an indicator's lines it is filled, by their titles: bands, and a cloud. */
const FILLED: [string, string][] = [['Upper', 'Lower'], ['Span A', 'Span B']]

/** What the engine drew, as the chart draws it: its values put on the candles they belong to, by time. */
export function drawerOf(on: OnChart, candles: Candle[]): Drawer {
  const index = new Map(candles.map((c, i) => [c.t, i]))
  const placed = on.ran.plots.map((p) => {
    const values: (number | null)[] = candles.map(() => null)
    on.times.forEach((t, k) => { const i = index.get(t); if (i !== undefined) values[i] = p.values[k] ?? null })
    return { ...p, values }
  })
  const of = (title: string) => placed.find((p) => p.title === title)
  const [from, to] = on.ran.overlay ? FILLED.find(([a, b]) => of(a) && of(b)) ?? [] : []
  const upper = from ? of(from)! : null, lower = to ? of(to)! : null
  const rose = (i: number) => candles[i]!.c >= candles[i]!.o
  return {
    where: on.ran.overlay ? 'price' : 'pane',
    plot: () => ({
      lines: placed.filter((p) => p.style !== 'columns').map((p) => ({ values: p.values, color: p.color, style: p.style === 'columns' ? undefined : p.style, width: p.width })),
      // How much was traded has the candle's colour; what goes over and under nothing has its side's.
      bars: placed.filter((p) => p.style === 'columns').map((p) => ({
        values: p.values,
        colorAt: (i) => (p.title === 'Volume' ? (rose(i) ? 'var(--mk-up)' : 'var(--mk-down)') : p.values.some((v) => v !== null && v < 0) ? ((p.values[i] ?? 0) >= 0 ? 'var(--mk-up)' : 'var(--mk-down)') : p.color),
      })),
      band: upper && lower ? { upper: upper.values, lower: lower.values, color: upper.color, colorAt: from === 'Span A' ? (i) => ((upper.values[i] ?? 0) >= (lower.values[i] ?? 0) ? 'var(--mk-up)' : 'var(--mk-down)') : undefined } : undefined,
      guides: on.ran.hlines.map((h) => h.price),
      read: (i) => placed.map((p) => (p.values[i] == null ? '–' : p.title === 'Volume' || Math.abs(p.values[i] as number) >= 1e6 ? volume(p.values[i] as number) : fmt(p.values[i] as number))).join(' · '),
    }),
  }
}

export const FIRST_SCRIPT = '//@version=6\nindicator("My script", overlay=true)\nlen = input.int(10, "Length")\nplot(ta.ema(close, len), "EMA", color=color.green)'
export const EXAMPLE_STRATEGY = `//@version=6
strategy("EMA cross", overlay=true, initial_capital=10000, default_qty_type=strategy.percent_of_equity, default_qty_value=100, commission_value=0.1)
fast = ta.ema(close, input.int(9, "Fast"))
slow = ta.ema(close, input.int(21, "Slow"))
plot(fast, "Fast", color=color.green)
plot(slow, "Slow", color=color.red)
if ta.crossover(fast, slow)
    strategy.entry("Long", strategy.long)
if ta.crossunder(fast, slow)
    strategy.close("Long")`
