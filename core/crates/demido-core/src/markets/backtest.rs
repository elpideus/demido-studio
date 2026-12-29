//! Backtesting a Pine `strategy(…)` (DECISIONS M25, M26; research note 63): a broker of Demido's own that fills a
//! strategy's orders on the chart's candles as TradingView's broker emulator does by default, and works out the
//! figures its strategy tester shows. It places no order anywhere: it is arithmetic on past prices.
//!
//! The engine (`pine.rs`) works a whole series at a time. What a strategy reads of its own position
//! (`strategy.position_size`, `strategy.equity` and the like) changes as orders fill, so every value that reads it is
//! kept as a [`D`]: a small expression over series already worked out and the position's figures, worked out here bar
//! by bar, with what was filled by then.
//!
//! How orders fill (TradingView's defaults, read in its manual): the script runs at each bar's close; a market order
//! fills at the next bar's open (at this close with `process_orders_on_close`); inside a bar the price goes open, high,
//! low, close when the open is nearer the high, otherwise open, low, high, close, with no gap inside a bar; a limit or
//! stop passed in the gap between two bars fills at the next open. A trailing stop starts where the price reaches its
//! `trail_price` or `trail_points`, follows the best price at `trail_offset` ticks along that same path, and never goes
//! back; of a stop, a loss and a trailing stop of one exit, the first reached fills and the others go with it. An entry
//! the other way reverses the position; `pyramiding` caps the entries in one direction; trades close first in, first out.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use serde::Serialize;
use utoipa::ToSchema;

use super::Candle;

/// What a strategy reads of its own position, as TradingView's `strategy.*` variables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum St {
    PositionSize,
    AvgPrice,
    Equity,
    NetProfit,
    OpenProfit,
    OpenTrades,
    ClosedTrades,
    WinTrades,
    LossTrades,
    EvenTrades,
    GrossProfit,
    GrossLoss,
    MaxDrawdown,
    MaxRunup,
}

const STATES: usize = 14;

impl St {
    pub fn named(name: &str) -> Option<St> {
        Some(match name {
            "strategy.position_size" => St::PositionSize,
            "strategy.position_avg_price" => St::AvgPrice,
            "strategy.equity" => St::Equity,
            "strategy.netprofit" => St::NetProfit,
            "strategy.openprofit" => St::OpenProfit,
            "strategy.opentrades" => St::OpenTrades,
            "strategy.closedtrades" => St::ClosedTrades,
            "strategy.wintrades" => St::WinTrades,
            "strategy.losstrades" => St::LossTrades,
            "strategy.eventrades" => St::EvenTrades,
            "strategy.grossprofit" => St::GrossProfit,
            "strategy.grossloss" => St::GrossLoss,
            "strategy.max_drawdown" => St::MaxDrawdown,
            "strategy.max_runup" => St::MaxRunup,
            _ => return None,
        })
    }
}

/// The position's figures at a bar's close, after what filled in it.
#[derive(Clone, Copy, Debug)]
pub struct Now([f64; STATES]);

