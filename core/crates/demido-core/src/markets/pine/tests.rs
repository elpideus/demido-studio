use super::*;

fn bars(closes: &[f64]) -> Vec<Candle> {
    closes.iter().enumerate().map(|(i, c)| Candle { t: i as i64 * 60_000, o: *c, h: c + 1.0, l: c - 1.0, c: *c, v: 10.0 }).collect()
}

#[test]
fn a_plain_indicator_runs_and_gives_what_the_same_maths_gives() {
    let b = bars(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
    let ran = run(
        "//@version=6\nindicator(\"My average\", overlay=true)\nlen = input.int(3, \"Length\")\nfast = ta.sma(close, len)\nslow = ta.ema(close,\n     len + 1)\nplot(fast, \"Fast\", color=color.green)\nplot(slow, title=\"Slow\", color=#ff0000)\nhline(5, \"Middle\")",
        &b,
    )
    .unwrap();
    assert_eq!((ran.title.as_str(), ran.overlay), ("My average", true));
    assert_eq!(ran.plots[0].title, "Fast");
    assert_eq!(ran.plots[0].values[..4], [None, None, Some(2.0), Some(3.0)]);
    assert_eq!(ran.plots[1].color, "#ff0000");
    assert_eq!(ran.plots[1].values[3], Some(2.5), "the EMA of 4, seeded with the mean of the first four");
    assert_eq!(ran.hlines[0], Hline { price: 5.0, title: "Middle".into(), color: "#787b86".into() });
}

#[test]
fn history_choices_and_crossings_work_a_series_at_a_time() {
    let b = bars(&[5.0, 4.0, 6.0, 7.0, 3.0]);
    let ran = run("indicator(\"x\")\nup = close > close[1]\nplot(up ? 1 : -1)\nplot(ta.crossover(close, 5.5))\nplot(nz(close[1], 0) + math.max(close, 6))", &b).unwrap();
    assert_eq!(ran.plots[0].values, [Some(-1.0), Some(-1.0), Some(1.0), Some(1.0), Some(-1.0)]);
    assert_eq!(ran.plots[1].values, [Some(0.0), Some(0.0), Some(1.0), Some(0.0), Some(0.0)]);
    assert_eq!(ran.plots[2].values[0], Some(6.0));
}

#[test]
fn an_error_names_its_line_and_column_and_says_what_to_do() {
    let b = bars(&[1.0, 2.0, 3.0]);
    let e = run("indicator(\"x\")\nplot(ta.alma(close, 3))", &b).unwrap_err();
    assert_eq!((e.line, e.col), (2, 6));
    assert!(e.message.starts_with("ta.alma is not known to Demido's engine. It knows: ta.sma"), "{e}");
    let e = run("indicator(\"x\")\nfor i = 0 to 3\n    plot(close)", &b).unwrap_err();
    assert!(e.message.contains("\"for\" is not in Demido's engine yet"), "{e}");
    let e = run("indicator(\"x\")\nplot(ta.sma(close, close))", &b).unwrap_err();
    assert!(e.message.contains("must be a number of bars"), "{e}");
    let e = run("indicator(\"x\")\nx = price + 1\nplot(x)", &b).unwrap_err();
    assert_eq!((e.line, e.message.starts_with("\"price\" is not defined")), (2, true), "{e}");
    let e = run("indicator(\"x\")\nplot(close", &b).unwrap_err();
    assert!(e.message.contains("expected"), "{e}");
    let e = run("indicator(\"x\")\nv = close", &b).unwrap_err();
    assert!(e.message.contains("plots nothing"), "{e}");
    let e = run("f(x) => x * 2\nplot(f(close))", &b).unwrap_err();
    assert!(e.message.contains("functions of the script's own"), "{e}");
    assert!(run("indicator(\"x\")\nplot(request.security(\"BTC\", \"D\", close))", &b).unwrap_err().message.contains("reads only the chart"));
}

#[test]
fn the_built_in_indicators_are_scripts_that_run() {
    let b: Vec<Candle> = bars(&(0..60).map(|i| 100.0 + (i as f64 / 3.0).sin() * 5.0).collect::<Vec<_>>());
    for crate::markets::indicators::BuiltIn { source, .. } in crate::markets::indicators::BUILT_IN {
        let ran = run(source, &b).unwrap_or_else(|e| panic!("{source}: {e}"));
        assert!(!ran.plots.is_empty());
    }
}

fn ohlc(rows: &[(f64, f64, f64, f64)]) -> Vec<Candle> {
    rows.iter().enumerate().map(|(i, (o, h, l, c))| Candle { t: 1_704_067_200_000 + i as i64 * 86_400_000, o: *o, h: *h, l: *l, c: *c, v: 1.0 }).collect()
}

#[test]
fn if_blocks_hold_where_their_condition_holds_and_a_var_keeps_what_it_was_given() {
    let b = bars(&[1.0, 5.0, 2.0, 6.0, 3.0]);
    let ran = run(
        "indicator(\"x\")\nlevel = 0.0\nif close > 4\n    level := 1.0\nelse if close > 2\n    level := 0.5\nelse\n    level := -1.0\n    inner = 3\nvar float last_high = na\nif close > 4\n    last_high := close\nplot(level)\nplot(last_high)",
        &b,
    )
    .unwrap();
    assert_eq!(ran.plots[0].values, [Some(-1.0), Some(1.0), Some(-1.0), Some(1.0), Some(0.5)]);
    assert_eq!(ran.plots[1].values, [None, Some(5.0), Some(5.0), Some(6.0), Some(6.0)], "a var keeps its last value where the if does not hold");
    // A name given inside a block lasts until its end.
    let e = run("indicator(\"x\")\nif close > 1\n    inner = 3\nplot(inner)", &b).unwrap_err();
    assert!(e.message.contains("\"inner\" is not defined"), "{e}");
    let e = run("indicator(\"x\")\nvar count = 0\nif close > 1\n    count := count + 1\nplot(count)", &b).unwrap_err();
    assert!(e.message.contains("carries its value from one bar to the next") && e.message.contains("ta.cum"), "{e}");
    let e = run("indicator(\"x\")\nx = 0.0\nx := nz(x[1]) + 1\nplot(x)", &b).unwrap_err();
    assert!(e.message.contains("carries its value"), "{e}");
    let e = run("indicator(\"x\")\nif close > 1\n    plot(close)", &b).unwrap_err();
    assert!(e.message.starts_with("plot can not be inside an if"), "{e}");
    let e = run("indicator(\"x\")\nif close > 1\nplot(close)", &b).unwrap_err();
    assert!(e.message.contains("at least one line under it"), "{e}");
    let e = run("indicator(\"x\")\n    plot(close)", &b).unwrap_err();
    assert!(e.message.contains("indented more than the line before"), "{e}");
    // A line wrapped after an operator, or indented by other than steps of four, goes on.
    let ran = run("indicator(\"x\")\nup = close > 1 and\n    close < 6\nplot(up ?\n  1 : 0)", &b).unwrap();
    assert_eq!(ran.plots[0].values[0], Some(0.0));
    // A comment's // inside a text is part of the text.
    assert_eq!(run("indicator(\"see https://example.org\") // a note\nplot(close)", &b).unwrap().title, "see https://example.org");
}

#[test]
fn a_strategy_fills_at_the_next_open_reverses_and_its_figures_add_up() {
    // Up, then down, then up: one long, reversed short, reversed long.
    let closes = [10.0, 11.0, 12.0, 13.0, 12.0, 11.0, 10.0, 9.0, 10.0, 11.0, 12.0, 13.0];
    let b = ohlc(&closes.iter().enumerate().map(|(i, c)| (if i == 0 { *c } else { closes[i - 1] }, c + 0.5, c - 0.5, *c)).collect::<Vec<_>>());
    let ran = run(
        "//@version=6\nstrategy(\"Turns\", overlay=true, initial_capital=1000)\nup = close > close[1] and close[1] <= close[2]\ndown = close < close[1] and close[1] >= close[2]\nif up\n    strategy.entry(\"Long\", strategy.long)\nif down\n    strategy.entry(\"Short\", strategy.short)\nplot(strategy.equity, \"Equity\")",
        &b,
    )
    .unwrap();
    let t = ran.strategy.as_ref().unwrap();
    assert_eq!(t.properties.initial_capital, 1000.0);
    // "down" first holds on bar 4: the short fills at bar 5's open (12); "up" on bar 8, the reversal at bar 9's open (10).
    assert_eq!(t.trades.len(), 2, "{:?}", t.trades);
    let short = &t.trades[0];
    assert!(!short.long);
    assert_eq!((short.entry.bar, short.entry.price), (5, 12.0));
    let exit = short.exit.as_ref().unwrap();
    assert_eq!((exit.bar, exit.price), (9, 10.0));
    assert!((short.profit - 2.0).abs() < 1e-9, "one unit, 12 to 10: {}", short.profit);
    let long = &t.trades[1];
    assert!(long.long && long.exit.is_none(), "still open at the last candle");
    assert_eq!(t.figures.closed_trades, 1);
    assert!((t.figures.net_profit - 2.0).abs() < 1e-9);
    assert_eq!(t.figures.percent_profitable, Some(100.0));
    assert_eq!(t.figures.profit_factor, None, "no loss");
    // The equity is the capital, what closed, and what is open at each close.
    assert!((t.equity.last().unwrap() - (1000.0 + 2.0 + (13.0 - 10.0))).abs() < 1e-9);
    assert_eq!(ran.plots[0].values.len(), b.len(), "a plot of the equity is worked out after the backtest");
    assert_eq!(ran.plots[0].values.last().copied().flatten(), t.equity.last().copied());
}

#[test]
fn exits_fill_at_their_prices_along_the_bar_and_at_the_open_past_a_gap() {
    // Bar 1: the entry fills at its open (100). Bar 2 goes up first (open nearer the low): 106 reaches the take-profit.
    let b = ohlc(&[(100.0, 101.0, 99.0, 100.0), (100.0, 102.0, 99.0, 101.0), (101.0, 106.0, 100.0, 104.0), (104.0, 105.0, 103.0, 104.0)]);
    let script = "strategy(\"Brackets\", overlay=true)\nif bar_index == 0\n    strategy.entry(\"L\", strategy.long, qty=2)\nstrategy.exit(\"X\", \"L\", limit=105, stop=95)\n";
    let t = run(script, &b).unwrap().strategy.unwrap();
    let exit = t.trades[0].exit.as_ref().unwrap();
    assert_eq!((exit.bar, exit.price, exit.signal.as_str()), (2, 105.0, "X"));
    assert!((t.trades[0].profit - 10.0).abs() < 1e-9);
    // A gap down under the stop: filled at the open, not at the stop.
    let b = ohlc(&[(100.0, 101.0, 99.0, 100.0), (100.0, 102.0, 99.0, 101.0), (90.0, 92.0, 88.0, 91.0)]);
    let t = run(script, &b).unwrap().strategy.unwrap();
    assert_eq!(t.trades[0].exit.as_ref().unwrap().price, 90.0);
    assert!(t.figures.max_drawdown >= 24.0, "from the peak inside bar 1 (102, two units) to the fill at 90: {}", t.figures.max_drawdown);
    // In ticks from the entry: profit 300 ticks of 0.01 is 3.
    let b = ohlc(&[(100.0, 101.0, 99.0, 100.5), (100.0, 102.0, 99.5, 101.0), (101.0, 104.0, 100.5, 103.0)]);
    let t = run("strategy(\"Ticks\")\nif bar_index == 0\n    strategy.entry(\"L\", strategy.long)\nstrategy.exit(\"X\", \"L\", profit=20, loss=20)", &b).unwrap().strategy.unwrap();
    assert_eq!(t.properties.mintick, 0.1, "read from the candles");
    // 20 ticks of 0.1 over 100: 102, met on the way up in the bar the entry filled in (down to 99.5 first: the stop at 98 is not).
    let exit = t.trades[0].exit.as_ref().unwrap();
    assert_eq!((exit.bar, exit.price), (1, 102.0));
}

#[test]
fn what_reads_the_position_is_worked_out_bar_by_bar() {
    let closes: Vec<f64> = (0..30).map(|i| 100.0 + i as f64).collect();
    let b = ohlc(&closes.iter().map(|c| (*c, c + 1.0, c - 1.0, *c)).collect::<Vec<_>>());
    // Enter when flat, leave three bars after the entry; sized from the equity, with a commission.
    let ran = run(
        "strategy(\"Flat\", initial_capital=10000, default_qty_type=strategy.percent_of_equity, default_qty_value=50, commission_type=strategy.commission.percent, commission_value=0.1)\nflat = strategy.position_size == 0\nif flat and close > open[1]\n    strategy.entry(\"In\", strategy.long)\nif strategy.position_size > 0 and ta.barssince(close > 0) >= 0 and strategy.position_size[3] > 0\n    strategy.close(\"In\", comment=\"Out\")\nstop_at = strategy.position_avg_price * 0.5\nstrategy.exit(\"Guard\", \"In\", stop=stop_at)",
        &b,
    )
    .unwrap();
    let t = ran.strategy.unwrap();
    assert!(t.trades.len() >= 3, "{:?}", t.trades.iter().map(|t| (t.entry.bar, t.exit.as_ref().map(|e| e.bar))).collect::<Vec<_>>());
    let first = &t.trades[0];
    // Half of 10,000 at the close of the bar that placed it (101): 49.50495049 units, filled at 102.
    assert!((first.qty - 5000.0 / 101.0).abs() < 1e-6, "{}", first.qty);
    assert_eq!(first.exit.as_ref().unwrap().signal, "Out");
    assert!(t.figures.commission > 0.0);
    let net: f64 = t.trades.iter().filter(|t| t.exit.is_some()).map(|t| t.profit).sum();
    assert!((t.figures.net_profit - net).abs() < 1e-6);
    // A moving average of the equity is not worked out.
    let e = run("strategy(\"x\")\nplot(ta.sma(strategy.equity, 3))\nstrategy.entry(\"L\", strategy.long)", &b).unwrap_err();
    assert!(e.message.contains("reads the strategy's own position") && e.message.contains("ta.sma"), "{e}");
}

#[test]
fn a_strategys_mistakes_are_said_in_words_a_model_can_act_on() {
    let b = bars(&[1.0, 2.0, 3.0]);
    let e = run("indicator(\"x\")\nstrategy.entry(\"L\", strategy.long)\nplot(close)", &b).unwrap_err();
    assert!(e.message.contains("declare the script with strategy("), "{e}");
    let e = run("strategy(\"x\")\nstrategy.entry(L, strategy.long)", &b).unwrap_err();
    assert!(e.message.contains("\"L\" is not defined") || e.message.contains("id is a text"), "{e}");
    let e = run("strategy(\"x\")\nstrategy.entry(\"L\", 1)", &b).unwrap_err();
    assert!(e.message.contains("strategy.long or strategy.short"), "{e}");
    let e = run("strategy(\"x\")\nstrategy.exit(\"X\", \"L\")", &b).unwrap_err();
    assert!(e.message.contains("needs at least one of limit, stop"), "{e}");
    let e = run("strategy(\"x\")\nplot(close)", &b).unwrap_err();
    assert!(e.message.contains("places no order"), "{e}");
    let e = run("strategy(\"x\")\nx = strategy.opentrades.entry_price(0)\nstrategy.entry(\"L\", strategy.long)", &b).unwrap_err();
    assert!(e.message.contains("not in Demido's engine yet"), "{e}");
    // `when`, from before v6, still works; and pyramiding refuses a second entry, with a note.
    let t = run("strategy(\"x\")\nstrategy.entry(\"L\", strategy.long, when=close > 1)", &bars(&[1.0, 2.0, 3.0, 4.0])).unwrap().strategy.unwrap();
    assert_eq!(t.trades.len(), 1);
    assert!(t.notes.iter().any(|n| n.contains("pyramiding allows 1")), "{:?}", t.notes);
    // Orders filled at the close that placed them.
    let t = run("strategy(\"x\", process_orders_on_close=true)\nif bar_index == 1\n    strategy.entry(\"L\", strategy.long)", &bars(&[1.0, 2.0, 3.0])).unwrap().strategy.unwrap();
    assert_eq!((t.trades[0].entry.bar, t.trades[0].entry.price), (1, 2.0));
    // A stock's shares are whole.
    let t = run_with(
        "strategy(\"x\", default_qty_type=strategy.cash, default_qty_value=10)\nif bar_index == 0\n    strategy.entry(\"L\", strategy.long)",
        &bars(&[3.0, 3.0]),
        Context { whole_units: true, ..Context::default() },
    )
    .unwrap()
    .strategy
    .unwrap();
    assert_eq!(t.trades[0].qty, 3.0);
}

#[test]
fn time_and_dates_read_in_utc() {
    let b = ohlc(&[(1.0, 1.0, 1.0, 1.0), (1.0, 1.0, 1.0, 1.0)]);
    let ran = run("indicator(\"x\")\nplot(year)\nplot(dayofweek)\nplot(time >= timestamp(2024, 1, 2) ? 1 : 0)\nplot(timestamp(\"2024-01-02\"))", &b).unwrap();
    assert_eq!(ran.plots[0].values[0], Some(2024.0));
    assert_eq!(ran.plots[1].values[0], Some(2.0), "2024-01-01 was a Monday: Pine's 2");
    assert_eq!(ran.plots[2].values, [Some(0.0), Some(1.0)]);
    assert_eq!(ran.plots[3].values[0], Some(1_704_153_600_000.0));
}

/// One trade over some candles, with ticks of a hundredth: entered as asked on the first, with this exit. Its entry's
/// price, and its exit's bar and price.
fn left_at(entry: &str, exit: &str, rows: &[(f64, f64, f64, f64)]) -> (f64, Option<(usize, f64)>) {
    let mut all = vec![(100.0, 100.01, 99.99, 100.0)];
    all.extend_from_slice(rows);
    let script = format!("//@version=6\nstrategy(\"x\")\nif bar_index == 0\n    strategy.entry(\"E\", {entry})\n    strategy.exit(\"X\", \"E\", {exit})");
    let t = run(&script, &ohlc(&all)).unwrap().strategy.unwrap();
    assert_eq!(t.properties.mintick, 0.01);
    (t.trades[0].entry.price, t.trades[0].exit.as_ref().map(|e| (e.bar, (e.price * 1e6).round() / 1e6)))
}

/// A trailing stop along a bar's path, as TradingView's broker emulator goes through it: it starts, follows and fills in
/// the same bar.
#[test]
fn a_trailing_stop_follows_the_price_inside_the_bar() {
    let trail = "trail_points=100, trail_offset=50";
    // Up first: it starts at 101, is at 101.50 when the price turns at 102, and is met on the way down to 97.
    assert_eq!(left_at("strategy.long", trail, &[(100.0, 102.0, 97.0, 99.0)]), (100.0, Some((1, 101.5))));
    // Down first: 97 is before it started. Then up to 103, and back to the close through 102.50.
    assert_eq!(left_at("strategy.long", trail, &[(100.0, 103.0, 98.0, 101.0)]), (100.0, Some((1, 102.5))));
    // The same, closing over the stop: it holds, and the next bar goes down to it.
    assert_eq!(left_at("strategy.long", trail, &[(100.0, 103.0, 98.0, 102.8), (102.8, 102.9, 102.0, 102.2)]), (100.0, Some((2, 102.5))));
    // It does not go back with the price, and starts only where it was told to.
    assert_eq!(left_at("strategy.long", trail, &[(100.0, 100.9, 98.0, 99.0), (99.0, 100.99, 98.0, 98.5)]).1, None);
    assert_eq!(left_at("strategy.long", trail, &[(100.0, 103.0, 99.0, 102.6), (102.6, 102.7, 102.55, 102.6), (102.6, 102.6, 102.4, 102.6)]).1, Some((3, 102.5)));
    // A gap past it: at the open. A gap up starts it there.
    assert_eq!(left_at("strategy.long", trail, &[(100.0, 103.0, 99.0, 102.8), (101.0, 101.5, 100.5, 101.2)]).1, Some((2, 101.0)));
    assert_eq!(left_at("strategy.long", trail, &[(100.0, 100.5, 99.5, 100.2), (104.0, 104.1, 103.0, 103.2)]).1, Some((2, 103.6)));
    // Short, the other way round.
    assert_eq!(left_at("strategy.short", trail, &[(100.0, 103.0, 98.0, 101.0)]), (100.0, Some((1, 98.5))));
    assert_eq!(left_at("strategy.short", trail, &[(100.0, 102.0, 97.0, 99.0)]), (100.0, Some((1, 97.5))));
    // From a price; and with both, from the one reached first.
    assert_eq!(left_at("strategy.long", "trail_price=101.5, trail_offset=50", &[(100.0, 101.4, 98.9, 99.0), (99.0, 101.6, 98.5, 100.0)]).1, Some((2, 101.1)));
    assert_eq!(left_at("strategy.long", "trail_price=105, trail_points=100, trail_offset=50", &[(100.0, 102.0, 97.0, 99.0)]).1, Some((1, 101.5)));
    // Nothing behind the price: it fills where it starts, not at the top of the bar.
    assert_eq!(left_at("strategy.long", "trail_points=100, trail_offset=0", &[(100.0, 102.0, 97.0, 99.0)]).1, Some((1, 101.0)));
}

/// Several ways out of one trade: along the bar's path the first reached fills, and the others go with it.
#[test]
fn the_first_exit_reached_in_a_bar_is_the_one() {
    let all = "limit=102.5, stop=99, trail_points=100, trail_offset=50";
    // Up to 102 and back: the trailing stop. Up to 103: the limit. Down first: the stop.
    assert_eq!(left_at("strategy.long", all, &[(100.0, 102.0, 97.0, 99.0)]).1, Some((1, 101.5)));
    assert_eq!(left_at("strategy.long", all, &[(100.0, 103.0, 96.0, 99.0)]).1, Some((1, 102.5)));
    assert_eq!(left_at("strategy.long", all, &[(100.0, 103.0, 98.5, 101.0)]).1, Some((1, 99.0)));
    // A stop closer than the trailing one is the one that counts.
    assert_eq!(left_at("strategy.long", "stop=101.8, trail_points=200, trail_offset=250", &[(102.0, 104.0, 99.0, 100.0)]), (102.0, Some((1, 101.8))));
    // As a price and in ticks: the one reached first (v6), either way round.
    assert_eq!(left_at("strategy.long", "limit=104, profit=100, stop=95, loss=200", &[(100.0, 103.0, 96.0, 99.0)]).1, Some((1, 101.0)));
    assert_eq!(left_at("strategy.long", "limit=104, profit=100, stop=95, loss=200", &[(100.0, 100.5, 94.0, 99.0)]).1, Some((1, 98.0)));
    // Entered inside the bar: what came before the entry counts for nothing. Entered at 101 on the way up, after the low.
    assert_eq!(left_at("strategy.long, stop=101", "stop=99", &[(100.0, 103.0, 98.0, 102.0)]), (101.0, None));
    // A buy at 101 or better once 101 is reached, up to 101.50: it is had at 101.
    assert_eq!(left_at("strategy.long, stop=101, limit=101.5", "stop=90", &[(100.0, 103.0, 98.0, 102.0)]).0, 101.0);
    // Before v6 the price went before the ticks.
    let old = "//@version=5\nstrategy(\"x\")\nif bar_index == 0\n    strategy.entry(\"E\", strategy.long)\n    strategy.exit(\"X\", \"E\", limit=102, profit=100)";
    let t = run(old, &ohlc(&[(100.0, 100.01, 99.99, 100.0), (100.0, 103.0, 96.0, 99.0)])).unwrap().strategy.unwrap();
    assert_eq!(t.trades[0].exit.as_ref().unwrap().price, 102.0);
}

/// Half of one share cannot be sold: nothing is, and no trade of nothing is told of.
#[test]
fn an_exit_of_less_than_a_share_closes_nothing() {
    let script = "strategy(\"x\")\nif bar_index == 0\n    strategy.entry(\"E\", strategy.long)\n    strategy.exit(\"X\", \"E\", qty_percent=50, limit=101)";
    let t = run_with(script, &ohlc(&[(100.0, 100.0, 100.0, 100.0), (100.0, 102.0, 99.0, 101.0)]), Context { whole_units: true, ..Context::default() }).unwrap().strategy.unwrap();
    assert_eq!((t.trades.len(), t.trades[0].exit.is_none(), t.trades[0].qty), (1, true, 1.0));
}

/// The most a trade stood in profit and in loss is from its entry to its exit, along the path between them.
#[test]
fn a_trades_best_and_worst_are_of_the_time_it_was_open() {
    let b = ohlc(&[(100.0, 100.01, 99.99, 100.0), (100.0, 103.0, 98.0, 102.0)]);
    let t = run("strategy(\"x\")\nif bar_index == 0\n    strategy.entry(\"E\", strategy.long, stop=101)", &b).unwrap().strategy.unwrap();
    assert_eq!((t.trades[0].runup, t.trades[0].drawdown), (2.0, 0.0), "the low of 98 was before it was entered at 101");
    assert_eq!(t.figures.max_drawdown, 1.0, "from 103 back to the close at 102");
    let b = ohlc(&[(100.0, 100.01, 99.99, 100.0), (100.0, 103.0, 96.0, 99.0)]);
    let t = run("strategy(\"x\")\nif bar_index == 0\n    strategy.entry(\"E\", strategy.long)\n    strategy.exit(\"X\", \"E\", limit=102)", &b).unwrap().strategy.unwrap();
    assert_eq!((t.trades[0].profit, t.trades[0].runup, t.trades[0].drawdown), (2.0, 2.0, 0.0), "gone at 102, before the low of 96");
}

/// A trailing stop that could never act is said to be one.
#[test]
fn half_a_trailing_stop_is_a_mistake() {
    for half in ["trail_offset=50", "trail_points=100", "trail_price=101"] {
        let e = run(&format!("strategy(\"x\")\nstrategy.entry(\"E\", strategy.long)\nstrategy.exit(\"X\", \"E\", {half})"), &bars(&[1.0, 2.0, 3.0])).unwrap_err();
        assert!(e.message.contains("trail_offset with trail_price or trail_points"), "{e}");
    }
}

/// The step read from candles whose instrument is not known is not made coarser by a high price.
#[test]
fn a_high_price_does_not_hide_its_hundredths() {
    assert_eq!(backtest::mintick(&bars(&[87_000.01, 87_123.45])), 0.01);
    assert_eq!(backtest::mintick(&bars(&[0.0712345, 0.07])), 0.0000001);
    assert_eq!(backtest::mintick(&bars(&[3.0, 4.0])), 1.0);
}

#[test]
fn several_values_at_once_are_taken_apart_and_an_input_has_its_choices() {
    let b: Vec<Candle> = (0..60).map(|i| Candle { t: i * 60_000, o: 10.0, h: 12.0 + (i % 7) as f64, l: 9.0, c: 10.0 + (i % 5) as f64, v: 100.0 }).collect();
    let ran = run(
        "indicator(\"x\")\nkind = input.string(\"fast\", \"Kind\", options=[\"fast\", \"slow\"])\nn = input.int(5, options=[5, 10])\n[line, signal, rest] = ta.macd(close, n, 20, 9)\nplot(line, style=plot.style_columns, linewidth=3)\nplot(signal, offset=2)",
        &b,
    )
    .unwrap();
    assert_eq!((ran.plots[0].style.as_str(), ran.plots[0].width, ran.plots[1].style.as_str()), ("columns", 3, "line"));
    assert_eq!((ran.inputs[0].options.len(), ran.inputs[1].name.as_str()), (2, "n"), "an input without a title is called as the script calls it");
    // Moved two bars on: what was at a bar is two later.
    let plain = run("indicator(\"x\")\n[line, signal, rest] = ta.macd(close, 5, 20, 9)\nplot(signal)", &b).unwrap();
    assert_eq!(ran.plots[1].values[59], plain.plots[0].values[57]);
    for (source, said) in [
        ("[a, b] = ta.macd(close, 12, 26, 9)\nplot(a)", "2 names are given here, and there are 3 values"),
        ("[a, b] = ta.sma(close, 3)\nplot(a)", "only ta.macd, ta.bb"),
        ("plot(ta.macd(close, 12, 26, 9))", "take them apart first"),
        ("x = [1, 2]\nplot(close)", "a list is only for an input's options"),
        ("x = input.symbol(\"A\")\nplot(close)", "input.symbol is not in Demido's engine"),
    ] {
        let e = run(source, &b).unwrap_err();
        assert!(e.message.contains(said), "{source}: {e}");
    }
}
