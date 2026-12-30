//! A symbol's history (DECISIONS M24; research note 63): downloaded once, kept on this computer, and only what is
//! newer (or older than what is kept) asked for afterwards. One source a symbol, so that a backtest never trades on
//! the step where two exchanges' prices meet: crypto from Coinbase alone (Kraken gives only its newest 720 candles; a
//! pair Coinbase does not trade has those, and grows from there), currencies from the central banks' daily rates, stocks
//! from Tiingo's daily prices. Written out as CSV for other programs.
//!
//! A chart that is scrolled back is given what is before its first candle from the same place (`older`, M35): what is
//! kept, and what is not asked for and kept, a page at a time.
//!
//! What is kept is known to be whole or not. Beside the candles are the stretches of time their source has answered for
//! (`market_spans`): between two of them is what was never loaded, and that is asked for; a time inside one with no
//! candle in it is one when nothing was traded, and is not asked for again. A chart and a backtest are given the newest
//! stretch, never two with a hole between them.
//!
//! A stock's day and week are adjusted for splits and dividends by its source, and all of the past is written anew at
//! each: what is kept is put on the same scale before anything is added to it (`on_one_scale`).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::catalogue::{COINBASE, Entry, KRAKEN, Source};
use super::{Candle, Candles, Markets, Turn, fresh_for, net, rates_from};
use crate::{Error, Result};

/// At most this many requests to Coinbase in one download (36,000 candles), asked four a second.
pub const COINBASE_REQUESTS: usize = 120;
const COINBASE_PAUSE: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 250 });
/// At most this many when a chart or a backtest brings a history up to now by itself; the next one goes on from there.
const COINBASE_LOOKS: usize = 24;
/// A history kept before its stretches were known has this many of its longest gaps asked about, once. The rest are
/// taken for what they nearly always are: minutes when nobody traded.
const GAPS_ASKED: usize = 20;
/// A candle may still change this long after it closed.
const SETTLES: i64 = 120_000;
/// The oldest day each source is asked for.
const COINBASE_FIRST: i64 = 1_420_070_400_000; // 2015-01-01
const ECB_FIRST: i64 = 915_408_000_000; // 1999-01-04
const BANKS_FIRST: i64 = 31_795_200_000; // 1971-01-04
const TIINGO_FIRST: i64 = 631_152_000_000; // 1990-01-01
/// A chart scrolled back is given this many candles at a time, for at most so many requests; and so many more, once,
/// where a pair's first day is looked for.
const PAGE: usize = 600;
const PAGE_REQUESTS: usize = 4;
const FIRST_DAY_REQUESTS: usize = 18;
const DAY: i64 = 86_400_000;
const WEEK: i64 = 7 * DAY;
/// A stock exchange is never closed this long: a longer gap between a stock's candles is one that was not loaded.
const LONGEST_CLOSED: i64 = 5 * DAY;
/// 1970-01-05, a Monday: weeks start there, as TradingView's do.
const MONDAY: i64 = 4 * DAY;

/// A symbol's kept history.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct History {
    pub symbol: String,
    pub interval: u32,
    /// Who gave it: `Coinbase`, `the European Central Bank`, `Tiingo`.
    pub source: String,
    pub count: usize,
    /// The first and last candle's time, in ms.
    pub first: Option<i64>,
    pub last: Option<i64>,
    pub updated_at: i64,
    /// Requests this download made; how many more it would have needed when it stopped at the limit.
    #[serde(default)]
    pub asked: usize,
    #[serde(default)]
    pub stopped_at_limit: bool,
    /// Stretches between the first and the last candle that were never loaded.
    #[serde(default)]
    pub missing: usize,
    /// With some missing, the first candle after the last of them: a chart and a backtest start here.
    #[serde(default)]
    pub whole_from: Option<i64>,
}

/// What the person asks to download.
#[derive(Clone, Debug, Deserialize, ToSchema)]
#[schema(as = HistoryDownload)]
pub struct Download {
    pub symbol: String,
    pub interval: u32,
    /// From this day on, in ms since 1970; the source's oldest when left out.
    #[serde(default)]
    pub since: Option<i64>,
}

/// What there is before a chart's first candle.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Older {
    pub symbol: String,
    pub interval: u32,
    /// Oldest first, all of them before the time asked for.
    pub candles: Vec<Candle>,
    /// Who gave them; not always who gave the newer ones.
    pub from: String,
    /// There is nothing before these.
    pub first: bool,
    /// Why there is no more, when there should be.
    pub note: Option<String>,
}

fn first_rate(ecb: bool) -> i64 {
    if ecb { ECB_FIRST } else { BANKS_FIRST }
}

fn iso(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map(|t| t.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()).unwrap_or_default()
}

/// Where a candle of `interval` minutes that holds `t` starts: weeks on Mondays, the rest on multiples of their size.
pub fn bucket(t: i64, interval: u32) -> i64 {
    if interval == 10080 {
        (t - MONDAY).div_euclid(WEEK) * WEEK + MONDAY
    } else {
        let step = interval as i64 * 60_000;
        t.div_euclid(step) * step
    }
}