/// A value worked out bar by bar, because it reads the position.
#[derive(Debug)]
pub enum D {
    Pre(Rc<Vec<f64>>),
    Num(f64),
    State(St),
    Un(&'static str, Rc<D>),
    Bin(&'static str, Rc<D>, Rc<D>),
    If(Rc<D>, Rc<D>, Rc<D>),
    Back(Rc<D>, usize),
    F1(fn(f64) -> f64, Rc<D>),
    F2(fn(f64, f64) -> f64, Rc<D>, Rc<D>),
    Nz(Rc<D>, f64),
    IsNa(Rc<D>),
    /// A `var` given `value` where `when` holds, keeping its last value elsewhere; worked out once a bar, in order.
    Carry {
        when: Rc<D>,
        value: Rc<D>,
        init: f64,
        memo: RefCell<Vec<f64>>,
    },
}

/// Pine's operators on two numbers; a comparison or `and`/`or` gives 1 or 0.
pub fn op(op: &str, x: f64, y: f64) -> f64 {
    match op {
        "+" => x + y,
        "-" => x - y,
        "*" => x * y,
        "/" => x / y,
        "%" => x % y,
        "==" => ((x - y).abs() < 1e-12) as u8 as f64,
        "!=" => ((x - y).abs() >= 1e-12) as u8 as f64,
        "<" => (x < y) as u8 as f64,
        ">" => (x > y) as u8 as f64,
        "<=" => (x <= y) as u8 as f64,
        ">=" => (x >= y) as u8 as f64,
        "and" => (x != 0.0 && !x.is_nan() && y != 0.0 && !y.is_nan()) as u8 as f64,
        _ => ((x != 0.0 && !x.is_nan()) || (y != 0.0 && !y.is_nan())) as u8 as f64,
    }
}

impl D {
    /// Its value at bar `i`, with the position's figures `hist[j]` at the close of each bar up to `i`.
    pub fn at(&self, i: usize, hist: &[Now]) -> f64 {
        match self {
            D::Pre(s) => s.get(i).copied().unwrap_or(f64::NAN),
            D::Num(x) => *x,
            D::State(s) => hist.get(i).map_or(f64::NAN, |n| n.0[*s as usize]),
            D::Un(o, x) => {
                let v = x.at(i, hist);
                if *o == "-" { -v } else { (v == 0.0 || v.is_nan()) as u8 as f64 }
            }
            D::Bin(o, a, b) => op(o, a.at(i, hist), b.at(i, hist)),
            D::If(c, a, b) => {
                let c = c.at(i, hist);
                if c != 0.0 && !c.is_nan() { a.at(i, hist) } else { b.at(i, hist) }
            }
            D::Back(x, k) => {
                if i >= *k {
                    x.at(i - k, hist)
                } else {
                    f64::NAN
                }
            }
            D::F1(f, x) => f(x.at(i, hist)),
            D::F2(f, a, b) => f(a.at(i, hist), b.at(i, hist)),
            D::Nz(x, r) => {
                let v = x.at(i, hist);
                if v.is_nan() { *r } else { v }
            }
            D::IsNa(x) => x.at(i, hist).is_nan() as u8 as f64,
            D::Carry { when, value, init, memo } => {
                if let Some(v) = memo.borrow().get(i) {
                    return *v;
                }
                let mut j = memo.borrow().len();
                while j <= i {
                    let w = when.at(j, hist);
                    let before = if j == 0 { *init } else { memo.borrow()[j - 1] };
                    let v = if w != 0.0 && !w.is_nan() { value.at(j, hist) } else { before };
                    memo.borrow_mut().push(v);
                    j += 1;
                }
                memo.borrow()[i]
            }
        }
    }
}

/// What a `strategy.*` call asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Entry,
    Order,
    Exit,
    Close,
    CloseAll,
    Cancel,
    CancelAll,
}

/// A `strategy.*` call, with the condition it is under (its `if`s, and `when` where a script still gives one).
#[derive(Clone, Debug)]
pub struct Call {
    pub kind: Kind,
    pub id: String,
    /// `strategy.exit`'s `from_entry`.
    pub from: Option<String>,
    pub long: bool,
    pub when: Rc<D>,
    pub qty: Option<Rc<D>>,
    pub qty_percent: Option<Rc<D>>,
    pub limit: Option<Rc<D>>,
    pub stop: Option<Rc<D>>,
    pub profit: Option<Rc<D>>,
    pub loss: Option<Rc<D>>,
    pub trail_price: Option<Rc<D>>,
    pub trail_points: Option<Rc<D>>,
    pub trail_offset: Option<Rc<D>>,
    pub comment: Option<String>,
}

/// The strategy's settings, from its `strategy(…)` line; TradingView's defaults where it says nothing.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Properties {
    pub initial_capital: f64,
    /// `fixed` (units), `cash` or `percent_of_equity`.
    pub qty_type: String,
    pub qty_value: f64,
    /// Entries one direction may have.
    pub pyramiding: u32,
    /// `percent`, `cash_per_contract` or `cash_per_order`.
    pub commission_type: String,
    pub commission_value: f64,
    pub slippage_ticks: f64,
    /// The smallest step of the price: the instrument's own, or read from the candles where it is not known.
    pub mintick: f64,
    pub process_orders_on_close: bool,
    /// A year, in percent, for the Sharpe and Sortino ratios.
    pub risk_free_rate: f64,
    /// Quantities in whole units (stocks), or to eight places.
    pub whole_units: bool,
}

impl Default for Properties {
    fn default() -> Self {
        Properties {
            initial_capital: 1_000_000.0,
            qty_type: "fixed".into(),
            qty_value: 1.0,
            pyramiding: 1,
            commission_type: "percent".into(),
            commission_value: 0.0,
            slippage_ticks: 0.0,
            mintick: 0.01,
            process_orders_on_close: false,
            risk_free_rate: 2.0,
            whole_units: false,
        }
    }
}

/// One side of a trade.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Fill {
    /// The candle it filled in, from 0.
    pub bar: usize,
    pub time: i64,
    pub price: f64,
    /// The order's id, or its comment.
    pub signal: String,
}

/// A trade: an entry and, once closed, its exit.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Trade {
    pub n: u32,
    pub long: bool,
    pub entry: Fill,
    /// None while it is still open at the last candle.
    pub exit: Option<Fill>,
    pub qty: f64,
    /// After commission; for an open trade, at the last close.
    pub profit: f64,
    pub profit_pct: f64,
    /// The most it stood in profit, and in loss, while open.
    pub runup: f64,
    pub drawdown: f64,
    /// The net profit of the closed trades up to this one.
    pub cumulative: f64,
    pub bars: u32,
}

/// The figures TradingView's strategy tester shows, worked out the same way where it says how.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
pub struct Figures {
    pub net_profit: f64,
    pub net_profit_pct: f64,
    pub gross_profit: f64,
    pub gross_loss: f64,
    /// Gross profit over gross loss; none without a losing trade.
    pub profit_factor: Option<f64>,
    pub closed_trades: u32,
    pub winning: u32,
    pub losing: u32,
    pub even: u32,
    pub percent_profitable: Option<f64>,
    pub avg_trade: Option<f64>,
    pub avg_trade_pct: Option<f64>,
    pub avg_win: Option<f64>,
    pub avg_loss: Option<f64>,
    pub ratio_win_loss: Option<f64>,
    pub largest_win: f64,
    pub largest_loss: f64,
    /// The largest fall of the equity from a peak, inside bars too.
    pub max_drawdown: f64,
    pub max_drawdown_pct: f64,
    pub max_runup: f64,
    pub max_runup_pct: f64,
    /// Buying with the whole capital at the first candle's open, and holding to the last close.
    pub buy_hold: f64,
    pub buy_hold_pct: f64,
    pub commission: f64,
    pub open_profit: f64,
    pub open_trades: u32,
    /// From monthly returns, against the risk-free rate; none under two months.
    pub sharpe: Option<f64>,
    pub sortino: Option<f64>,
    pub avg_bars: Option<f64>,
    pub long_trades: u32,
    pub long_net: f64,
    pub short_trades: u32,
    pub short_net: f64,
}

