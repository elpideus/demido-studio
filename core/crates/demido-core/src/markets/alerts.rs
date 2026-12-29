//! Price alerts (DECISIONS M29; research note 63): a symbol's price crossing a level, up, down or either way, once or
//! each time. They are the core's: checked whether a window is open or not, as schedules are, with few requests —
//! crypto once a minute (one request a symbol, Kraken's minute candles, so the high and low since the last check count
//! and a spike between two checks is not missed), currencies once an hour (the ECB's rate changes once a working
//! day), stocks every five minutes with one request for all of them (Tiingo's top of book), within its hour's 50.
//! A fired alert is an event (`markets.alert`): a notice on the desktop, and in the window. Nothing is traded.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::{CRYPTO, CURRENCIES, Markets, is_stock};
use crate::{Error, Result};

/// How often the core looks for alerts that are due.
pub const LOOK_EVERY: Duration = Duration::from_secs(30);
/// How often each kind is asked.
const CRYPTO_EVERY: i64 = 60_000;
const CURRENCY_EVERY: i64 = 3_600_000;
const STOCK_EVERY: i64 = 300_000;
/// At most this many alerts kept on.
pub const MOST: usize = 200;

/// An alert on a price.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Alert {
    pub id: String,
    pub symbol: String,
    pub price: f64,
    /// `up` (crossing up), `down`, or `cross` (either way).
    pub direction: String,
    /// Fires each time it is crossed; otherwise once, and then it is off.
    pub every_time: bool,
    pub message: String,
    /// `on`, `fired` (once, done) or `off`.
    pub state: String,
    /// The price at the last check, which the next is compared with.
    pub last_price: Option<f64>,
    pub checked_at: Option<i64>,
    pub fired_at: Option<i64>,
    pub fired: u32,
    pub created_at: i64,
}

/// An alert as the person sets it.
#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct NewAlert {
    pub symbol: String,
    pub price: f64,
    #[serde(default = "cross")]
    pub direction: String,
    #[serde(default)]
    pub every_time: bool,
    #[serde(default)]
    pub message: String,
}

fn cross() -> String {
    "cross".into()
}

/// A change to an alert: any of these.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct AlertChange {
    pub price: Option<f64>,
    pub direction: Option<String>,
    pub every_time: Option<bool>,
    pub message: Option<String>,
    /// `on` or `off`.
    pub state: Option<String>,
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Alert> {
    Ok(Alert {
        id: r.get(0)?,
        symbol: r.get(1)?,
        price: r.get(2)?,
        direction: r.get(3)?,
        every_time: r.get::<_, i64>(4)? != 0,
        message: r.get(5)?,
        state: r.get(6)?,
        last_price: r.get(7)?,
        checked_at: r.get(8)?,
        fired_at: r.get(9)?,
        fired: r.get::<_, i64>(10)? as u32,
        created_at: r.get(11)?,
    })
}

const COLUMNS: &str = "id, symbol, price, direction, every_time, message, state, last_price, checked_at, fired_at, fired, created_at";

/// Every alert, the newest first.
pub fn all(db: &crate::db::Db) -> Result<Vec<Alert>> {
    db.with(|c| c.prepare(&format!("SELECT {COLUMNS} FROM market_alerts ORDER BY created_at DESC"))?.query_map([], row)?.collect())
}

fn one(db: &crate::db::Db, id: &str) -> Result<Alert> {
    all(db)?.into_iter().find(|a| a.id == id).ok_or_else(|| Error::NotFound("No such alert.".into()))
}

fn checked(direction: &str, price: f64) -> Result<()> {
    if !["up", "down", "cross"].contains(&direction) {
        return Err(Error::Invalid("An alert's direction is up, down or cross.".into()));
    }
    if !price.is_finite() || price <= 0.0 {
        return Err(Error::Invalid("An alert's price is a number above 0.".into()));
    }
    Ok(())
}