/// Smaller candles made into larger ones (Coinbase has no 30 minutes, 4 hours or week).
pub fn gather(small: &[Candle], interval: u32) -> Vec<Candle> {
    let mut out: Vec<Candle> = Vec::new();
    for c in small {
        let t = bucket(c.t, interval);
        match out.last_mut() {
            Some(last) if last.t == t => {
                last.h = last.h.max(c.h);
                last.l = last.l.min(c.l);
                last.c = c.c;
                last.v += c.v;
            }
            _ => out.push(Candle { t, ..*c }),
        }
    }
    out
}

/// The candles as a CSV file: `time,open,high,low,close,volume`, the time in ISO 8601, UTC.
pub fn csv(candles: &[Candle]) -> String {
    let mut out = String::from("time,open,high,low,close,volume\n");
    for c in candles {
        out.push_str(&format!("{},{},{},{},{},{}\n", iso(c.t), c.o, c.h, c.l, c.c, c.v));
    }
    out
}

/// Coinbase's size for a timeframe, and how many of them make one.
pub(super) fn coinbase_size(interval: u32) -> Option<(i64, usize)> {
    Some(match interval {
        1 => (60, 1),
        5 => (300, 1),
        15 => (900, 1),
        30 => (900, 2),
        60 => (3600, 1),
        240 => (3600, 4),
        1440 => (86_400, 1),
        10080 => (86_400, 7),
        _ => return None,
    })
}

/// The kept candles of a stock with its source's newest answer, all on the answer's scale. A split or a dividend since
/// changed every price before it in the same proportion, which the candles in both tell. After the answer's first candle
/// the answer is right; the first itself may be of a week it has only the end of. `None`: they share no candle to compare.
fn on_one_scale(kept: &[Candle], now: &[Candle]) -> Option<Vec<Candle>> {
    let first = now.first()?.t;
    // The newest one kept may be of a week that was still going on: it says nothing of the scale.
    let (_, settled) = kept.split_last()?;
    let middle = |mut of: Vec<f64>| {
        of.retain(|r| r.is_finite() && *r > 0.0);
        of.sort_by(f64::total_cmp);
        of.get(of.len() / 2).copied()
    };
    let shared: Vec<(&Candle, &Candle)> = settled.iter().filter(|k| k.t >= first).filter_map(|k| now.binary_search_by_key(&k.t, |n| n.t).ok().map(|at| (k, &now[at]))).take(5).collect();
    let near_one = |r: f64| if (r - 1.0).abs() < 1e-7 { 1.0 } else { r };
    let price = near_one(middle(shared.iter().map(|(k, n)| n.c / k.c).collect())?);
    let volume = near_one(middle(shared.iter().map(|(k, n)| n.v / k.v).collect()).unwrap_or(1.0));
    let known = shared.first().is_some_and(|(k, _)| k.t == first);
    let older = kept.iter().take_while(|k| k.t < first || known && k.t == first).map(|k| Candle { t: k.t, o: k.o * price, h: k.h * price, l: k.l * price, c: k.c * price, v: k.v * volume });
    Some(older.chain(now.iter().skip(known as usize).copied()).collect())
}

/// Puts a stretch among others, in order, with those it touches made one.
fn with_span(spans: &[(i64, i64)], new: (i64, i64)) -> Vec<(i64, i64)> {
    let mut all: Vec<(i64, i64)> = spans.iter().copied().chain([new]).collect();
    all.sort_unstable();
    let mut out: Vec<(i64, i64)> = Vec::new();
    for (from, to) in all {
        match out.last_mut() {
            Some(last) if from <= last.1 => last.1 = last.1.max(to),
            _ => out.push((from, to)),
        }
    }
    out
}

/// What came of asking for what is not kept.
#[derive(Default)]
struct Loaded {
    asked: usize,
    /// More is missing than was asked for this time.
    stopped: bool,
    /// The candles still being made, which are shown and not kept.
    unsettled: Vec<Candle>,
    /// Milliseconds since the source was asked.
    age_ms: u64,
}

/// One run of requests to Coinbase for a history.
struct Asking<'a> {
    symbol: &'a str,
    product: &'a str,
    interval: u32,
    /// Coinbase's size, in seconds, and how many of them make one candle of the timeframe.
    size: i64,
    many: usize,
    /// From here on candles may still change.
    settled: i64,
    /// Requests that may still be made, and those made.
    left: usize,
    asked: usize,
    unsettled: Vec<Candle>,
}

/// Where trading went on, seen from an empty page.
enum Traded {
    On(i64),
    Never,
    /// The requests were used up first.
    NotKnown,
}

impl Markets {
    /// The name a symbol's history is kept under: a stock's ticker however it was typed.
    fn kept_as(&self, symbol: &str) -> String {
        self.entry(symbol).map_or_else(|| symbol.trim().to_string(), |e| e.symbol.id)
    }

    fn is_a_stock(&self, symbol: &str) -> bool {
        self.entry(symbol).is_some_and(|e| e.source == Source::Stock)
    }