/// What a backtest gave.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Backtest {
    pub properties: Properties,
    pub figures: Figures,
    /// The equity at each candle's close.
    pub equity: Vec<f64>,
    /// Buy and hold's, the same way.
    pub buy_hold: Vec<f64>,
    pub trades: Vec<Trade>,
    /// What the broker did not do, and why (an entry past `pyramiding`, an order too small).
    pub notes: Vec<String>,
}

struct Open {
    key: u64,
    entry_id: String,
    long: bool,
    qty: f64,
    price: f64,
    bar: usize,
    time: i64,
    signal: String,
    /// Entry commission still owed by what is left of the trade.
    commission: f64,
    best: f64,
    worst: f64,
}

#[derive(Clone)]
struct Pending {
    id: String,
    long: bool,
    qty: f64,
    limit: Option<f64>,
    stop: Option<f64>,
    /// A stop-limit's stop was reached: it is a limit now.
    armed: bool,
    signal: String,
    /// `strategy.entry` (reverses, counts against pyramiding) or `strategy.order`.
    entry: bool,
}

#[derive(Clone)]
struct Exit {
    id: String,
    from: Option<String>,
    qty: Option<f64>,
    qty_percent: Option<f64>,
    limit: Option<f64>,
    stop: Option<f64>,
    profit: Option<f64>,
    loss: Option<f64>,
    trail_price: Option<f64>,
    trail_points: Option<f64>,
    trail_offset: Option<f64>,
    signal: String,
    covered: bool,
}

impl Exit {
    fn is_for(&self, t: &Open) -> bool {
        self.from.as_ref().is_none_or(|f| &t.entry_id == f)
    }
}

/// A trailing stop that has started: its exit, the trade by its key, and the best price since.
struct Trail {
    exit: String,
    key: u64,
    best: f64,
}

#[derive(Clone)]
enum Market {
    Entry(Pending),
    Close { id: Option<String>, qty: Option<f64>, qty_percent: Option<f64>, signal: String },
}

/// A price order that can fill along a bar's path.
#[derive(Clone, Copy, Debug)]
enum Hit {
    /// A pending entry, by its place in the list, as a limit (true) or a stop.
    Entry(usize, bool),
    /// An exit's take-profit (true) or stop, for an open trade by its key.
    Exit(usize, u64, bool),
}

/// Where a price order fills: once the price is at its level or over it (`up`: a buy stop, a sell limit), or at its
/// level or under it (a buy limit, a sell stop).
#[derive(Clone, Copy, Debug)]
struct Reach {
    hit: Hit,
    level: f64,
    up: bool,
}

/// Whether a price that goes from `a` to `b` comes to `level`, on the way up or on the way down.
fn comes_to(level: f64, up: bool, a: f64, b: f64) -> bool {
    if up { level >= a && level <= b } else { level <= a && level >= b }
}

/// Of two levels where either may be left out, the higher or the lower.
fn of_two(a: Option<f64>, b: Option<f64>, higher: bool) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(if higher { a.max(b) } else { a.min(b) }),
        (a, b) => a.or(b),
    }
}

struct Broker<'a> {
    bars: &'a [Candle],
    p: Properties,
    open: Vec<Open>,
    pending: Vec<Pending>,
    exits: Vec<Exit>,
    market: Vec<Market>,
    trades: Vec<Trade>,
    done: HashSet<(String, u64)>,
    trails: Vec<Trail>,
    next_key: u64,
    net: f64,
    gross_profit: f64,
    gross_loss: f64,
    commission: f64,
    wins: u32,
    losses: u32,
    evens: u32,
    max_dd: f64,
    max_dd_pct: f64,
    max_ru: f64,
    max_ru_pct: f64,
    peak: f64,
    trough: f64,
    notes: Vec<String>,
}

fn round_qty(q: f64, whole: bool) -> f64 {
    if whole { q.floor() } else { (q * 1e8).floor() / 1e8 }
}

/// The smallest step the candles' prices are written in: 1, 0.1, … down to 0.00000001. A guess, for candles whose
/// instrument is not known: prices adjusted for a dividend are written in finer steps than they were traded in.
pub fn mintick(bars: &[Candle]) -> f64 {
    let mut places = 0i32;
    for c in bars.iter().rev().take(500) {
        for v in [c.o, c.h, c.l, c.c] {
            if !v.is_finite() {
                continue;
            }
            let mut k = 0;
            while k < 8 {
                let s = v * 10f64.powi(k);
                // Only what a number read from its decimals is off by: Bitcoin at 87,000.01 is in hundredths.
                if (s - s.round()).abs() <= 1e-11 * s.abs().max(1.0) {
                    break;
                }
                k += 1;
            }
            places = places.max(k);
        }
    }
    10f64.powi(-places)
}