/// Sets a new alert, on.
pub fn add(db: &crate::db::Db, new: &NewAlert) -> Result<Alert> {
    checked(&new.direction, new.price)?;
    let symbol = new.symbol.trim();
    let known = CRYPTO.iter().any(|c| c.0 == symbol) || CURRENCIES.iter().any(|c| c.0 == symbol) || is_stock(symbol);
    if !known {
        return Err(Error::NotFound(format!("Demido has no prices for \"{symbol}\".")));
    }
    if all(db)?.iter().filter(|a| a.state == "on").count() >= MOST {
        return Err(Error::Invalid(format!("At most {MOST} alerts can be on at once.")));
    }
    let id = uuid::Uuid::new_v4().simple().to_string()[..10].to_string();
    let message: String = new.message.trim().chars().take(300).collect();
    let symbol = if is_stock(symbol) && !CRYPTO.iter().any(|c| c.0 == symbol) && !CURRENCIES.iter().any(|c| c.0 == symbol) { symbol.to_ascii_uppercase() } else { symbol.to_string() };
    db.with(|c| {
        c.execute(
            "INSERT INTO market_alerts (id, symbol, price, direction, every_time, message, state, fired, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'on', 0, ?7)",
            rusqlite::params![id, symbol, new.price, new.direction, new.every_time as i64, message, crate::now_ms()],
        )
    })?;
    one(db, &id)
}

/// Changes an alert. Turned on again, it starts from the price at its next check.
pub fn change(db: &crate::db::Db, id: &str, ch: &AlertChange) -> Result<Alert> {
    let mut a = one(db, id)?;
    if let Some(p) = ch.price {
        a.price = p;
        a.last_price = None;
    }
    if let Some(d) = &ch.direction {
        a.direction = d.clone();
    }
    if let Some(e) = ch.every_time {
        a.every_time = e;
    }
    if let Some(m) = &ch.message {
        a.message = m.trim().chars().take(300).collect();
    }
    if let Some(s) = &ch.state {
        if s != "on" && s != "off" {
            return Err(Error::Invalid("An alert is turned on or off.".into()));
        }
        if s == "on" && a.state != "on" {
            a.last_price = None;
        }
        a.state = s.clone();
    }
    checked(&a.direction, a.price)?;
    db.with(|c| {
        c.execute(
            "UPDATE market_alerts SET price = ?2, direction = ?3, every_time = ?4, message = ?5, state = ?6, last_price = ?7 WHERE id = ?1",
            rusqlite::params![a.id, a.price, a.direction, a.every_time as i64, a.message, a.state, a.last_price],
        )
    })?;
    Ok(a)
}

pub fn remove(db: &crate::db::Db, id: &str) -> Result<()> {
    db.with(|c| c.execute("DELETE FROM market_alerts WHERE id = ?1", [id]))?;
    Ok(())
}

/// Whether the price, from `last` to `now` with `high` and `low` between, crossed `level` the way asked.
pub fn crossed(direction: &str, level: f64, last: f64, high: f64, low: f64) -> bool {
    let up = last < level && high >= level;
    let down = last > level && low <= level;
    match direction {
        "up" => up,
        "down" => down,
        _ => up || down,
    }
}

/// What a symbol did since an alert was last checked: its last price, and its high and low since then.
#[derive(Clone, Copy, Debug)]
struct Seen {
    last: f64,
    high: f64,
    low: f64,
}