    /// The kept histories, the newest first.
    pub fn histories(&self) -> Result<Vec<History>> {
        let mut all: Vec<History> = self.db.with(|c| {
            c.prepare(
                "SELECT h.symbol, h.interval, h.source, h.updated_at, count(m.t), min(m.t), max(m.t) FROM market_histories h
                 LEFT JOIN market_history m ON m.symbol = h.symbol AND m.interval = h.interval GROUP BY h.symbol, h.interval ORDER BY h.updated_at DESC",
            )?
            .query_map([], |r| {
                Ok(History {
                    symbol: r.get(0)?,
                    interval: r.get(1)?,
                    source: r.get(2)?,
                    updated_at: r.get(3)?,
                    count: r.get::<_, i64>(4)? as usize,
                    first: r.get(5)?,
                    last: r.get(6)?,
                    asked: 0,
                    stopped_at_limit: false,
                    missing: 0,
                    whole_from: None,
                })
            })?
            .collect()
        })?;
        for h in &mut all {
            let spans = self.spans(&h.symbol, h.interval)?;
            h.missing = spans.len().saturating_sub(1);
            if h.missing > 0 {
                h.whole_from = spans.last().map(|s| s.0);
            }
        }
        Ok(all)
    }

    fn history_facts(&self, symbol: &str, interval: u32) -> Result<Option<History>> {
        Ok(self.histories()?.into_iter().find(|h| h.symbol == symbol && h.interval == interval))
    }

    /// The candles kept of a symbol at an interval as its source gave them, oldest first, from a time on.
    fn rows(&self, symbol: &str, interval: u32, from: i64) -> Result<Vec<Candle>> {
        self.db.with(|c| {
            c.prepare("SELECT t, o, h, l, c, v FROM market_history WHERE symbol = ?1 AND interval = ?2 AND t >= ?3 ORDER BY t")?
                .query_map(rusqlite::params![symbol, interval, from], |r| Ok(Candle { t: r.get(0)?, o: r.get(1)?, h: r.get(2)?, l: r.get(3)?, c: r.get(4)?, v: r.get(5)? }))?
                .collect()
        })
    }

    /// The kept candles of a symbol at an interval, oldest first: the newest that follow each other with none missing.
    pub fn history_candles(&self, symbol: &str, interval: u32) -> Result<Vec<Candle>> {
        let symbol = &self.kept_as(symbol);
        let from = self.spans(symbol, interval)?.last().map_or(i64::MIN, |s| s.0);
        let rows = self.rows(symbol, interval, from)?;
        if interval < 1440 && self.is_a_stock(symbol) { self.split_adjusted(symbol, rows) } else { Ok(rows) }
    }

    /// The kept history as the chart's candles are given, for a backtest over it.
    pub fn kept_history(&self, symbol: &str, interval: u32) -> Result<Candles> {
        let symbol = &self.kept_as(symbol);
        let (from, updated_at) = self.history_source(symbol, interval)?;
        let candles = self.history_candles(symbol, interval)?;
        Ok(Candles { symbol: symbol.into(), interval, from, candles, age_ms: (crate::now_ms() - updated_at).max(0) as u64 })
    }

    /// Who gave a kept history, and when it was last added to.
    fn history_source(&self, symbol: &str, interval: u32) -> Result<(String, i64)> {
        let found = self.db.with(|c| {
            c.prepare("SELECT source, updated_at FROM market_histories WHERE symbol = ?1 AND interval = ?2")?
                .query_map(rusqlite::params![symbol, interval], |r| Ok((r.get(0)?, r.get(1)?)))?
                .next()
                .transpose()
        })?;
        found.ok_or_else(|| Error::NotFound(format!("No history of {symbol} at this timeframe is kept yet: download it first.")))
    }

    /// The kept history up to the candle being made now (M24): what is missing of it is asked of the same source and
    /// kept. Where not all of it could be had, it says up to when it goes. Without the feed, the kept candles alone.
    pub async fn history_to_now(&self, symbol: &str, interval: u32) -> Result<Candles> {
        let symbol = &self.kept_as(symbol);
        self.history_source(symbol, interval)?;
        let turn = self.one_history_at_a_time(symbol, interval);
        let caught_up = match turn.try_lock() {
            Ok(_turn) => self.catch_up(symbol, interval).await,
            // A download of it is going on: what it has kept so far.
            Err(_) => Ok(Loaded { stopped: true, ..Loaded::default() }),
        };
        let mut kept = self.kept_history(symbol, interval)?;
        let up_to = |kept: &Candles| kept.candles.last().map(|c| iso(c.t)[..10].to_string()).unwrap_or_default();
        match caught_up {
            Ok(loaded) => {
                if let Some(first) = loaded.unsettled.first().map(|c| c.t) {
                    kept.candles.retain(|c| c.t < first);
                    kept.candles.extend(loaded.unsettled);
                    if interval < 1440 && kept.from == "Tiingo" {
                        kept.candles = self.split_adjusted(symbol, kept.candles)?;
                    }
                }
                if loaded.stopped {
                    kept.from = format!("{}, up to {} so far: the rest is still being loaded", kept.from, up_to(&kept));
                } else {
                    kept.age_ms = loaded.age_ms;
                }
            }
            Err(e) => {
                tracing::warn!("The history of {symbol} at {interval} minutes was not brought up to now: {e}");
                kept.from = format!("{}, up to {}: the newest could not be loaded", kept.from, up_to(&kept));
            }
        }
        Ok(kept)
    }