impl Broker<'_> {
    fn position(&self) -> f64 {
        self.open.iter().map(|t| if t.long { t.qty } else { -t.qty }).sum()
    }

    fn fee(&self, qty: f64, price: f64) -> f64 {
        match self.p.commission_type.as_str() {
            "cash_per_contract" => qty * self.p.commission_value,
            "cash_per_order" => self.p.commission_value,
            _ => qty * price * self.p.commission_value / 100.0,
        }
    }

    fn slip(&self, long: bool, price: f64) -> f64 {
        let s = self.p.slippage_ticks * self.p.mintick;
        if long { price + s } else { price - s }
    }

    /// Closes `qty` of the open trade at `k` (all of it when `qty` covers it).
    fn close_part(&mut self, k: usize, qty: f64, price: f64, bar: usize, signal: &str, fee: f64) {
        let t = &mut self.open[k];
        let qty = qty.min(t.qty);
        let share = if t.qty > 0.0 { qty / t.qty } else { 1.0 };
        let entry_fee = t.commission * share;
        t.commission -= entry_fee;
        let dir = if t.long { 1.0 } else { -1.0 };
        let profit = dir * (price - t.price) * qty - entry_fee - fee;
        let runup = (dir * (if t.long { t.best } else { t.worst } - t.price) * qty).max(0.0);
        let drawdown = (dir * (if t.long { t.worst } else { t.best } - t.price) * qty).min(0.0);
        let trade = Trade {
            n: 0,
            long: t.long,
            entry: Fill { bar: t.bar, time: t.time, price: t.price, signal: t.signal.clone() },
            exit: Some(Fill { bar, time: self.bars[bar].t, price, signal: signal.to_string() }),
            qty,
            profit,
            profit_pct: profit / (t.price * qty) * 100.0,
            runup,
            drawdown,
            cumulative: 0.0,
            bars: (bar - t.bar) as u32,
        };
        t.qty -= qty;
        if t.qty <= 1e-12 {
            self.open.remove(k);
        }
        self.commission += fee + entry_fee;
        self.net += profit;
        if profit > 1e-9 {
            self.gross_profit += profit;
            self.wins += 1;
        } else if profit < -1e-9 {
            self.gross_loss += -profit;
            self.losses += 1;
        } else {
            self.evens += 1;
        }
        self.trades.push(trade);
    }

    /// Closes trades first in, first out, `qty` in all (or every one picked), at `price`.
    fn close_fifo(&mut self, pick: &dyn Fn(&Open) -> bool, qty: Option<f64>, price: f64, bar: usize, signal: &str) {
        let mut left = qty.unwrap_or(f64::INFINITY);
        let held: f64 = self.open.iter().filter(|t| pick(t)).map(|t| t.qty).sum();
        let total = held.min(left);
        if total <= 0.0 {
            return;
        }
        let order_fee = self.fee(total, price);
        let mut k = 0;
        while k < self.open.len() && left > 1e-12 {
            if !pick(&self.open[k]) {
                k += 1;
                continue;
            }
            let q = self.open[k].qty.min(left);
            let fee = order_fee * q / total;
            let before = self.open.len();
            self.close_part(k, q, price, bar, signal, fee);
            left -= q;
            if self.open.len() == before {
                k += 1;
            }
        }
    }

    fn open_trade(&mut self, long: bool, qty: f64, price: f64, bar: usize, id: &str, signal: &str) {
        if qty <= 0.0 {
            return;
        }
        let fee = self.fee(qty, price);
        self.next_key += 1;
        self.open.push(Open { key: self.next_key, entry_id: id.to_string(), long, qty, price, bar, time: self.bars[bar].t, signal: signal.to_string(), commission: fee, best: price, worst: price });
    }

    /// Fills an entry (or `strategy.order`) at `price`.
    fn fill_entry(&mut self, o: &Pending, price: f64, bar: usize) {
        let pos = self.position();
        let opposite = (o.long && pos < 0.0) || (!o.long && pos > 0.0);
        if o.entry {
            if opposite {
                // A reversal: the position the other way closes, and the new one opens.
                self.close_fifo(&|_| true, None, price, bar, &o.signal);
            } else {
                let same = self.open.iter().filter(|t| t.long == o.long).map(|t| t.entry_id.clone()).collect::<Vec<_>>();
                if !same.is_empty() && same.len() as u32 >= self.p.pyramiding {
                    if self.notes.len() < 20 {
                        self.notes.push(format!(
                            "{}: \"{}\" was not filled on {}: {} {} open already, and pyramiding allows {}.",
                            self.bars[bar].t,
                            o.id,
                            bar,
                            same.len(),
                            if same.len() == 1 { "entry is" } else { "entries are" },
                            self.p.pyramiding
                        ));
                    }
                    return;
                }
            }
            self.open_trade(o.long, o.qty, price, bar, &o.id, &o.signal);
        } else {
            // `strategy.order`: it takes from a position the other way first, then opens with what is left.
            let mut left = o.qty;
            if opposite {
                let held = pos.abs();
                let q = left.min(held);
                self.close_fifo(&|_| true, Some(q), price, bar, &o.signal);
                left -= q;
            }
            self.open_trade(o.long, left, price, bar, &o.id, &o.signal);
        }
    }

    fn fill_market(&mut self, bar: usize, price: f64) {
        let orders = std::mem::take(&mut self.market);
        for m in orders {
            match m {
                Market::Entry(o) => {
                    let at = self.slip(o.long, price);
                    self.fill_entry(&o, at, bar);
                }
                Market::Close { id, qty, qty_percent, signal } => {
                    let pick = |t: &Open| id.as_ref().is_none_or(|i| &t.entry_id == i);
                    let held: f64 = self.open.iter().filter(|t| pick(t)).map(|t| t.qty).sum();
                    if held <= 0.0 {
                        continue;
                    }
                    let long = self.open.iter().find(|t| pick(t)).is_some_and(|t| t.long);
                    let at = self.slip(!long, price);
                    let q = qty.or(qty_percent.map(|p| round_qty(held * p / 100.0, self.p.whole_units))).unwrap_or(held);
                    self.close_fifo(&pick, Some(q), at, bar, &signal);
                }
            }
        }
    }

    /// The take-profit and stop of an exit for one trade, worked out from its entry where given in ticks. Given both
    /// ways, the one the price is expected to reach first; a trailing stop that has started counts as a stop.
    fn levels(&self, x: &Exit, t: &Open) -> (Option<f64>, Option<f64>) {
        let dir = if t.long { 1.0 } else { -1.0 };
        let tick = self.p.mintick;
        let tp = of_two(x.limit, x.profit.map(|p| t.price + dir * p * tick), !t.long);
        let sl = of_two(x.stop, x.loss.map(|l| t.price - dir * l * tick), t.long);
        let trailing = self.trail(x, t).zip(x.trail_offset).map(|(best, offset)| best - dir * offset.max(0.0) * tick);
        (tp, of_two(sl, trailing, t.long))
    }

    /// The best price since an exit's trailing stop started for a trade.
    fn trail(&self, x: &Exit, t: &Open) -> Option<f64> {
        self.trails.iter().find(|r| r.key == t.key && r.exit == x.id).map(|r| r.best)
    }

    /// Where an exit's trailing stop starts for a trade: `trail_price`, or `trail_points` from its entry; of both, the
    /// one the price is expected to reach first.
    fn trail_start(&self, x: &Exit, t: &Open) -> Option<f64> {
        x.trail_offset?;
        let dir = if t.long { 1.0 } else { -1.0 };
        of_two(x.trail_price, x.trail_points.map(|p| t.price + dir * p * self.p.mintick), !t.long)
    }

    /// The exits still to fill, each with an open trade it is for.
    fn exits_open(&self) -> impl Iterator<Item = (usize, &Exit, &Open)> {
        self.exits.iter().enumerate().flat_map(move |(k, x)| self.open.iter().filter(move |t| x.is_for(t) && !self.done.contains(&(x.id.clone(), t.key))).map(move |t| (k, x, t)))
    }

    /// The price orders that can fill now, each with the price that fills it.
    fn hits(&self) -> Vec<Reach> {
        let mut out = Vec::new();
        for (k, o) in self.pending.iter().enumerate() {
            if let Some(level) = o.stop
                && !o.armed
            {
                out.push(Reach { hit: Hit::Entry(k, false), level, up: o.long });
            } else if let Some(level) = o.limit {
                out.push(Reach { hit: Hit::Entry(k, true), level, up: !o.long });
            }
        }
        for (k, x, t) in self.exits_open() {
            let (tp, sl) = self.levels(x, t);
            if let Some(level) = tp {
                out.push(Reach { hit: Hit::Exit(k, t.key, true), level, up: t.long });
            }
            if let Some(level) = sl {
                out.push(Reach { hit: Hit::Exit(k, t.key, false), level, up: !t.long });
            }
        }
        out
    }

    /// The price is here now: the best and worst of each open trade, the trailing stops it starts or takes along, and
    /// how far the equity is from its highest and its lowest.
    fn see(&mut self, price: f64) {
        for t in &mut self.open {
            t.best = t.best.max(price);
            t.worst = t.worst.min(price);
        }
        let mut started = Vec::new();
        for (_, x, t) in self.exits_open() {
            let reached = |start: f64| if t.long { price >= start } else { price <= start };
            if self.trail(x, t).is_none() && self.trail_start(x, t).is_some_and(reached) {
                started.push(Trail { exit: x.id.clone(), key: t.key, best: price });
            }
        }
        self.trails.append(&mut started);
        for r in &mut self.trails {
            if let Some(t) = self.open.iter().find(|t| t.key == r.key) {
                r.best = if t.long { r.best.max(price) } else { r.best.min(price) };
            }
        }
        let equity = self.p.initial_capital + self.net + self.open_profit(price);
        self.peak = self.peak.max(equity);
        self.trough = self.trough.min(equity);
        if self.peak - equity > self.max_dd {
            self.max_dd = self.peak - equity;
            self.max_dd_pct = if self.peak > 0.0 { self.max_dd / self.peak * 100.0 } else { 0.0 };
        }
        if equity - self.trough > self.max_ru {
            self.max_ru = equity - self.trough;
            self.max_ru_pct = if self.trough > 0.0 { self.max_ru / self.trough * 100.0 } else { 0.0 };
        }
    }

    /// Follows the price along one piece of a bar's path, and fills what it meets, nearest first.
    fn walk(&mut self, bar: usize, a: f64, b: f64) {
        let mut from = a;
        // Each turn fills an order, or starts a trailing stop: it ends when none is left before `b`.
        loop {
            self.fill_passed(bar, from);
            let mut next: Option<(f64, Option<Hit>)> = None;
            let mut nearest = |level: f64, up: bool, hit: Option<Hit>| {
                if comes_to(level, up, from, b) && next.is_none_or(|(l, _)| (level - from).abs() < (l - from).abs()) {
                    next = Some((level, hit));
                }
            };
            for r in self.hits() {
                nearest(r.level, r.up, Some(r.hit));
            }
            for (_, x, t) in self.exits_open() {
                if self.trail(x, t).is_none()
                    && let Some(start) = self.trail_start(x, t)
                {
                    nearest(start, t.long, None);
                }
            }
            let Some((level, hit)) = next else { break };
            self.see(level);
            if let Some(hit) = hit {
                self.fill_hit(hit, level, bar);
            }
            from = level;
        }
        self.see(b);
    }

    /// Fills what the price is already past, at the price there is: at a bar's open after a gap, or in a bar for an exit
    /// whose trade has just been opened.
    fn fill_passed(&mut self, bar: usize, price: f64) {
        loop {
            self.see(price);
            let Some(r) = self.hits().into_iter().find(|r| if r.up { price >= r.level } else { price <= r.level }) else { return };
            self.fill_hit(r.hit, price, bar);
        }
    }

    fn fill_hit(&mut self, hit: Hit, level: f64, bar: usize) {
        match hit {
            Hit::Entry(k, limit) => {
                let o = self.pending[k].clone();
                if !limit && o.limit.is_some() {
                    // A stop-limit's stop: a limit from now on.
                    self.pending[k].armed = true;
                    return;
                }
                self.pending.remove(k);
                let at = if limit { level } else { self.slip(o.long, level) };
                self.fill_entry(&o, at, bar);
            }
            Hit::Exit(x, key, tp) => {
                let exit = self.exits[x].clone();
                let Some(k) = self.open.iter().position(|t| t.key == key) else { return };
                let long = self.open[k].long;
                let at = if tp { level } else { self.slip(!long, level) };
                let held = self.open[k].qty;
                let q = exit.qty.or(exit.qty_percent.map(|p| round_qty(held * p / 100.0, self.p.whole_units))).unwrap_or(held).min(held);
                self.done.insert((exit.id.clone(), key));
                self.exits[x].covered = true;
                if q <= 0.0 {
                    // Half of one share is none.
                    return;
                }
                let fee = self.fee(q, at);
                self.close_part(k, q, at, bar, &exit.signal, fee);
            }
        }
    }

    fn open_profit(&self, price: f64) -> f64 {
        self.open.iter().map(|t| (if t.long { 1.0 } else { -1.0 }) * (price - t.price) * t.qty).sum()
    }

    fn now(&self, c: &Candle) -> Now {
        let pos = self.position();
        let held: f64 = self.open.iter().map(|t| t.qty).sum();
        let avg = if held > 0.0 { self.open.iter().map(|t| t.price * t.qty).sum::<f64>() / held } else { f64::NAN };
        let open_profit = self.open_profit(c.c);
        let equity = self.p.initial_capital + self.net + open_profit;
        let mut v = [0.0; STATES];
        v[St::PositionSize as usize] = pos;
        v[St::AvgPrice as usize] = avg;
        v[St::Equity as usize] = equity;
        v[St::NetProfit as usize] = self.net;
        v[St::OpenProfit as usize] = open_profit;
        v[St::OpenTrades as usize] = self.open.len() as f64;
        v[St::ClosedTrades as usize] = self.trades.len() as f64;
        v[St::WinTrades as usize] = self.wins as f64;
        v[St::LossTrades as usize] = self.losses as f64;
        v[St::EvenTrades as usize] = self.evens as f64;
        v[St::GrossProfit as usize] = self.gross_profit;
        v[St::GrossLoss as usize] = self.gross_loss;
        v[St::MaxDrawdown as usize] = self.max_dd;
        v[St::MaxRunup as usize] = self.max_ru;
        Now(v)
    }

    /// What one call asks at bar `i`'s close.
    fn place(&mut self, c: &Call, i: usize, hist: &[Now]) {
        let num = |d: &Option<Rc<D>>| d.as_ref().map(|d| d.at(i, hist)).filter(|v| v.is_finite());
        let signal = c.comment.clone().unwrap_or_else(|| c.id.clone());
        match c.kind {
            Kind::Entry | Kind::Order => {
                let close = self.bars[i].c;
                let equity = hist[i].0[St::Equity as usize];
                let qty = match num(&c.qty) {
                    Some(q) => q,
                    None => match self.p.qty_type.as_str() {
                        "cash" => self.p.qty_value / close,
                        "percent_of_equity" => equity * self.p.qty_value / 100.0 / close,
                        _ => self.p.qty_value,
                    },
                };
                let qty = round_qty(qty, self.p.whole_units);
                if qty <= 0.0 {
                    if self.notes.len() < 20 {
                        self.notes.push(format!("\"{}\" on candle {i} was for a quantity of nothing, and was not placed.", c.id));
                    }
                    return;
                }
                let o = Pending { id: c.id.clone(), long: c.long, qty, limit: num(&c.limit), stop: num(&c.stop), armed: false, signal, entry: c.kind == Kind::Entry };
                self.pending.retain(|p| p.id != o.id);
                self.market.retain(|m| !matches!(m, Market::Entry(p) if p.id == o.id));
                if o.limit.is_none() && o.stop.is_none() {
                    self.market.push(Market::Entry(o));
                } else {
                    self.pending.push(o);
                }
            }
            Kind::Exit => {
                let x = Exit {
                    id: c.id.clone(),
                    from: c.from.clone().filter(|f| !f.is_empty()),
                    qty: num(&c.qty),
                    qty_percent: num(&c.qty_percent),
                    limit: num(&c.limit),
                    stop: num(&c.stop),
                    profit: num(&c.profit),
                    loss: num(&c.loss),
                    trail_price: num(&c.trail_price),
                    trail_points: num(&c.trail_points),
                    trail_offset: num(&c.trail_offset),
                    signal,
                    covered: false,
                };
                if x.trail_offset.is_none() {
                    self.trails.retain(|r| r.exit != x.id);
                }
                match self.exits.iter_mut().find(|e| e.id == x.id && e.from == x.from) {
                    Some(e) => {
                        let covered = e.covered;
                        *e = x;
                        e.covered = covered;
                    }
                    None => self.exits.push(x),
                }
            }
            Kind::Close => {
                if self.open.iter().any(|t| t.entry_id == c.id) {
                    self.market.push(Market::Close { id: Some(c.id.clone()), qty: num(&c.qty), qty_percent: num(&c.qty_percent), signal });
                }
            }
            Kind::CloseAll => {
                if !self.open.is_empty() {
                    self.market.push(Market::Close { id: None, qty: None, qty_percent: None, signal: c.comment.clone().unwrap_or_else(|| "Close all".into()) });
                }
            }
            Kind::Cancel => {
                self.pending.retain(|p| p.id != c.id);
                self.market.retain(|m| !matches!(m, Market::Entry(p) if p.id == c.id));
                self.exits.retain(|e| e.id != c.id);
                self.trails.retain(|r| r.exit != c.id);
            }
            Kind::CancelAll => {
                self.pending.clear();
                self.market.retain(|m| !matches!(m, Market::Entry(_)));
                self.exits.clear();
                self.trails.clear();
            }
        }
    }

    /// An exit whose trades are all closed goes with them.
    fn tidy_exits(&mut self) {
        let open = &self.open;
        for e in &mut self.exits {
            if open.iter().any(|t| e.is_for(t)) {
                e.covered = true;
            }
        }
        self.exits.retain(|e| !e.covered || open.iter().any(|t| e.is_for(t)));
        self.trails.retain(|r| open.iter().any(|t| t.key == r.key));
    }
}

