/* What Demido's own Pine-compatible engine gives back for a script, and how that is put on the chart's candles. */
import { fmt, type Candle } from './kept'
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

export interface Ran { title: string; overlay: boolean; plots: { title: string; color: string; values: (number | null)[] }[]; hlines: { price: number; title: string; color: string }[]; strategy: Backtest | null }
export interface PineError { line: number; col: number; message: string }
export interface PineRan { ran: Ran | null; error: PineError | null; times: number[] }
export interface Written { session: string; source: string; tries: number; ran: Ran | null; error: string | null; mended: string[] }
/** A script on the chart: a built-in, a kept one, or the one in the editor. */
export interface OnChart { key: string; name: string; ran: Ran; times: number[] }

/** What the engine drew, as the chart draws it: its values put on the candles they belong to, by time. */
export function drawerOf(on: OnChart, candles: Candle[]): Drawer {
  const index = new Map(candles.map((c, i) => [c.t, i]))
  const placed = on.ran.plots.map((p) => {
    const values: (number | null)[] = candles.map(() => null)
    on.times.forEach((t, k) => { const i = index.get(t); if (i !== undefined) values[i] = p.values[k] ?? null })
    return { ...p, values }
  })
  return {
    where: on.ran.overlay ? 'price' : 'pane',
    plot: () => ({
      lines: placed.map((p) => ({ values: p.values, color: p.color })),
      guides: on.ran.hlines.map((h) => h.price),
      read: (i) => placed.map((p) => (p.values[i] == null ? '–' : fmt(p.values[i] as number))).join(' · '),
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
