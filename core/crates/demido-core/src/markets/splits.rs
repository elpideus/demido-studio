//! Splits of stocks, for candles shorter than a day (DECISIONS M21). Tiingo adjusts its days and weeks for them, but
//! gives the shorter candles as they were traded: ten for one, and the chart falls by nine tenths overnight. TradingView
//! shows them adjusted, and so does Demido.
//!
//! The days say which splits there were, and are asked for that only when a stock opened at another price than it closed
//! at in a way a split could explain, and nothing yet says whether it was one. An answer of days asked for the chart
//! tells it too. The candles are kept as they were traded, and adjusted each time they are given.

use std::time::{Duration, Instant};

use serde_json::Value;

use super::{Candle, Markets};
use crate::Result;

const DAY: i64 = 86_400_000;
/// New York is behind UTC by at least this: trading after hours that ends past midnight UTC is of the day before.
const BEHIND: i64 = 5 * 3_600_000;
/// A price that opens this much higher or lower than it closed may be a split: the smallest usual one is 21 for 20.
pub(super) const MAY_BE_A_SPLIT: f64 = 1.04;
/// A split of today is in Tiingo's days only once the day is over, so they are not asked again and again meanwhile.
const ASKED_AGAIN: Duration = Duration::from_secs(3 * 3600);

/// The day a candle was traded on.
pub(super) fn trading_day(t: i64) -> i64 {
    (t - BEHIND).div_euclid(DAY) * DAY
}

/// How far apart two prices are, whichever is the higher.
fn apart(a: f64, b: f64) -> f64 {
    if a > 0.0 && b > 0.0 { (a / b).max(b / a) } else { 1.0 }
}

impl Markets {
    /// Keeps the splits an answer of Tiingo's days tells of, and from when to when it tells of all.
    pub(super) fn keep_splits(&self, ticker: &str, days: &Value) -> Result<()> {
        let rows: Vec<(i64, f64)> =
            days.as_array().into_iter().flatten().filter_map(|r| Some((r["date"].as_str()?.parse::<jiff::Timestamp>().ok()?.as_millisecond(), r["splitFactor"].as_f64()?))).collect();
        let (Some(first), Some(last)) = (rows.iter().map(|r| r.0).min(), rows.iter().map(|r| r.0).max()) else { return Ok(()) };
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            for (t, factor) in rows.iter().filter(|r| r.1.is_finite() && r.1 > 0.0 && r.1 != 1.0) {
                tx.execute("INSERT OR REPLACE INTO market_splits (symbol, t, factor) VALUES (?1, ?2, ?3)", rusqlite::params![ticker, t, factor])?;
            }
            tx.execute(
                "INSERT INTO market_splits_known (symbol, from_t, to_t) VALUES (?1, ?2, ?3)
                 ON CONFLICT (symbol) DO UPDATE SET from_t = CASE WHEN ?2 <= to_t THEN min(from_t, ?2) ELSE ?2 END, to_t = max(to_t, ?3)",
                rusqlite::params![ticker, first, last],
            )?;
            tx.commit()
        })
    }

    /// Asks which splits there were, when these candles have a step that may be one and is not explained. One request of
    /// Tiingo's hour at most; when it is not answered, the candles are shown as they came and it is asked another time.
    pub(super) async fn learn_splits(&self, ticker: &str, candles: &[Candle]) {
        let known = self.splits_known(ticker).unwrap_or_default();
        let step = candles.windows(2).find_map(|w| {
            let day = trading_day(w[1].t);
            let explained = known.is_some_and(|(from, to)| day >= from && day <= to);
            (trading_day(w[0].t) != day && !explained && apart(w[1].o, w[0].c) > MAY_BE_A_SPLIT).then_some(day)
        });
        let Some(day) = step else { return };
        self.ask_splits_from(ticker, day).await;
    }

    /// From when to when the splits of a stock are known.
    fn splits_known(&self, ticker: &str) -> Result<Option<(i64, i64)>> {
        self.db.with(|c| c.prepare("SELECT from_t, to_t FROM market_splits_known WHERE symbol = ?1")?.query_map([ticker], |r| Ok((r.get(0)?, r.get(1)?)))?.next().transpose())
    }

    /// Whether it is known which splits there were up to the trading day of a moment.
    pub(super) fn splits_known_at(&self, ticker: &str, at: i64) -> Result<bool> {
        Ok(self.splits_known(ticker)?.is_some_and(|(_, to)| to >= trading_day(at)))
    }

    /// Asks which splits there were between two moments, unless that is known.
    pub(super) async fn ask_for_splits(&self, ticker: &str, from: i64, to: i64) {
        let (from, to) = (trading_day(from), trading_day(to));
        let known = self.splits_known(ticker).unwrap_or_default();
        if known.is_none_or(|k| k.0 > from || k.1 < to) {
            self.ask_splits_from(ticker, from).await;
        }
    }

    /// Into how many shares each one was split since a moment: 1 when it was not.
    pub(super) fn split_since(&self, ticker: &str, since: i64) -> Result<f64> {
        let factors: Vec<f64> =
            self.db.with(|c| c.prepare("SELECT factor FROM market_splits WHERE symbol = ?1 AND t > ?2")?.query_map(rusqlite::params![ticker, trading_day(since)], |r| r.get(0))?.collect())?;
        Ok(factors.into_iter().filter(|f| f.is_finite() && *f > 0.0).product())
    }

    /// Asks for the days since one, whose answer tells of its splits; not again and again.
    async fn ask_splits_from(&self, ticker: &str, day: i64) {
        {
            let mut asked = self.splits_asked.lock().unwrap_or_else(|e| e.into_inner());
            if asked.get(ticker).is_some_and(|at| at.elapsed() < ASKED_AGAIN) {
                return;
            }
            asked.insert(ticker.to_string(), Instant::now());
        }
        // The answer's splits are kept on its way in.
        if let Err(e) = self.stock_since(ticker, 1440, Some(day)).await {
            tracing::info!("Whether {ticker} was split is not known yet: {e}");
        }
    }

    /// The candles with those before each split as if it had been made already: at the price of today's shares, and in
    /// their number. Only where the price has the split's step in it: a source that adjusts by itself is left alone.
    pub(super) fn split_adjusted(&self, ticker: &str, mut candles: Vec<Candle>) -> Result<Vec<Candle>> {
        let splits: Vec<(i64, f64)> =
            self.db.with(|c| c.prepare("SELECT t, factor FROM market_splits WHERE symbol = ?1 ORDER BY t")?.query_map([ticker], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())?;
        for (day, factor) in splits {
            let at = candles.partition_point(|c| trading_day(c.t) < day);
            if at == 0 || at == candles.len() {
                continue;
            }
            let (closed, opened) = (candles[at - 1].c, candles[at].o);
            if apart(opened, closed / factor) < apart(opened, closed) {
                for c in &mut candles[..at] {
                    *c = Candle { t: c.t, o: c.o / factor, h: c.h / factor, l: c.l / factor, c: c.c / factor, v: c.v * factor };
                }
            }
        }
        Ok(candles)
    }
}