/// Runs the strategy's calls over the candles: its orders, filled; its trades; its figures.
pub fn run(bars: &[Candle], calls: &[Call], p: Properties) -> (Backtest, Vec<Now>) {
    let mut b = Broker {
        bars,
        peak: p.initial_capital,
        trough: p.initial_capital,
        p,
        open: Vec::new(),
        pending: Vec::new(),
        exits: Vec::new(),
        market: Vec::new(),
        trades: Vec::new(),
        done: HashSet::new(),
        trails: Vec::new(),
        next_key: 0,
        net: 0.0,
        gross_profit: 0.0,
        gross_loss: 0.0,
        commission: 0.0,
        wins: 0,
        losses: 0,
        evens: 0,
        max_dd: 0.0,
        max_dd_pct: 0.0,
        max_ru: 0.0,
        max_ru_pct: 0.0,
        notes: Vec::new(),
    };
    let mut hist: Vec<Now> = Vec::with_capacity(bars.len());
    let mut equity = Vec::with_capacity(bars.len());
    for (i, c) in bars.iter().enumerate() {
        // What the orders placed at the last close meet in this bar.
        b.see(c.o);
        b.fill_market(i, c.o);
        let path = if (c.h - c.o) <= (c.o - c.l) { [c.o, c.h, c.l, c.c] } else { [c.o, c.l, c.h, c.c] };
        for w in path.windows(2) {
            b.walk(i, w[0], w[1]);
        }
        b.tidy_exits();
        let now = b.now(c);
        equity.push(now.0[St::Equity as usize]);
        hist.push(now);
        // The script at this bar's close.
        for call in calls {
            let v = call.when.at(i, &hist);
            if v != 0.0 && !v.is_nan() {
                b.place(call, i, &hist);
            }
        }
        if b.p.process_orders_on_close && !b.market.is_empty() {
            b.fill_market(i, c.c);
            b.see(c.c);
            b.tidy_exits();
            let now = b.now(c);
            *equity.last_mut().expect("pushed") = now.0[St::Equity as usize];
            *hist.last_mut().expect("pushed") = now;
        }
    }
    // Numbered in the order they opened; the cumulative profit in the order they closed.
    b.trades.sort_by_key(|t| (t.entry.bar, t.exit.as_ref().map_or(usize::MAX, |e| e.bar)));
    let mut by_close: Vec<usize> = (0..b.trades.len()).collect();
    by_close.sort_by_key(|k| b.trades[*k].exit.as_ref().map_or(usize::MAX, |e| e.bar));
    let mut running = 0.0;
    for k in by_close {
        running += b.trades[k].profit;
        b.trades[k].cumulative = running;
    }
    let last = bars.last().copied();
    let closed = b.trades.len();
    for t in &b.open {
        let Some(last) = last else { break };
        let dir = if t.long { 1.0 } else { -1.0 };
        let profit = dir * (last.c - t.price) * t.qty - t.commission;
        b.trades.push(Trade {
            n: 0,
            long: t.long,
            entry: Fill { bar: t.bar, time: t.time, price: t.price, signal: t.signal.clone() },
            exit: None,
            qty: t.qty,
            profit,
            profit_pct: profit / (t.price * t.qty) * 100.0,
            runup: (dir * (if t.long { t.best } else { t.worst } - t.price) * t.qty).max(0.0),
            drawdown: (dir * (if t.long { t.worst } else { t.best } - t.price) * t.qty).min(0.0),
            cumulative: running,
            bars: (bars.len() - 1 - t.bar) as u32,
        });
    }
    for (n, t) in b.trades.iter_mut().enumerate() {
        t.n = n as u32 + 1;
    }
    let figures = figures(&b, bars, &equity, closed);
    let buy_hold = match bars.first() {
        Some(first) if first.o > 0.0 => bars.iter().map(|c| b.p.initial_capital * c.c / first.o).collect(),
        _ => vec![b.p.initial_capital; bars.len()],
    };
    (Backtest { properties: b.p.clone(), figures, equity, buy_hold, trades: b.trades, notes: b.notes }, hist)
}

