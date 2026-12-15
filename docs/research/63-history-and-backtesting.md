# 63. A symbol's history, backtesting, alerts, layouts and comparing

Written 2026-12-15, for brief 4.30 (Markets: "history download, backtesting") and the three things the real Markets
screen still marked "not built" (DECISIONS M20: alerts, saved layouts, comparing symbols). What was not known: how far
back each feed Markets already uses can go and at what cost in requests, how TradingView's own strategy tester fills
orders and works its figures out (so that Demido's says where it differs), and how a strategy can run in an engine
that works a whole series at a time. How sure each line is: **Read** (the services' and TradingView's own pages, that
day), **Known** (from Demido's own feed code and its tests).

## How far back each feed goes

- **Kraken** (`/0/public/OHLC`, the chart's first source, M15). **Known**: it gives the newest 720 candles of a
  timeframe whatever `since` asks; older ones exist only as trades (`/0/public/Trades`, 1,000 a request), far too many
  requests for a year of anything. So Kraken is no source of history.
- **Coinbase Exchange** (`/products/{id}/candles`, M15's second source). **Read**: at most 300 candles a request, any
  window by `start` and `end`, granularities of 1, 5, 15, 60, 360 minutes and a day; public, no key, rate-limited per
  address (some ten requests a second). Every pair Demido lists is there. Its licence is "solely for you": as for the
  chart, history is for the person's own Demido. A year of hourly candles is 30 requests; daily since 2015, 14.
  30 minutes, 4 hours and a week are not Coinbase's sizes: made from 15 minutes, an hour and a day.
- **The ECB through Frankfurter**. **Read**: one request gives any range back to 1999-01-04, a rate a working day.
- **Tiingo** (stocks, M21). **Read**: end-of-day prices go back decades in one request (adjusted for splits and
  dividends); its intraday prices only to the newest couple of thousand points of a size, which is what the chart
  already asks for. Each request counts against the free plan's 50 an hour (M23).

So history comes from **one source a symbol**: crypto from Coinbase alone (two exchanges' prices joined in one series
would put a step where they meet, and a backtest would trade on it), currencies from the ECB, stocks from Tiingo's
daily prices. Kept on this computer once downloaded, and only what is newer asked for afterwards: the caching rule (P).

**A limit of requests per download**: 120 to Coinbase (36,000 candles: a month of minutes, 4 months of 5 minutes,
4 years of hours, every day since 2015), one to the ECB, one to Tiingo. Asked at four a second, under Coinbase's limit:
half a minute at most.

**A file**: TradingView's own export is `time,open,high,low,close,Volume`; most tools read
`time,open,high,low,close,volume` with the time as ISO 8601 in UTC. Demido writes that.

## How TradingView's strategy tester fills orders

**Read** (Pine Script v6's manual, "Strategies", and the reference for `strategy()`):

- A script runs at each bar's close. An order it places fills at the next chance: a market order at the **next bar's
  open** (or at this close with `process_orders_on_close = true`).
- Inside a bar the price is taken to go **open, high, low, close** when the open is nearer the high, otherwise **open,
  low, high, close**; with no gaps inside a bar. A limit or stop crossed in the gap between two bars fills at the next
  open, not at its own price.
- A limit fills at its price or better; one already better than the market fills at the next chance. A stop fills when
  its price is reached or passed.
- `strategy.entry` in the other direction closes the position and opens the new one (a reversal); `pyramiding`
  (default 0, read as 1) is how many entries one direction may have. `strategy.close(id)` closes the trades of an
  entry; `strategy.close_all()`; `strategy.exit(id, from_entry, profit, limit, loss, stop, trail_*)` puts a take-profit
  and a stop on a position, active until filled, cancelled, or the position is gone. Trades are closed first in, first
  out.
- Defaults: `initial_capital` 1,000,000; `default_qty_type = strategy.fixed`, `default_qty_value = 1`; no commission,
  no slippage. `strategy.percent_of_equity` sizes an order from the equity and the close of the bar that placed it.
  Commission by percent of the trade's value, by cash a contract, or by cash an order; slippage in ticks, on market and
  stop orders.
- The figures: net profit (closed trades), gross profit and loss, **profit factor** (gross profit over gross loss),
  **percent profitable** (wins over closed trades), average trade, average win and loss, largest win and loss,
  **maximum drawdown** of the equity (TradingView's counts inside bars as well as from close to close), buy and hold,
  commission paid, open profit, Sharpe and Sortino from **monthly** returns against a risk-free rate of 2% a year.
- The trades list: number and direction, entry and exit (time, price, signal), size, profit and its percent, the best
  and worst it stood at (run-up and drawdown, "excursions"), cumulative profit, bars held.
- Not read further, and not followed: margin calls (v6's `margin_long` and `margin_short`), the "bar magnifier"
  (finer bars for fills, a paid plan's), Deep Backtesting.

## A strategy in an engine that works a series at a time

Demido's engine (M17) works out each line once for every bar together: `ta.sma(close, 10)` is one pass. A strategy is
mostly that: conditions over series, then orders under them. What does not fit is what depends on the orders already
filled: `strategy.position_size`, `strategy.position_avg_price`, `strategy.equity`, and the like, which a script reads
in its conditions and in its prices (`stop = strategy.position_avg_price * 0.95`).

The way chosen: every value that reads the position is kept as a small expression over **already worked-out series**
and the position's figures, and worked out bar by bar by the broker as it goes, with what was filled by then. Every
part of the script that does not read the position stays a series worked out once, so a backtest of 36,000 bars is a
pass of the series and one walk of the broker, not a run of the whole script per bar. What reads the position can be
compared, added, chosen with `?:`, put in `if`, and looked back on (`strategy.position_size[1]`); it cannot go into a
`ta.*` function (a moving average of the equity), which is said so.

`if` itself (refused so far, M17) fits the same way: the lines inside an `if` hold only where its condition holds; a
value given inside an `if` (`x := …`) is the new one where the condition holds and the old one elsewhere. What does
**not** fit, and is refused with its line rather than worked out wrongly: a `var` value given again from itself
(`count := count + 1`), which carries from bar to bar.

## Alerts, layouts, comparing

**Read** (TradingView's help): an alert is a condition on a symbol (a price crossing a level, up, down or either way;
or a script's own condition), and fires once or each time, with a message; TradingView checks it on its servers,
whether the chart is open or not. A layout is a chart's whole setting (symbol, timeframe, chart type, indicators,
drawings), saved under a name and opened again; it also saves itself as you go. Comparing puts another symbol's line on
the chart, the scale turned to percent from the first bar shown.

For Demido:

- **Alerts are the core's**, checked whether a window is open or not, as schedules are. The cost in requests: crypto
  once a minute with one request a symbol that has an alert (Kraken's minute candles, so a spike between two checks is
  not missed: the high and low since the last check are what count); currencies once an hour (the ECB's rate changes
  once a working day); stocks every five minutes, **one request for all of them** (Tiingo's IEX top of book takes a
  list of tickers), within the hour's 50 (M23). Fired: a notice on the desktop (the shell's, as schedules have, J6)
  and in the window.
- **Layouts are the core's** too, so that every window has them; the drawings with them (no drawing was kept so far).
- **Comparing** follows TradingView: each line from the first candle shown, in percent.

## The window, and a first measurement of models writing strategies (2026-12-15)

Built as TradingView lays it out: the strategy tester shares the place under the chart with the Pine editor, and the
editor's script keeps running while the tester is in front, so a new candle, symbol or timeframe gives new figures.
The chart can show the kept history up to now (`GET /markets/candles?history=true`: the kept candles, then the feed's
newest), and every script then runs over the same candles, so a trade from two years ago has its arrows on the chart.
Comparing rebases each line at the first candle shown and turns the price axis to percent; a market closed at weekends
keeps its last close, as TradingView draws it.

**Models writing strategies** (`core/dev/strategy-trial.py`: ten requests, two in Italian, through the write-run-mend
loop on BTC/EUR's daily candles), first run, before any change: Qwen3 0.6B wrote none that ran (it gave back the list
of what the engine reads as a block of code, three times); Granite 3.3 2B one in ten, because the loop's session
offered it every tool and it used them (it wrote its strategies into the person's notes with `write_note`); Qwen3 1.7B
none of the two reached (it wrote both `indicator(…)` and `strategy(…)`, `strategy.entry(…, when=cond)` and semicolons).
The loop now offers no tools while it writes (`Chat::without_tools`). A clearer ask, with an example of the right kind,
and the measurement again, are next.

## Models writing strategies, measured again (2026-12-15, morning)

What the model is asked was written again (`asked_to_write`, still material first and the ask last, L13): a whole
script of the kind asked for, written as the engine wants it (the window's EMA-cross strategy when the request is about
trading, in six languages' words or because the script to change is one; an RSI indicator otherwise); then three
lines for the three slips the first run showed (one of `indicator(…)` or `strategy(…)`, never both; orders inside `if`
blocks, never `when=`; one statement a line, no semicolons); then the rest of what the engine reads, as a shorter list.
The loop changed in three ways. A strategy that runs and never trades, or an indicator when a strategy was asked for, is
handed back with why (for a close compared with `ta.highest(high, n)` on its own bar, which it can never pass, with that
said); if no later try does better, the best that ran is given, a strategy before an indicator. What small models get
wrong is mended when a script does not run as written, and the window says so (as L36 does for charts): semicolons,
both declarations, a line indented by a stray space; and the script is found in an answer that has a Mermaid chart
beside it or no block of code at all. The engine's error for `a == b` with a text in it now has its line.

Three runs of the same ten requests on BTC/EUR's daily candles (scripts that run, that trade, and that do what was
asked as the trial checks it, of ten):

| model | first run, before (night) | second, new ask | third, all of it | median time |
|---|---|---|---|---|
| Qwen3 0.6B | 0 run | 9 run, 9 trade, 1 asked | 9, 9, 1 | 0.8 s |
| Granite 3.3 2B | 1 run | 6, 6, 4 | 10, 9, 6 | 1.7 s |
| Qwen3 1.7B | 0 of 2 reached | 9, 9, 5 | 10, 10, 6 | 1.4 s |
| Qwen3 4B | not reached | 10, 10, 9 | 10, 10, 9 | 1.7 s |

The ask did almost all of it: none of the mends was needed in the third run (they stay, tried by tests, for what the
next model does), and Granite's 6 then 10 is mostly chance in ten requests. What is left is the model's own: Qwen3 0.6B
gives back the example strategy whatever is asked (it runs and trades, and it is not what was asked); in the second run
two models copied `stop=price` from the list word for word, so the list now shows a real price
(`strategy.position_avg_price * 0.95`); Qwen3 4B's breakout never traded until the hint about the bar's own high. The
first request is the example's own strategy, so its "as asked" says little. Qwen3 4B writes what was asked nine times in
ten, in under two seconds, and is the one to suggest for it.