impl Markets {
    /// Checks the alerts that are due, and fires the ones crossed. A feed that does not answer is asked again at the next
    /// check, and is no failure. An alert is told only once that it fired is saved: one that is not is still on, and its
    /// crossing is found again at the next check, from where the last saved one ended. `Err`: what could not be read or
    /// saved, with the other alerts done.
    pub async fn check_alerts(&self, events: &crate::events::EventLog) -> crate::Result<()> {
        let alerts = all(&self.db)?;
        let now = crate::now_ms();
        let due = |a: &Alert| {
            let every = if CRYPTO.iter().any(|c| c.0 == a.symbol) {
                CRYPTO_EVERY
            } else if CURRENCIES.iter().any(|c| c.0 == a.symbol) {
                CURRENCY_EVERY
            } else {
                STOCK_EVERY
            };
            a.state == "on" && a.checked_at.is_none_or(|t| now - t >= every - 5_000)
        };
        let mine: Vec<Alert> = alerts.into_iter().filter(due).collect();
        if mine.is_empty() {
            return Ok(());
        }
        let mut went = Ok(());
        let mut symbols: Vec<String> = mine.iter().map(|a| a.symbol.clone()).collect();
        symbols.sort();
        symbols.dedup();
        let stocks: Vec<String> = symbols.iter().filter(|s| !CRYPTO.iter().any(|c| c.0 == s.as_str()) && !CURRENCIES.iter().any(|c| c.0 == s.as_str())).cloned().collect();
        let mut seen: std::collections::HashMap<String, Seen> = std::collections::HashMap::new();
        for s in symbols.iter().filter(|s| !stocks.contains(s)) {
            let since = mine.iter().filter(|a| &a.symbol == s).filter_map(|a| a.checked_at).min().unwrap_or(now);
            let interval = if CRYPTO.iter().any(|c| c.0 == s.as_str()) { 1 } else { 1440 };
            // Asked afresh: each symbol at most once a minute (an hour for currencies), whatever the window keeps.
            if let Ok(c) = self.candles(s, interval, true).await
                && let Some(last) = c.candles.last()
            {
                // The candles since the last check, the one it was in included.
                let range: Vec<_> = c.candles.iter().filter(|k| k.t + interval as i64 * 60_000 > since).collect();
                let high = range.iter().map(|k| k.h).fold(last.c, f64::max);
                let low = range.iter().map(|k| k.l).fold(last.c, f64::min);
                seen.insert(s.clone(), Seen { last: last.c, high, low });
            }
        }
        if !stocks.is_empty() {
            let tickers = stocks.iter().map(|s| s.to_ascii_lowercase()).collect::<Vec<_>>().join(",");
            if let Ok(said) = self.tiingo("/iex/", &[("tickers", tickers)]).await {
                for r in said.as_array().into_iter().flatten() {
                    let price = r["tngoLast"].as_f64().or(r["last"].as_f64());
                    if let (Some(t), Some(p)) = (r["ticker"].as_str(), price) {
                        seen.insert(t.to_ascii_uppercase(), Seen { last: p, high: p, low: p });
                    }
                }
            }
        }
        for a in mine {
            let Some(s) = seen.get(&a.symbol).copied() else { continue };
            let fire = a.last_price.is_some_and(|last| crossed(&a.direction, a.price, last, s.high, s.low));
            let state = if fire && !a.every_time { "fired" } else { "on" };
            let saved = self.db.with(|c| {
                c.execute(
                    "UPDATE market_alerts SET last_price = ?2, checked_at = ?3, state = ?4, fired_at = CASE WHEN ?5 THEN ?3 ELSE fired_at END, fired = fired + ?5 WHERE id = ?1",
                    rusqlite::params![a.id, s.last, now, state, fire as i64],
                )
            });
            if let Err(e) = saved {
                went = Err(crate::Error::Other(format!("The alert for {} could not be saved, so it is looked at again: {e}", a.symbol)));
                continue;
            }
            if fire {
                let way = match a.direction.as_str() {
                    "up" => "crossed up through",
                    "down" => "crossed down through",
                    _ => "crossed",
                };
                let data: Value = json!({
                    "id": a.id, "symbol": a.symbol, "level": a.price, "price": s.last, "direction": a.direction,
                    "message": a.message, "every_time": a.every_time,
                    "said": format!("{} {way} {}: now {}.{}", a.symbol, a.price, s.last, if a.message.is_empty() { String::new() } else { format!(" {}", a.message) }),
                });
                crate::jobs::tell(events, "markets.alert", &a.id, data);
            }
        }
        went
    }
}