fn figures(b: &Broker, bars: &[Candle], equity: &[f64], closed: usize) -> Figures {
    let ic = b.p.initial_capital;
    let done = &b.trades[..closed];
    let mean = |v: &[f64]| if v.is_empty() { None } else { Some(v.iter().sum::<f64>() / v.len() as f64) };
    let wins: Vec<f64> = done.iter().filter(|t| t.profit > 1e-9).map(|t| t.profit).collect();
    let losses: Vec<f64> = done.iter().filter(|t| t.profit < -1e-9).map(|t| t.profit).collect();
    let (avg_win, avg_loss) = (mean(&wins), mean(&losses));
    let open_profit = bars.last().map_or(0.0, |c| b.open_profit(c.c));
    let buy_hold = match (bars.first(), bars.last()) {
        (Some(f), Some(l)) if f.o > 0.0 => ic * (l.c / f.o - 1.0),
        _ => 0.0,
    };
    let (sharpe, sortino) = ratios(bars, equity, ic, b.p.risk_free_rate);
    Figures {
        net_profit: b.net,
        net_profit_pct: b.net / ic * 100.0,
        gross_profit: b.gross_profit,
        gross_loss: b.gross_loss,
        profit_factor: (b.gross_loss > 1e-12).then(|| b.gross_profit / b.gross_loss),
        closed_trades: closed as u32,
        winning: b.wins,
        losing: b.losses,
        even: b.evens,
        percent_profitable: (closed > 0).then(|| b.wins as f64 / closed as f64 * 100.0),
        avg_trade: mean(&done.iter().map(|t| t.profit).collect::<Vec<_>>()),
        avg_trade_pct: mean(&done.iter().map(|t| t.profit_pct).collect::<Vec<_>>()),
        avg_win,
        avg_loss,
        ratio_win_loss: match (avg_win, avg_loss) {
            (Some(w), Some(l)) if l != 0.0 => Some(w / -l),
            _ => None,
        },
        largest_win: wins.iter().copied().fold(0.0, f64::max),
        largest_loss: losses.iter().copied().fold(0.0, f64::min),
        max_drawdown: b.max_dd,
        max_drawdown_pct: b.max_dd_pct,
        max_runup: b.max_ru,
        max_runup_pct: b.max_ru_pct,
        buy_hold,
        buy_hold_pct: buy_hold / ic * 100.0,
        commission: b.commission,
        open_profit,
        open_trades: b.open.len() as u32,
        sharpe,
        sortino,
        avg_bars: mean(&done.iter().map(|t| t.bars as f64).collect::<Vec<_>>()),
        long_trades: done.iter().filter(|t| t.long).count() as u32,
        long_net: done.iter().filter(|t| t.long).map(|t| t.profit).sum(),
        short_trades: done.iter().filter(|t| !t.long).count() as u32,
        short_net: done.iter().filter(|t| !t.long).map(|t| t.profit).sum(),
    }
}

