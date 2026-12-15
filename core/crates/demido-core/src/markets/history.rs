//! A symbol's history (DECISIONS M24; research note 63): downloaded once, kept on this computer, and only what is
//! newer (or older than what is kept) asked for afterwards. One source a symbol, so that a backtest never trades on
//! the step where two exchanges' prices meet: crypto from Coinbase alone (Kraken gives only its newest 720 candles),
//! currencies from the ECB's daily rates, stocks from Tiingo's daily prices. Written out as CSV for other programs.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use super::{CRYPTO, CURRENCIES, Candle, Candles, Markets, STOCK_INTERVALS, is_stock, net};
use crate::{Error, Result};

/// At most this many requests to Coinbase in one download (36,000 candles), asked four a second.
pub const COINBASE_REQUESTS: usize = 120;
const COINBASE_PAUSE: Duration = Duration::from_millis(250);
/// The oldest day each source is asked for.
const COINBASE_FIRST: i64 = 1_420_070_400_000; // 2015-01-01
const ECB_FIRST: i64 = 915_408_000_000; // 1999-01-04
const TIINGO_FIRST: i64 = 631_152_000_000; // 1990-01-01
const DAY: i64 = 86_400_000;
const WEEK: i64 = 7 * DAY;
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
}

/// What the person asks to download.
#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct Download {
    pub symbol: String,
    pub interval: u32,
    /// From this day on, in ms since 1970; the source's oldest when left out.
    #[serde(default)]
    pub since: Option<i64>,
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
fn coinbase_size(interval: u32) -> Option<(i64, usize)> {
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

impl Markets {
    /// The kept histories, the newest first.
    pub fn histories(&self) -> Result<Vec<History>> {
        self.db.with(|c| {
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
                })
            })?
            .collect()
        })
    }

    fn history_facts(&self, symbol: &str, interval: u32) -> Result<Option<History>> {
        Ok(self.histories()?.into_iter().find(|h| h.symbol == symbol && h.interval == interval))
    }

    /// The kept candles of a symbol at an interval, oldest first.
    pub fn history_candles(&self, symbol: &str, interval: u32) -> Result<Vec<Candle>> {
        self.db.with(|c| {
            c.prepare("SELECT t, o, h, l, c, v FROM market_history WHERE symbol = ?1 AND interval = ?2 ORDER BY t")?
                .query_map(rusqlite::params![symbol, interval], |r| Ok(Candle { t: r.get(0)?, o: r.get(1)?, h: r.get(2)?, l: r.get(3)?, c: r.get(4)?, v: r.get(5)? }))?
                .collect()
        })
    }

    /// The kept history as the chart's candles are given, for a backtest over it.
    pub fn kept_history(&self, symbol: &str, interval: u32) -> Result<Candles> {
        let facts = self.history_facts(symbol, interval)?.ok_or_else(|| Error::NotFound(format!("No history of {symbol} at this timeframe is kept yet: download it first.")))?;
        let candles = self.history_candles(symbol, interval)?;
        Ok(Candles { symbol: symbol.into(), interval, from: facts.source, candles, age_ms: (crate::now_ms() - facts.updated_at).max(0) as u64 })
    }

    /// The kept history with the feed's newest candles after it (M24), so that a chart and a backtest over years
    /// still end at the candle being made now. Without the feed, the kept candles alone.
    pub async fn history_to_now(&self, symbol: &str, interval: u32) -> Result<Candles> {
        let mut kept = self.kept_history(symbol, interval)?;
        if let Ok(live) = self.candles(symbol, interval, false).await {
            let last = kept.candles.last().map(|c| c.t).unwrap_or(i64::MIN);
            let before = kept.candles.len();
            for c in live.candles.into_iter().filter(|c| c.t >= last) {
                if c.t == last {
                    kept.candles.pop();
                }
                kept.candles.push(c);
            }
            if kept.candles.len() > before {
                kept.from = format!("{}, then {}", kept.from, live.from);
                kept.age_ms = live.age_ms;
            }
        }
        Ok(kept)
    }

    pub fn forget_history(&self, symbol: &str, interval: u32) -> Result<()> {
        self.db.with(|c| {
            c.execute("DELETE FROM market_history WHERE symbol = ?1 AND interval = ?2", rusqlite::params![symbol, interval])?;
            c.execute("DELETE FROM market_histories WHERE symbol = ?1 AND interval = ?2", rusqlite::params![symbol, interval])
        })?;
        Ok(())
    }

    fn keep_history(&self, symbol: &str, interval: u32, source: &str, candles: &[Candle]) -> Result<()> {
        let at = crate::now_ms();
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            {
                let mut put = tx.prepare("INSERT OR REPLACE INTO market_history (symbol, interval, t, o, h, l, c, v) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?;
                for k in candles.iter().filter(|k| [k.o, k.h, k.l, k.c].iter().all(|v| v.is_finite())) {
                    put.execute(rusqlite::params![symbol, interval, k.t, k.o, k.h, k.l, k.c, if k.v.is_finite() { k.v } else { 0.0 }])?;
                }
            }
            tx.execute(
                "INSERT INTO market_histories (symbol, interval, source, updated_at) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (symbol, interval) DO UPDATE SET source = ?3, updated_at = ?4",
                rusqlite::params![symbol, interval, source, at],
            )?;
            tx.commit()
        })?;
        Ok(())
    }

    /// Downloads a symbol's history from `since` on, asking only for what is not kept yet.
    pub async fn download(&self, ask: &Download) -> Result<History> {
        let (symbol, interval) = (ask.symbol.trim(), ask.interval);
        let kept = self.history_facts(symbol, interval)?;
        let now = crate::now_ms();
        let (source, got, asked, stopped) = if let Some((_, _, _, product)) = CRYPTO.iter().find(|c| c.0 == symbol) {
            let (size, many) = coinbase_size(interval).ok_or_else(|| Error::Invalid(format!("{symbol} has no candles of {interval} minutes.")))?;
            let since = ask.since.unwrap_or(COINBASE_FIRST).max(COINBASE_FIRST);
            let mut budget = COINBASE_REQUESTS;
            let mut got = Vec::new();
            let mut stopped = false;
            match &kept {
                // Newer than what is kept, then older when asked for.
                Some(h) if h.first.is_some() => {
                    let (first, last) = (h.first.unwrap_or(now), h.last.unwrap_or(now));
                    got.extend(self.coinbase_back(product, size, many, interval, last, now, &mut budget, &mut stopped).await?);
                    if since < first {
                        got.extend(self.coinbase_back(product, size, many, interval, since, first - 1, &mut budget, &mut stopped).await?);
                    }
                }
                _ => got.extend(self.coinbase_back(product, size, many, interval, since, now, &mut budget, &mut stopped).await?),
            }
            ("Coinbase".to_string(), got, COINBASE_REQUESTS - budget, stopped)
        } else if CURRENCIES.iter().any(|c| c.0 == symbol) {
            if interval != 1440 {
                return Err(Error::Invalid(format!("{symbol} comes from the ECB's daily rates: only daily candles.")));
            }
            let since = match &kept {
                Some(h) if ask.since.is_none_or(|s| s >= h.first.unwrap_or(now)) => h.last.unwrap_or(ECB_FIRST),
                _ => ask.since.unwrap_or(ECB_FIRST),
            };
            ("the European Central Bank".to_string(), self.ecb(symbol, since).await?, 1, false)
        } else if is_stock(symbol) {
            let symbol_up = symbol.to_ascii_uppercase();
            if !STOCK_INTERVALS.contains(&interval) {
                return Err(Error::Invalid(format!("{symbol_up} has candles of 5, 15, 30, 60 and 240 minutes, a day and a week.")));
            }
            let got = if interval >= 1440 {
                let since = match &kept {
                    Some(h) if ask.since.is_none_or(|s| s >= h.first.unwrap_or(now)) => h.last.unwrap_or(TIINGO_FIRST),
                    _ => ask.since.unwrap_or(TIINGO_FIRST).max(TIINGO_FIRST),
                };
                self.stock_since(&symbol_up, interval, Some(since)).await?
            } else {
                // Tiingo keeps only the newest couple of thousand intraday candles: what the chart asks for.
                self.candles(&symbol_up, interval, false).await?.candles
            };
            self.keep_history(&symbol_up, interval, "Tiingo", &got)?;
            let mut h = self.history_facts(&symbol_up, interval)?.ok_or_else(|| Error::Other("the history was not kept".into()))?;
            h.asked = 1;
            return Ok(h);
        } else {
            return Err(Error::NotFound(format!("Demido has no prices for \"{symbol}\".")));
        };
        if got.is_empty() && kept.is_none() {
            return Err(Error::NotFound(format!("{source} gave no candles of {symbol} for that range.")));
        }
        self.keep_history(symbol, interval, &source, &got)?;
        let mut h = self.history_facts(symbol, interval)?.ok_or_else(|| Error::Other("the history was not kept".into()))?;
        h.asked = asked;
        h.stopped_at_limit = stopped;
        Ok(h)
    }

    /// Coinbase's candles between two times, asked newest first, a page of 300 at a time, until a page comes back
    /// empty (before the pair was listed) or the budget is spent. Made into the timeframe's size when Coinbase has
    /// no such size; pages are whole candles of it, so none is cut in two.
    #[allow(clippy::too_many_arguments)]
    async fn coinbase_back(&self, product: &str, size: i64, many: usize, interval: u32, from: i64, to: i64, budget: &mut usize, stopped: &mut bool) -> Result<Vec<Candle>> {
        let step = size * 1000;
        let big = interval as i64 * 60_000;
        // A page: as many whole candles of the timeframe as 300 of Coinbase's make.
        let span = (300 / many) as i64 * big;
        let mut end = bucket(to, interval) + big;
        let first = bucket(from, interval);
        let mut out: Vec<Candle> = Vec::new();
        while end > first {
            if *budget == 0 {
                *stopped = true;
                break;
            }
            let start = (end - span).max(first);
            let mut url = url::Url::parse(&format!("{}/products/{product}/candles", self.feeds.coinbase)).map_err(|_| Error::Other("Coinbase's address is wrong".into()))?;
            url.query_pairs_mut().append_pair("granularity", &size.to_string()).append_pair("start", &iso(start)).append_pair("end", &iso(end - step));
            *budget -= 1;
            let answer = self.http.get(url).send().await.map_err(net("Coinbase"))?;
            let status = answer.status();
            let got: Value = answer.json().await.map_err(net("Coinbase"))?;
            if !status.is_success() {
                return Err(Error::Net(format!("Coinbase answered {status}: {}", got["message"].as_str().unwrap_or("no reason given"))));
            }
            let mut page: Vec<Candle> = got
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|r| {
                    let r = r.as_array()?;
                    let n = |i: usize| r.get(i).and_then(Value::as_f64).unwrap_or(f64::NAN);
                    Some(Candle { t: r.first()?.as_i64()? * 1000, l: n(1), h: n(2), o: n(3), c: n(4), v: n(5) })
                })
                .filter(|c| c.t >= start && c.t < end)
                .collect();
            if page.is_empty() {
                break;
            }
            page.sort_by_key(|c| c.t);
            out.extend(if many > 1 { gather(&page, interval) } else { page });
            end = start;
            if end > first {
                tokio::time::sleep(COINBASE_PAUSE).await;
            }
        }
        out.sort_by_key(|c| c.t);
        out.dedup_by_key(|c| c.t);
        Ok(out)
    }
}