    pub fn forget_history(&self, symbol: &str, interval: u32) -> Result<()> {
        self.tails.lock().unwrap_or_else(|e| e.into_inner()).remove(&(symbol.to_string(), interval));
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            for table in ["market_history", "market_histories", "market_spans"] {
                tx.execute(&format!("DELETE FROM {table} WHERE symbol = ?1 AND interval = ?2"), rusqlite::params![symbol, interval])?;
            }
            tx.commit()
        })
    }

    /// One download at a time of each history.
    fn one_history_at_a_time(&self, symbol: &str, interval: u32) -> Turn {
        self.loading.lock().unwrap_or_else(|e| e.into_inner()).entry((symbol.into(), interval)).or_default().clone()
    }

    /// The stretches of time the source has answered for, oldest first. Each goes from its first moment up to the one to
    /// ask from next. Those of a history kept before they were written down are worked out from its candles, once.
    fn spans(&self, symbol: &str, interval: u32) -> Result<Vec<(i64, i64)>> {
        let known: Vec<(i64, i64)> = self.db.with(|c| {
            c.prepare("SELECT from_t, to_t FROM market_spans WHERE symbol = ?1 AND interval = ?2 ORDER BY from_t")?
                .query_map(rusqlite::params![symbol, interval], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect()
        })?;
        if !known.is_empty() {
            return Ok(known);
        }
        let times: Vec<i64> =
            self.db.with(|c| c.prepare("SELECT t FROM market_history WHERE symbol = ?1 AND interval = ?2 ORDER BY t")?.query_map(rusqlite::params![symbol, interval], |r| r.get(0))?.collect())?;
        let (Some(first), Some(last)) = (times.first(), times.last()) else { return Ok(Vec::new()) };
        let step = interval as i64 * 60_000;
        let mut gaps: Vec<(i64, i64)> = times.windows(2).map(|w| (w[0] + step, w[1])).filter(|g| g.1 > g.0).collect();
        if matches!(self.entry(symbol).map(|e| e.source), Some(Source::Pair { .. })) {
            gaps.sort_by_key(|g| g.0 - g.1);
            gaps.truncate(GAPS_ASKED);
            gaps.sort_unstable();
        } else if interval < 1440 {
            gaps.retain(|g| g.1 - g.0 > LONGEST_CLOSED);
        } else {
            // Rates and daily prices always came in one answer, from the last one kept on.
            gaps.clear();
        }
        let mut spans = Vec::new();
        let mut from = *first;
        for (end, next) in gaps {
            spans.push((from, end));
            from = next;
        }
        spans.push((from, *last));
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            write_spans(&tx, symbol, interval, &spans)?;
            tx.commit()
        })?;
        Ok(spans)
    }

    /// Keeps the candles of one answer, and the stretch it answered for; an empty stretch adds nothing to what is known.
    /// `whole`: they are all there is of the history, in place of what was kept.
    fn keep_history(&self, symbol: &str, interval: u32, source: &str, candles: &[Candle], answered: (i64, i64), whole: bool) -> Result<()> {
        let spans = if whole { Vec::new() } else { self.spans(symbol, interval)? };
        let spans = if answered.1 > answered.0 || !candles.is_empty() { with_span(&spans, answered) } else { spans };
        let at = crate::now_ms();
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            if whole {
                tx.execute("DELETE FROM market_history WHERE symbol = ?1 AND interval = ?2", rusqlite::params![symbol, interval])?;
            }
            {
                let mut put = tx.prepare("INSERT OR REPLACE INTO market_history (symbol, interval, t, o, h, l, c, v) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?;
                for k in candles.iter().filter(|k| [k.o, k.h, k.l, k.c].iter().all(|v| v.is_finite())) {
                    put.execute(rusqlite::params![symbol, interval, k.t, k.o, k.h, k.l, k.c, if k.v.is_finite() { k.v } else { 0.0 }])?;
                }
            }
            write_spans(&tx, symbol, interval, &spans)?;
            // A pair with no candle yet is no history.
            tx.execute(
                "INSERT INTO market_histories (symbol, interval, source, updated_at) SELECT ?1, ?2, ?3, ?4 WHERE EXISTS (SELECT 1 FROM market_history WHERE symbol = ?1 AND interval = ?2)
                 ON CONFLICT (symbol, interval) DO UPDATE SET source = ?3, updated_at = ?4",
                rusqlite::params![symbol, interval, source, at],
            )?;
            tx.commit()
        })
    }

    /// Downloads a symbol's history from `since` on, asking only for what is not kept yet.
    pub async fn download(&self, ask: &Download) -> Result<History> {
        let entry = self.entry_or_ask(&ask.symbol).await?;
        let (symbol, interval) = (&entry.symbol.id, ask.interval);
        if !entry.symbol.intervals.contains(&interval) {
            return Err(Error::Invalid(format!("{symbol} has no candles of {interval} minutes.")));
        }
        let turn = self.one_history_at_a_time(symbol, interval);
        let _turn = turn.lock().await;
        let source = kept_from(&entry);
        let loaded = match &entry.source {
            Source::Pair { coinbase: Some(product), .. } => self.load_crypto(symbol, product, interval, Some(ask.since.unwrap_or(COINBASE_FIRST).max(COINBASE_FIRST)), COINBASE_REQUESTS).await?,
            Source::Pair { .. } => self.load_kraken(&entry, interval).await?,
            Source::Rates { ecb, .. } => self.load_rates(&entry, interval, Some(ask.since.unwrap_or(i64::MIN).max(first_rate(*ecb)))).await?,
            Source::Stock if interval >= 1440 => self.load_stock_days(symbol, interval, ask.since.unwrap_or(TIINGO_FIRST)).await?,
            Source::Stock => self.load_stock_minutes(symbol, interval).await?,
        };
        let Some(mut h) = self.history_facts(symbol, interval)? else {
            self.forget_history(symbol, interval)?;
            return Err(Error::NotFound(format!("{source} gave no candles of {symbol} for that range.")));
        };
        h.asked = loaded.asked;
        h.stopped_at_limit = loaded.stopped;
        Ok(h)
    }

    /// Asks for what is missing of a kept history up to now, unless that was done a moment ago.
    async fn catch_up(&self, symbol: &str, interval: u32) -> Result<Loaded> {
        let key = (symbol.to_string(), interval);
        let entry = self.entry_or_ask(symbol).await?;
        let stock = entry.source == Source::Stock;
        if let Some((at, unsettled)) = self.tails.lock().unwrap_or_else(|e| e.into_inner()).get(&key)
            && at.elapsed() < fresh_for(stock, interval)
        {
            return Ok(Loaded { unsettled: unsettled.clone(), age_ms: at.elapsed().as_millis() as u64, ..Loaded::default() });
        }
        if stock && interval >= 1440 {
            // The chart's own candles, kept a while, are enough to go on from and to tell the scale by.
            let live = self.candles_given(symbol, interval, false).await?;
            let kept = self.rows(symbol, interval, i64::MIN)?;
            return match on_one_scale(&kept, &live.candles) {
                Some(all) => {
                    if all != kept {
                        let from = self.spans(symbol, interval)?.first().map_or(all[0].t, |s| s.0);
                        self.keep_history(symbol, interval, "Tiingo", &all, (from, all[all.len() - 1].t), true)?;
                    }
                    Ok(Loaded { age_ms: live.age_ms, ..Loaded::default() })
                }
                None => self.load_stock_days(symbol, interval, kept.first().map_or(TIINGO_FIRST, |c| c.t)).await,
            };
        }
        let loaded = match &entry.source {
            Source::Pair { coinbase: Some(product), .. } => self.load_crypto(symbol, product, interval, None, COINBASE_LOOKS).await?,
            Source::Pair { .. } => self.load_kraken(&entry, interval).await?,
            Source::Stock => self.load_stock_minutes(symbol, interval).await?,
            Source::Rates { .. } => self.load_rates(&entry, interval, None).await?,
        };
        if !loaded.stopped {
            self.tails.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (std::time::Instant::now(), loaded.unsettled.clone()));
        }
        Ok(loaded)
    }

    /// A pair's newest 720 candles, which is what Kraken gives: a history that is added to each time it is used.
    async fn load_kraken(&self, entry: &Entry, interval: u32) -> Result<Loaded> {
        let Source::Pair { kraken: Some(pair), token, .. } = &entry.source else { return Err(Error::Invalid(format!("{} is not on Kraken.", entry.symbol.id))) };
        let now = crate::now_ms();
        let mut got = self.kraken(pair, interval, *token).await?;
        let unsettled = got.split_off(got.partition_point(|c| c.t + interval as i64 * 60_000 + SETTLES <= now));
        if let (Some(first), Some(last)) = (got.first(), got.last()) {
            // Up to where the next one starts: the last is whole.
            self.keep_history(&entry.symbol.id, interval, KRAKEN, &got, (first.t, last.t + interval as i64 * 60_000), false)?;
        }
        Ok(Loaded { asked: 1, unsettled, ..Loaded::default() })
    }

    /// Daily rates, in one answer: from the last one kept on, or from `since` when that is further back.
    async fn load_rates(&self, entry: &Entry, interval: u32, since: Option<i64>) -> Result<Loaded> {
        let symbol = &entry.symbol.id;
        let Source::Rates { base, quote, ecb } = &entry.source else { return Err(Error::Invalid(format!("{symbol} has no daily rates."))) };
        if interval != 1440 {
            return Err(Error::Invalid(format!("{symbol} comes from the central banks' daily rates: only daily candles.")));
        }
        let spans = self.spans(symbol, interval)?;
        let from = match (spans.first(), spans.last(), since) {
            (Some(first), Some(_), Some(since)) if since < first.0 => since,
            (_, Some(last), _) => last.1,
            (_, _, since) => since.unwrap_or(first_rate(*ecb)),
        };
        let got = self.rates(base, quote, *ecb, from).await?;
        if let (Some(first), Some(last)) = (got.first(), got.last()) {
            self.keep_history(symbol, interval, rates_from(*ecb), &got, (from.min(first.t), last.t), false)?;
        }
        Ok(Loaded { asked: 1, ..Loaded::default() })
    }

    /// A stock's days or weeks, all of them again: it is one request, and their scale changes with each split and
    /// dividend.
    async fn load_stock_days(&self, symbol: &str, interval: u32, since: i64) -> Result<Loaded> {
        let from = self.spans(symbol, interval)?.first().map_or(since, |s| s.0.min(since)).max(TIINGO_FIRST);
        let got = self.stock_since(symbol, interval, Some(from)).await?;
        let kept = self.rows(symbol, interval, i64::MIN)?;
        let all = on_one_scale(&kept, &got).unwrap_or(got);
        self.keep_history(symbol, interval, "Tiingo", &all, (from.min(all[0].t), all[all.len() - 1].t), true)?;
        Ok(Loaded { asked: 1, ..Loaded::default() })
    }

    /// A stock's candles shorter than a day, kept as they were traded. Tiingo has only the newest couple of thousand: from
    /// the last one kept on, or, with a stretch missing, from before it. What it has no more stays known as missing.
    async fn load_stock_minutes(&self, symbol: &str, interval: u32) -> Result<Loaded> {
        let now = crate::now_ms();
        let spans = self.spans(symbol, interval)?;
        let furthest = now - 2000 * interval as i64 / 390 * 7 / 5 * DAY;
        let from = spans.get(spans.len().saturating_sub(2)).map(|s| s.1.max(furthest));
        let mut got = self.stock_since(symbol, interval, from).await?;
        let unsettled = got.split_off(got.partition_point(|c| c.t + interval as i64 * 60_000 + SETTLES <= now));
        if let (Some(first), Some(last)) = (got.first(), got.last()) {
            self.keep_history(symbol, interval, "Tiingo", &got, (first.t, last.t), false)?;
        }
        let shown: Vec<Candle> = self.rows(symbol, interval, i64::MIN)?.into_iter().chain(unsettled.iter().copied()).collect();
        self.learn_splits(symbol, &shown).await;
        Ok(Loaded { asked: 1, unsettled, ..Loaded::default() })
    }

    /// The candles before a time, newest page first in asking and oldest first in the answer: what is kept, and what is
    /// not is asked for and kept. A chart joins them to its own, whose source may be another.
    pub async fn older(&self, symbol: &str, interval: u32, before: i64) -> Result<Older> {
        let entry = self.entry_or_ask(symbol).await?;
        let id = entry.symbol.id.clone();
        if !entry.symbol.intervals.contains(&interval) {
            return Err(Error::Invalid(format!("{id} has no candles of {interval} minutes.")));
        }
        let turn = self.one_history_at_a_time(&id, interval);
        let _turn = turn.lock().await;
        let (before, first, note) = match &entry.source {
            Source::Pair { coinbase: Some(product), .. } => {
                // Whole candles of Coinbase's own weeks and hours, whatever the chart's begin on.
                let before = bucket(before, interval);
                (before, self.load_before(&id, product, interval, before).await?, None)
            }
            Source::Pair { .. } => {
                (before, true, Some("Kraken gives only its newest 720 candles of a pair, and nobody else Demido may ask has this one: a longer timeframe goes further back.".to_string()))
            }
            Source::Rates { ecb, .. } => {
                let from = first_rate(*ecb);
                if self.spans(&id, interval)?.first().is_none_or(|s| s.0 > from) {
                    self.load_rates(&entry, interval, Some(from)).await?;
                }
                (before, true, None)
            }
            Source::Stock if interval >= 1440 => {
                if self.spans(&id, interval)?.first().is_none_or(|s| s.0 > TIINGO_FIRST) {
                    self.load_stock_days(&id, interval, TIINGO_FIRST).await?;
                } else {
                    // On the scale of the chart's own: a dividend since changes all of them.
                    self.catch_up(&id, interval).await?;
                }
                (before, true, None)
            }
            Source::Stock => {
                self.catch_up(&id, interval).await?;
                (before, true, Some("Tiingo gives only its newest couple of thousand candles shorter than a day: a day or a week goes back to the first there is.".to_string()))
            }
        };
        let candles = self.page_before(&id, interval, before)?;
        let more = candles.len() == PAGE;
        Ok(Older { symbol: id, interval, candles, from: kept_from(&entry).into(), first: first && !more, note: note.filter(|_| first && !more) })
    }

    /// The kept candles that end at a time with none missing between, the newest `PAGE` of them, oldest first.
    fn page_before(&self, symbol: &str, interval: u32, before: i64) -> Result<Vec<Candle>> {
        let Some(from) = self.kept_from_before(symbol, interval, before)? else { return Ok(Vec::new()) };
        let mut rows: Vec<Candle> = self.db.with(|c| {
            c.prepare("SELECT t, o, h, l, c, v FROM market_history WHERE symbol = ?1 AND interval = ?2 AND t >= ?3 AND t < ?4 ORDER BY t DESC LIMIT ?5")?
                .query_map(rusqlite::params![symbol, interval, from, before, PAGE as i64], |r| Ok(Candle { t: r.get(0)?, o: r.get(1)?, h: r.get(2)?, l: r.get(3)?, c: r.get(4)?, v: r.get(5)? }))?
                .collect()
        })?;
        rows.reverse();
        if interval < 1440 && self.is_a_stock(symbol) {
            // The step of a split is between two candles: one that is where these end is told by the first after them.
            let mut with_next = rows;
            let count = with_next.len();
            with_next.extend(self.rows(symbol, interval, before)?);
            let mut all = self.split_adjusted(symbol, with_next)?;
            all.truncate(count);
            return Ok(all);
        }
        Ok(rows)
    }

    /// Where the kept stretch that reaches a time begins. `None`: none does.
    fn kept_from_before(&self, symbol: &str, interval: u32, before: i64) -> Result<Option<i64>> {
        Ok(self.spans(symbol, interval)?.into_iter().find(|s| s.0 < before && s.1 >= before).map(|s| s.0))
    }

    /// Sees to it that a page of Coinbase's candles before a time is kept. `true`: the first there is, is.
    async fn load_before(&self, symbol: &str, product: &str, interval: u32, before: i64) -> Result<bool> {
        let (size, many) = coinbase_size(interval).ok_or_else(|| Error::Invalid(format!("{symbol} has no candles of {interval} minutes.")))?;
        let start = bucket(COINBASE_FIRST, interval);
        for requests in [PAGE_REQUESTS, FIRST_DAY_REQUESTS] {
            let have = self.kept_from_before(symbol, interval, before)?.unwrap_or(before);
            if have <= start {
                return Ok(true);
            }
            let page = self.page_before(symbol, interval, before)?.len();
            // One more try, with more to spend, only where the last found nothing at all: it is before the first day.
            if page == PAGE || page > 0 && requests == FIRST_DAY_REQUESTS {
                return Ok(false);
            }
            let left = if requests == PAGE_REQUESTS { (PAGE - page).div_ceil(300 / many).min(requests) } else { requests };
            let mut a = Asking { symbol, product, interval, size, many, settled: bucket(crate::now_ms() - SETTLES, interval), left, asked: 0, unsettled: Vec::new() };
            if self.fill(&mut a, start, have, false).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The chart's candles with those before them from a time on, as it was scrolled back to: for what is worked out over
    /// them. As far back as is kept; what a chart shows was kept when it was given.
    pub async fn candles_since(&self, symbol: &str, interval: u32, since: i64) -> Result<Candles> {
        let mut given = self.candles(symbol, interval, false).await?;
        while let Some(first) = given.candles.first().map(|c| c.t).filter(|t| *t > since) {
            let older = self.older(&given.symbol, interval, first).await?;
            if older.candles.is_empty() {
                break;
            }
            given.candles.splice(0..0, older.candles);
            if older.first {
                break;
            }
        }
        let from = given.candles.partition_point(|c| c.t < since);
        given.candles.drain(..from);
        Ok(given)
    }

    /// Coinbase's candles for what is missing: first forward from the newest kept, so that a stop leaves a history that is
    /// whole up to there; then the stretches missing in it, the newest first; then further back, to `since`. Each answer is
    /// kept as it comes.
    async fn load_crypto(&self, symbol: &str, product: &str, interval: u32, since: Option<i64>, requests: usize) -> Result<Loaded> {
        let (size, many) = coinbase_size(interval).ok_or_else(|| Error::Invalid(format!("{symbol} has no candles of {interval} minutes.")))?;
        let now = crate::now_ms();
        let mut a = Asking { symbol, product, interval, size, many, settled: bucket(now - SETTLES, interval), left: requests, asked: 0, unsettled: Vec::new() };
        match self.fill_missing(&mut a, bucket(now, interval) + interval as i64 * 60_000, since).await {
            Ok(done) => Ok(Loaded { asked: a.asked, stopped: !done, unsettled: a.unsettled, age_ms: 0 }),
            Err(Error::Net(why)) if a.asked > 1 => Err(Error::Net(format!("{why} What came before that is kept, and the next download goes on from there."))),
            Err(e) => Err(e),
        }
    }

    async fn fill_missing(&self, a: &mut Asking<'_>, end: i64, since: Option<i64>) -> Result<bool> {
        let spans = self.spans(a.symbol, a.interval)?;
        if let Some(last) = spans.last()
            && !self.fill(a, bucket(last.1, a.interval), end, true).await?
        {
            return Ok(false);
        }
        for w in spans.windows(2).rev() {
            if !self.fill(a, w[0].1, w[1].0, false).await? {
                return Ok(false);
            }
        }
        match since {
            Some(since) => self.fill(a, bucket(since, a.interval), spans.first().map_or(end, |s| s.0), false).await,
            None => Ok(true),
        }
    }

    /// Asks Coinbase for all candles from `from` up to `to`, oldest or newest first, a page of 300 at a time. `false`:
    /// the requests were used up first. A whole page with nothing in it is a pause of the exchange, a coin that was
    /// halted, or a time before it was listed: Coinbase's days say how long it lasted, in place of a page after another.
    async fn fill(&self, a: &mut Asking<'_>, mut from: i64, mut to: i64, forward: bool) -> Result<bool> {
        // A page: as many whole candles of the timeframe as 300 of Coinbase's make, so that none is cut in two.
        let page = (300 / a.many) as i64 * a.interval as i64 * 60_000;
        while from < to {
            if a.left == 0 {
                return Ok(false);
            }
            let (start, end) = if forward { (from, (from + page).min(to)) } else { ((to - page).max(from), to) };
            let mut got = self.coinbase_page(a, a.size, start, end).await?;
            let empty = got.is_empty();
            if a.many > 1 {
                got = gather(&got, a.interval);
            }
            let unsettled = got.split_off(got.partition_point(|c| c.t < a.settled));
            if !unsettled.is_empty() {
                a.unsettled = unsettled;
            }
            self.keep_history(a.symbol, a.interval, "Coinbase", &got, (start, end.min(a.settled)), false)?;
            if forward {
                from = end
            } else {
                to = start
            }
            if empty && a.size < DAY / 1000 && to - from > page {
                let nothing = match self.traded(a, from, to, forward).await? {
                    Traded::On(day) if forward => (from, day.max(from)),
                    Traded::On(day) => ((day + DAY).min(to), to),
                    Traded::Never => (from, to),
                    Traded::NotKnown => return Ok(false),
                };
                self.keep_history(a.symbol, a.interval, "Coinbase", &[], (nothing.0, nothing.1.min(a.settled)), false)?;
                if nothing == (from, to) {
                    break;
                }
                if forward { from = nothing.1 } else { to = nothing.0 }
            }
        }
        Ok(true)
    }

    /// The day nearest to where the asking is on which there was trading again.
    async fn traded(&self, a: &mut Asking<'_>, from: i64, to: i64, forward: bool) -> Result<Traded> {
        let (mut first, mut last) = (bucket(from, 1440), bucket(to - 1, 1440) + DAY);
        while first < last {
            if a.left == 0 {
                return Ok(Traded::NotKnown);
            }
            let (start, end) = if forward { (first, (first + 300 * DAY).min(last)) } else { ((last - 300 * DAY).max(first), last) };
            let days = self.coinbase_page(a, DAY / 1000, start, end).await?;
            if let Some(day) = if forward { days.first() } else { days.last() } {
                return Ok(Traded::On(day.t));
            }
            if forward { first = end } else { last = start }
        }
        Ok(Traded::Never)
    }

    /// One answer of Coinbase: its candles of `size` seconds from `start` up to `end`, oldest first.
    async fn coinbase_page(&self, a: &mut Asking<'_>, size: i64, start: i64, end: i64) -> Result<Vec<Candle>> {
        if a.asked > 0 {
            tokio::time::sleep(COINBASE_PAUSE).await;
        }
        let mut url = url::Url::parse(&format!("{}/products/{}/candles", self.feeds.coinbase, a.product)).map_err(|_| Error::Other("Coinbase's address is wrong".into()))?;
        url.query_pairs_mut().append_pair("granularity", &size.to_string()).append_pair("start", &iso(start)).append_pair("end", &iso(end - size * 1000));
        a.left -= 1;
        a.asked += 1;
        let mut page = super::coinbase_candles(self.http.get(url).send().await.map_err(net("Coinbase"))?).await?;
        page.retain(|c| c.t >= start && c.t < end);
        page.dedup_by_key(|c| c.t);
        Ok(page)
    }
}

/// Who a symbol's kept candles are from.
fn kept_from(entry: &Entry) -> &'static str {
    match &entry.source {
        Source::Pair { coinbase: Some(_), .. } => COINBASE,
        Source::Pair { .. } => KRAKEN,
        Source::Rates { ecb, .. } => rates_from(*ecb),
        Source::Stock => "Tiingo",
    }
}

fn write_spans(c: &rusqlite::Connection, symbol: &str, interval: u32, spans: &[(i64, i64)]) -> rusqlite::Result<()> {
    c.execute("DELETE FROM market_spans WHERE symbol = ?1 AND interval = ?2", rusqlite::params![symbol, interval])?;
    for (from, to) in spans {
        c.execute("INSERT INTO market_spans (symbol, interval, from_t, to_t) VALUES (?1, ?2, ?3, ?4)", rusqlite::params![symbol, interval, from, to])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