/// Sharpe and Sortino from the equity's monthly returns (calendar months, UTC), as TradingView works them out, against
/// a risk-free rate of `rfr` percent a year.
fn ratios(bars: &[Candle], equity: &[f64], ic: f64, rfr: f64) -> (Option<f64>, Option<f64>) {
    let month = |t: i64| {
        jiff::Timestamp::from_millisecond(t).map(|t| {
            let d = t.to_zoned_datetime(jiff::tz::TimeZone::UTC);
            d.year() as i32 * 12 + d.month() as i32
        })
    };
    let mut ends: Vec<f64> = Vec::new();
    let mut last_month = None;
    for (c, e) in bars.iter().zip(equity) {
        let m = month(c.t).ok();
        if m != last_month {
            ends.push(*e);
            last_month = m;
        } else if let Some(x) = ends.last_mut() {
            *x = *e;
        }
    }
    let mut prev = ic;
    let returns: Vec<f64> = ends
        .iter()
        .map(|e| {
            let r = if prev != 0.0 { e / prev - 1.0 } else { 0.0 };
            prev = *e;
            r
        })
        .collect();
    if returns.len() < 2 {
        return (None, None);
    }
    let rf = rfr / 100.0 / 12.0;
    let n = returns.len() as f64;
    let mean = returns.iter().sum::<f64>() / n;
    let sd = (returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
    let down = (returns.iter().map(|r| (r - rf).min(0.0).powi(2)).sum::<f64>() / n).sqrt();
    ((sd > 1e-12).then(|| (mean - rf) / sd), (down > 1e-12).then(|| (mean - rf) / down))
}
