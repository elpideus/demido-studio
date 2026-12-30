//! Alerts (DECISIONS M29, M38; research note 63): told once or each time when a price crosses a level or a line drawn on
//! the chart, when it has moved by so many percent, when much is traded in a candle, or when an indicator crosses a
//! value, another line of its own or the price. They are the core's: checked whether a window is open or not, as
//! schedules are, and few requests are made for them. A pair of an exchange is followed by its public stream while an
//! alert is on (`live.rs`), so a price is known as it is crossed; while the stream is away, and for what was missed,
//! Kraken's minute candles are asked once a minute, whose highs and lows count. Rates are asked once an hour (they change
//! once a working day), stocks every five minutes with one request for all of them (Tiingo's top of book), within its
//! hour's 50. A fired alert is an event (`markets.alert`): a notice on the desktop, and in the window. Nothing is traded.
//!
//! A stock's price is of the shares there are: when they are split, the alerts set before are put on the new scale
//! (`Markets::after_splits`), and a fall that looks like a split fires nothing until it is known not to be one.

use std::collections::HashMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::catalogue::Source;
use super::history::bucket;
use super::live::LiveChart;
use super::{Candle, Markets, indicators, pine};
use crate::{Error, Result};

/// The core looks at the alerts this often in any case; and at once when a price that one is on moves, but not more often
/// than every second.
const LOOK_AGAIN: Duration = Duration::from_secs(30);
pub const LOOK_EVERY: Duration = Duration::from_secs(1);
/// How often each kind is asked.
const PAIR_EVERY: i64 = 60_000;
const RATE_EVERY: i64 = 3_600_000;
const STOCK_EVERY: i64 = 300_000;
/// One that fires each time does so once in this long at most: a price may cross its level many times in a minute.
const NOT_AGAIN_FOR: i64 = 60_000;
/// At most this many alerts kept on.
pub const MOST: usize = 200;
/// The candles a usual volume is worked out from.
const USUAL: usize = 20;
const DAY: i64 = 86_400_000;
/// What shares are usually split into, or put together from.
const SPLITS: &[f64] = &[1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 10.0, 12.0, 15.0, 20.0, 25.0, 30.0, 40.0, 50.0, 100.0];

/// A moment and a price.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = AlertPoint)]
pub struct Point {
    pub t: i64,
    pub p: f64,
}

/// What an alert is on, beside its level.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = AlertAbout)]
pub struct About {
    /// `percent`: since how long ago, in minutes; 1440 is since the last day's close.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<u32>,
    /// `volume`, `indicator`: the candles it is of, in minutes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval: Option<u32>,
    /// `volume`: the level is so many times what is usual (the mean of the 20 candles before), not an amount.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub usual: bool,
    /// `indicator`: a built-in one's id, or `own:` and the id of a script of the person's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// What its inputs are set to.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    #[schema(value_type = Object)]
    pub inputs: pine::Given,
    /// Which of its lines, by its title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// What it crosses: `price`, or another of its lines; the level when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub against: Option<String>,
    /// `volume`, `indicator`: only once the candle has closed, so that what is told is not taken back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub at_close: bool,
    /// `line`: two points of it. It goes on past them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<[Point; 2]>,
}

/// An alert.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Alert {
    pub id: String,
    pub symbol: String,
    /// `price`, `line`, `percent`, `volume` or `indicator`.
    pub kind: String,
    /// Its level: a price, percents, an amount traded, or an indicator's value.
    pub price: f64,
    /// `up` (crossing up, or a rise), `down`, or `cross` (either way).
    pub direction: String,
    /// Fires each time; otherwise once, and then it is off.
    pub every_time: bool,
    pub message: String,
    /// `on`, `fired` (once, done), `ended` (its time is over) or `off`.
    pub state: String,
    pub about: About,
    /// It is off from this moment on.
    pub ends_at: Option<i64>,
    /// What Demido changed about it, or what keeps it from being looked at, in words.
    pub note: Option<String>,
    /// The price at the last check, which the next is compared with.
    pub last_price: Option<f64>,
    /// What was compared last: the percents, the amount, the indicator's value.
    pub last_value: Option<f64>,
    pub checked_at: Option<i64>,
    pub fired_at: Option<i64>,
    pub fired: u32,
    pub created_at: i64,
    /// The last candle looked at, or fired for.
    #[serde(skip)]
    seen_t: Option<i64>,
    /// The shares its price is of are those of this moment.
    #[serde(skip)]
    scaled_at: i64,
    /// How often it was written: what was read before another change is not written over that.
    #[serde(skip)]
    edit: i64,
}

/// An alert as the person sets it.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct NewAlert {
    pub symbol: String,
    /// `price` when left out.
    #[serde(default)]
    pub kind: Option<String>,
    pub price: f64,
    #[serde(default = "cross")]
    pub direction: String,
    #[serde(default)]
    pub every_time: bool,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub about: About,
    #[serde(default)]
    pub ends_at: Option<i64>,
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
    /// In place of what it was on; its kind stays.
    pub about: Option<About>,
    /// When it ends; 0 for never.
    pub ends_at: Option<i64>,
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Alert> {
    let about: String = r.get(13)?;
    let created_at = r.get(11)?;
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
        created_at,
        kind: r.get(12)?,
        about: serde_json::from_str(&about).unwrap_or_default(),
        ends_at: r.get(14)?,
        note: r.get(15)?,
        last_value: r.get(16)?,
        seen_t: r.get(17)?,
        scaled_at: r.get::<_, Option<i64>>(18)?.unwrap_or(created_at),
        edit: r.get(19)?,
    })
}

const COLUMNS: &str = "id, symbol, price, direction, every_time, message, state, last_price, checked_at, fired_at, fired, created_at, kind, about, ends_at, note, last_value, seen_t, scaled_at, edit";

/// Every alert, the newest first.
pub fn all(db: &crate::db::Db) -> Result<Vec<Alert>> {
    db.with(|c| c.prepare(&format!("SELECT {COLUMNS} FROM market_alerts ORDER BY created_at DESC"))?.query_map([], row)?.collect())
}

fn one(db: &crate::db::Db, id: &str) -> Result<Alert> {
    all(db)?.into_iter().find(|a| a.id == id).ok_or_else(|| Error::NotFound("No such alert.".into()))
}

/// Writes an alert as it is: a new one (`edit` 0), or in place of the one that was read. `false`: it was changed or deleted
/// since then, and nothing was written. Looking at an alert may take as long as a feed takes to answer, and what the person
/// did meanwhile holds.
fn save(db: &crate::db::Db, a: &mut Alert) -> Result<bool> {
    let about = serde_json::to_string(&a.about).map_err(|e| Error::Other(e.to_string()))?;
    let wrote = db.with(|c| {
        c.execute(
            &format!(
                "INSERT INTO market_alerts ({COLUMNS}) SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20 + 1
                 WHERE ?20 = 0 OR EXISTS (SELECT 1 FROM market_alerts WHERE id = ?1)
                 ON CONFLICT (id) DO UPDATE SET price = ?3, direction = ?4, every_time = ?5, message = ?6, state = ?7, last_price = ?8, checked_at = ?9, fired_at = ?10,
                    fired = ?11, about = ?14, ends_at = ?15, note = ?16, last_value = ?17, seen_t = ?18, scaled_at = ?19, edit = ?20 + 1 WHERE edit = ?20"
            ),
            rusqlite::params![
                a.id,
                a.symbol,
                a.price,
                a.direction,
                a.every_time as i64,
                a.message,
                a.state,
                a.last_price,
                a.checked_at,
                a.fired_at,
                a.fired as i64,
                a.created_at,
                a.kind,
                about,
                a.ends_at,
                a.note,
                a.last_value,
                a.seen_t,
                a.scaled_at,
                a.edit
            ],
        )
    })?;
    a.edit += wrote as i64;
    Ok(wrote > 0)
}

pub fn remove(db: &crate::db::Db, id: &str) -> Result<()> {
    db.with(|c| c.execute("DELETE FROM market_alerts WHERE id = ?1", [id]))?;
    Ok(())
}

/// Whether a value, from `last` to now with `high` and `low` between, crossed `level` the way asked.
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

/// What came of looking at an alert.
#[derive(Default)]
struct Outcome {
    fire: Option<String>,
    /// The value now, for what is told.
    now: f64,
}

/// A number as it is said: short, and exact where it is small.
fn short(v: f64) -> String {
    let places = match v.abs() {
        x if x >= 1000.0 => 2,
        x if x >= 1.0 => 4,
        x if x > 0.0 => ((-x.log10()).ceil() as usize + 3).min(12),
        _ => 0,
    };
    let s = format!("{v:.places$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// "hourly", "5-minute": the candles an alert is of.
fn candles_of(interval: u32) -> String {
    match interval {
        1440 => "daily".into(),
        10080 => "weekly".into(),
        60 => "hourly".into(),
        m if m % 60 == 0 => format!("{}-hour", m / 60),
        m => format!("{m}-minute"),
    }
}

/// One of them: "an hour's candle".
fn a_candle(interval: u32) -> String {
    match interval {
        1440 => "a day's candle".into(),
        10080 => "a week's candle".into(),
        60 => "an hour's candle".into(),
        15 | 30 | 5 | 1 | 240 => format!("a {} candle", candles_of(interval)),
        m => format!("a candle of {m} minutes"),
    }
}

fn way(direction: &str, up: bool) -> &'static str {
    match direction {
        "cross" => "crossed",
        _ if up => "crossed up through",
        _ => "crossed down through",
    }
}

impl Alert {
    /// Whether it is on a price rather than on candles.
    fn on_price(&self) -> bool {
        matches!(self.kind.as_str(), "price" | "line" | "percent")
    }

    /// The level at a moment: a line's changes.
    fn level(&self, t: i64) -> f64 {
        match (self.kind.as_str(), &self.about.points) {
            ("line", Some([a, b])) if a.t != b.t => a.p + (b.p - a.p) * (t - a.t) as f64 / (b.t - a.t) as f64,
            _ => self.price,
        }
    }

    fn checked(&self) -> Result<()> {
        let said = |s: &str| Err(Error::Invalid(s.into()));
        if !["up", "down", "cross"].contains(&self.direction.as_str()) {
            return said("An alert's direction is up, down or cross.");
        }
        if !self.price.is_finite() {
            return said("An alert's level is a number.");
        }
        match self.kind.as_str() {
            "price" if self.price <= 0.0 => said("An alert's price is a number above 0."),
            "percent" if self.price <= 0.0 => said("How many percent is a number above 0: whether up or down is said beside it."),
            "percent" if !self.about.over.is_some_and(|m| [60, 240, 1440, 10080, 43200].contains(&m)) => said("A change in percent is over an hour, four hours, a day, a week or 30 days."),
            "volume" if self.price <= 0.0 => said("How much is traded is a number above 0."),
            "volume" | "indicator" if self.about.interval.is_none() => said("Say which candles the alert is of."),
            "indicator" if self.about.script.is_none() || self.about.line.is_none() => said("Say which indicator the alert is of, and which of its lines."),
            "line" if !self.about.points.is_some_and(|[a, b]| a.t != b.t && a.p.is_finite() && b.p.is_finite()) => said("A line is through two points at two times."),
            "price" | "percent" | "volume" | "indicator" | "line" => Ok(()),
            _ => said("An alert is on a price, a line, percents, volume or an indicator."),
        }
    }
}

impl Markets {
    /// Sets a new alert, on.
    pub async fn add_alert(&self, new: &NewAlert) -> Result<Alert> {
        let entry = self.entry_or_ask(&new.symbol).await?;
        let now = crate::now_ms();
        let mut a = Alert {
            id: uuid::Uuid::new_v4().simple().to_string()[..10].to_string(),
            symbol: entry.symbol.id.clone(),
            kind: new.kind.clone().unwrap_or_else(|| "price".into()),
            price: new.price,
            direction: new.direction.clone(),
            every_time: new.every_time,
            message: new.message.trim().chars().take(300).collect(),
            state: "on".into(),
            about: new.about.clone(),
            ends_at: new.ends_at.filter(|t| *t > 0),
            note: None,
            last_price: None,
            last_value: None,
            checked_at: None,
            fired_at: None,
            fired: 0,
            created_at: now,
            seen_t: None,
            scaled_at: now,
            edit: 0,
        };
        self.fits(&a)?;
        if a.ends_at.is_some_and(|t| t <= now) {
            return Err(Error::Invalid("An alert ends later than now.".into()));
        }
        if all(&self.db)?.iter().filter(|a| a.state == "on").count() >= MOST {
            return Err(Error::Invalid(format!("At most {MOST} alerts can be on at once.")));
        }
        save(&self.db, &mut a)?;
        self.live.alerted.notify_one();
        Ok(a)
    }

    /// Changes an alert. Turned on again, or on another level, it starts from what there is at its next check.
    pub fn change_alert(&self, id: &str, ch: &AlertChange) -> Result<Alert> {
        loop {
            // A check wrote down what it saw between the reading and the writing: the change is made to that.
            if let Some(a) = self.changed_alert(one(&self.db, id)?, ch)? {
                return Ok(a);
            }
        }
    }

    fn changed_alert(&self, mut a: Alert, ch: &AlertChange) -> Result<Option<Alert>> {
        let now = crate::now_ms();
        let mut anew = false;
        if let Some(p) = ch.price {
            a.price = p;
            anew = true;
        }
        if let Some(about) = &ch.about {
            anew |= a.about != *about;
            a.about = about.clone();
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
        if let Some(t) = ch.ends_at {
            a.ends_at = Some(t).filter(|t| *t > 0);
        }
        if let Some(s) = &ch.state {
            if s != "on" && s != "off" {
                return Err(Error::Invalid("An alert is turned on or off.".into()));
            }
            anew |= s == "on" && a.state != "on";
            // Its time was over: turned on again, it has no end until one is said.
            if s == "on" && a.ends_at.is_some_and(|t| t <= now) {
                a.ends_at = None;
            }
            a.state = s.clone();
        }
        if anew {
            (a.last_price, a.last_value, a.checked_at, a.seen_t, a.note, a.scaled_at) = (None, None, None, None, None, now);
        }
        self.fits(&a)?;
        if !save(&self.db, &mut a)? {
            return Ok(None);
        }
        self.live.alerted.notify_one();
        Ok(Some(a))
    }

    /// Whether what an alert says makes sense, and is about something there is.
    fn fits(&self, a: &Alert) -> Result<()> {
        a.checked()?;
        let entry = self.entry(&a.symbol).ok_or_else(|| Error::NotFound(format!("Demido has no prices for \"{}\".", a.symbol)))?;
        if let Some(i) = a.about.interval.filter(|i| !entry.symbol.intervals.contains(i)) {
            return Err(Error::Invalid(format!("{} has no candles of {i} minutes.", a.symbol)));
        }
        if a.kind == "volume" && matches!(entry.source, Source::Rates { .. }) {
            return Err(Error::Invalid(format!("{} is a daily rate: nothing says how much is traded.", a.symbol)));
        }
        if a.kind == "percent" && a.about.over.is_some_and(|m| m < 1440) && entry.symbol.intervals == [1440] {
            return Err(Error::Invalid(format!("{} has one rate a day: its change is over a day or more.", a.symbol)));
        }
        match &a.about.script {
            Some(id) if a.kind == "indicator" => self.script_of(id).map(|_| ()),
            _ => Ok(()),
        }
    }

    fn script_of(&self, id: &str) -> Result<String> {
        match id.strip_prefix("own:") {
            Some(own) => super::scripts(&self.db)?.into_iter().find(|s| s.id == own).map(|s| s.source).ok_or_else(|| Error::NotFound("The script it is of was deleted.".into())),
            None => indicators::built_in(id).map(|b| b.source.to_string()).ok_or_else(|| Error::NotFound(format!("Demido has no indicator \"{id}\"."))),
        }
    }

    /// Waits until there is a reason to look at the alerts (a price that one is on moved, one was set, or half a minute is
    /// over), and looks.
    pub async fn look_at_alerts(&self, events: &crate::events::EventLog) -> Result<()> {
        tokio::select! {
            _ = self.live.alerted.notified() => {}
            _ = tokio::time::sleep(LOOK_AGAIN) => {}
        }
        self.check_alerts(events).await
    }

    /// Says to the streams what the alerts that are on are of.
    fn follow_alerts(&self, alerts: &[Alert]) {
        let on = || alerts.iter().filter(|a| a.state == "on");
        let charts = on().filter(|a| !a.on_price()).filter_map(|a| Some(LiveChart { symbol: a.symbol.clone(), interval: a.about.interval? })).collect();
        self.live.look("alerts", charts, on().filter(|a| a.on_price()).map(|a| a.symbol.clone()).collect(), true);
    }

    /// Checks the alerts that are due, and fires those that are met. A feed that does not answer is asked again at the
    /// next check, and is no failure. An alert is told only once that it fired is saved: one that is not is still on, and
    /// its crossing is found again at the next check, from where the last saved one ended. `Err`: what could not be read
    /// or saved, with the other alerts done.
    pub async fn check_alerts(&self, events: &crate::events::EventLog) -> Result<()> {
        let mut alerts = all(&self.db)?;
        let now = crate::now_ms();
        let mut went = Ok(());
        for a in alerts.iter_mut().filter(|a| a.state == "on" && a.ends_at.is_some_and(|t| t <= now)) {
            a.state = "ended".into();
            save(&self.db, a)?;
            events.tell("markets.alerts", Some(&a.id), json!({ "changed": true }));
        }
        self.follow_alerts(&alerts);
        alerts.retain(|a| a.state == "on");
        let mut by_symbol: HashMap<String, Vec<Alert>> = HashMap::new();
        for a in alerts {
            by_symbol.entry(a.symbol.clone()).or_default().push(a);
        }
        let due = |a: &Alert, every: i64| a.checked_at.is_none_or(|t| now - t >= every - 5_000);
        // One request for all the stocks that are due.
        let stocks: Vec<&String> =
            by_symbol.iter().filter(|(s, mine)| self.entry(s).is_some_and(|e| e.source == Source::Stock) && mine.iter().any(|a| a.on_price() && due(a, STOCK_EVERY))).map(|(s, _)| s).collect();
        let quotes = self.stock_quotes(&stocks).await;
        for (symbol, mut mine) in by_symbol {
            let Some(entry) = self.entry(&symbol) else { continue };
            let (priced, others): (Vec<Alert>, Vec<Alert>) = mine.drain(..).partition(Alert::on_price);
            let seen = match &entry.source {
                Source::Stock => quotes.get(&symbol).map(|p| Seen { last: *p, high: *p, low: *p }),
                _ if priced.is_empty() => None,
                source => self.pair_seen(&symbol, &priced, now, source).await,
            };
            if let Some(seen) = seen {
                let mut priced = priced;
                let held_back = entry.source == Source::Stock && !self.after_splits(&symbol, &mut priced, seen.last, now, events).await?;
                if !held_back {
                    for a in priced {
                        went = went.and(self.judge_price(a, seen, now, events).await);
                    }
                    self.live.looked_at(&symbol);
                }
            }
            let every = if entry.source == Source::Stock { STOCK_EVERY } else { PAIR_EVERY / 3 };
            for a in others.into_iter().filter(|a| due(a, every)) {
                went = went.and(self.judge_candles(a, now, events).await);
            }
        }
        went
    }

    /// Several stocks' prices, in one request; none when it is not answered.
    async fn stock_quotes(&self, stocks: &[&String]) -> HashMap<String, f64> {
        if stocks.is_empty() {
            return HashMap::new();
        }
        let tickers = stocks.iter().map(|s| s.to_ascii_lowercase()).collect::<Vec<_>>().join(",");
        let said = self.tiingo("/iex/", &[("tickers", tickers)]).await.unwrap_or(Value::Null);
        said.as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| Some((r["ticker"].as_str()?.to_ascii_uppercase(), r["tngoLast"].as_f64().or(r["last"].as_f64()).filter(|p| p.is_finite() && *p > 0.0)?)))
            .collect()
    }

    /// What a pair or a rate did since its alerts were last looked at. `None`: nothing to look at now.
    async fn pair_seen(&self, symbol: &str, mine: &[Alert], now: i64, source: &Source) -> Option<Seen> {
        let every = if matches!(source, Source::Rates { .. }) { RATE_EVERY } else { PAIR_EVERY };
        let due = mine.iter().any(|a| a.checked_at.is_none_or(|t| now - t >= every - 5_000));
        // The stream has it, when it followed without a break since every one of them was last looked at.
        if let Some(m) = self.live.moved(symbol)
            && mine.iter().all(|a| a.checked_at.is_some_and(|t| t >= m.since))
        {
            // Written down once a minute, and at once when there is something to tell.
            let met = || mine.iter().any(|a| a.kind == "percent" || a.last_price.is_some_and(|last| crossed("cross", a.level(now), last, m.high, m.low)));
            return (due || met()).then_some(Seen { last: m.last, high: m.high, low: m.low });
        }
        // A new alert only learns the price at first: the stream's own will do.
        if let Some(m) = self.live.moved(symbol)
            && mine.iter().all(|a| a.checked_at.is_none_or(|t| t >= m.since))
        {
            return Some(Seen { last: m.last, high: m.high, low: m.low });
        }
        if !due {
            return None;
        }
        let since = mine.iter().filter_map(|a| a.checked_at).min().unwrap_or(now);
        let interval = if every == PAIR_EVERY { 1 } else { 1440 };
        // Asked afresh: each symbol at most once a minute (an hour for a rate), whatever the window keeps.
        let c = self.candles(symbol, interval, true).await.ok()?;
        let last = c.candles.last()?;
        // The candles since the last check, the one it was in included.
        let range = || c.candles.iter().filter(|k| k.t + interval as i64 * 60_000 > since);
        Some(Seen { last: last.c, high: range().map(|k| k.h).fold(last.c, f64::max), low: range().map(|k| k.l).fold(last.c, f64::min) })
    }

    async fn judge_price(&self, mut a: Alert, seen: Seen, now: i64, events: &crate::events::EventLog) -> Result<()> {
        let mut out = Outcome { now: seen.last, ..Outcome::default() };
        let (level, symbol) = (a.level(now), a.symbol.clone());
        match a.kind.as_str() {
            "percent" => {
                let Some(from) = self.price_before(&symbol, a.about.over.unwrap_or(1440), now).await else { return Ok(()) };
                let percent = |p: f64| (p - from) / from * 100.0;
                let (last, high, low) = (percent(seen.last), percent(seen.high), percent(seen.low));
                let up = a.direction != "down" && high >= a.price;
                let down = a.direction != "up" && low <= -a.price;
                // Told when it comes to be so, not again and again while it is; one set when it already is, at once.
                let was = a.last_value.is_some_and(|v| a.direction != "down" && v >= a.price || a.direction != "up" && v <= -a.price);
                if (up || down) && !was {
                    let over = match a.about.over.unwrap_or(1440) {
                        60 => "in an hour",
                        240 => "in four hours",
                        1440 => "since the last day's close",
                        10080 => "in a week",
                        _ => "in 30 days",
                    };
                    let moved = if up { high } else { low };
                    out.fire = Some(format!("{symbol} is {} {}% {over}: now {}.", if moved >= 0.0 { "up" } else { "down" }, short((moved.abs() * 100.0).round() / 100.0), short(seen.last)));
                }
                a.last_value = Some(if up {
                    high.max(last)
                } else if down {
                    low.min(last)
                } else {
                    last
                });
                // Back under it, it can be told again.
                if was && last.abs() < a.price {
                    a.last_value = Some(last);
                }
            }
            kind => {
                // A line has moved since the last look: the last price is as far from it now as it was from it then.
                let last = a.last_price.map(|p| p - a.level(a.checked_at.unwrap_or(now)) + level);
                if last.is_some_and(|last| crossed(&a.direction, level, last, seen.high, seen.low)) {
                    let up = last.is_some_and(|l| l < level);
                    let what = if kind == "line" { format!("your line at {}", short(level)) } else { a.price.to_string() };
                    out.fire = Some(format!("{symbol} {} {what}: now {}.", way(&a.direction, up), seen.last));
                }
            }
        }
        a.last_price = Some(seen.last);
        self.settle(a, out, now, events)
    }

    /// The close a change in percent is from: so long ago, or the last day's.
    async fn price_before(&self, symbol: &str, over: u32, now: i64) -> Option<f64> {
        let entry = self.entry(symbol)?;
        let rate = matches!(entry.source, Source::Rates { .. });
        // Days ago it is the same all day long.
        let today = if rate { now / RATE_EVERY } else { bucket(now, 1440) };
        let key = (symbol.to_string(), over);
        if over >= 1440
            && let Some((day, p)) = self.live.before.lock().unwrap_or_else(|e| e.into_inner()).get(&key)
            && *day == today
        {
            return Some(*p);
        }
        let interval = match over {
            60 => 5,
            240 => 15,
            _ => 1440,
        };
        let c = self.candles(symbol, interval, false).await.ok()?.candles;
        if over < 1440 {
            let at = now - over as i64 * 60_000;
            return c.iter().rev().find(|k| k.t <= at).map(|k| k.o).filter(|p| *p > 0.0);
        }
        let anchor = if rate { c.last()?.t } else { today };
        let from = anchor - (over as i64 / 1440 - 1) * DAY;
        let p = c.iter().rev().find(|k| k.t < from).map(|k| k.c).filter(|p| *p > 0.0)?;
        self.live.before.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (today, p));
        Some(p)
    }

    /// An alert on candles: how much was traded in one, or what an indicator does over them.
    async fn judge_candles(&self, mut a: Alert, now: i64, events: &crate::events::EventLog) -> Result<()> {
        let interval = a.about.interval.unwrap_or(1440);
        let step = interval as i64 * 60_000;
        // Nothing closed since the last look: nothing is asked for.
        if a.about.at_close && a.seen_t.is_some_and(|t| now < t + 2 * step) {
            return Ok(());
        }
        let Ok(got) = self.candles(&a.symbol, interval, false).await else { return Ok(()) };
        let mut bars = got.candles;
        // The one being made now is not looked at when only a closed one counts.
        if a.about.at_close {
            bars.retain(|c| c.t + step <= now);
        }
        let Some(newest) = bars.last().map(|c| c.t) else { return Ok(()) };
        let first_look = a.seen_t.is_none();
        let seen = a.seen_t.unwrap_or(if a.about.at_close { newest } else { newest - 1 });
        let mut out = Outcome::default();
        let noted = a.note.clone();
        let judged = if a.kind == "volume" { Ok(traded(&a, &bars, seen)) } else { self.indicated(&a, &bars, seen).await };
        match judged {
            Ok((fire, value)) => {
                a.note = None;
                a.last_value = value;
                out.now = value.unwrap_or(f64::NAN);
                if let Some((t, said)) = fire {
                    out.fire = Some(said);
                    a.seen_t = Some(t.max(if a.about.at_close { newest } else { t }));
                } else if a.about.at_close || first_look {
                    a.seen_t = Some(seen.max(if a.about.at_close { newest } else { seen }));
                }
            }
            Err(e) => a.note = Some(format!("It is not looked at: {e}")),
        }
        if a.note != noted {
            events.tell("markets.alerts", Some(&a.id), json!({ "changed": true }));
        }
        self.settle(a, out, now, events)
    }

    /// Whether an indicator crossed what it is watched for after the candle of a time; and its value now.
    async fn indicated(&self, a: &Alert, bars: &[Candle], seen: i64) -> Result<(Option<(i64, String)>, Option<f64>)> {
        let source = self.script_of(a.about.script.as_deref().unwrap_or_default())?;
        let entry = self.entry_or_ask(&a.symbol).await?;
        let of = super::Candles { symbol: a.symbol.clone(), interval: a.about.interval.unwrap_or(1440), from: String::new(), candles: bars.to_vec(), age_ms: 0 };
        let ctx = pine::Context { whole_units: entry.source == Source::Stock, mintick: super::price_step(&entry, &of) };
        let inputs = a.about.inputs.clone();
        let bars = of.candles;
        let (bars, ran) = tokio::task::spawn_blocking(move || {
            let ran = pine::run_given(&source, &bars, ctx, &inputs);
            (bars, ran)
        })
        .await
        .map_err(|e| Error::Other(e.to_string()))?;
        let ran = ran.map_err(|e| Error::Invalid(e.to_string()))?;
        let line = |title: &str| ran.plots.iter().find(|p| p.title == title).ok_or_else(|| Error::NotFound(format!("the indicator has no line \"{title}\".")));
        let name = a.about.line.as_deref().unwrap_or_default();
        let mine = &line(name)?.values;
        let (other, called): (Vec<Option<f64>>, String) = match a.about.against.as_deref() {
            None => (vec![Some(a.price); bars.len()], short(a.price)),
            Some("price") => (bars.iter().map(|c| Some(c.c)).collect(), "the price".into()),
            Some(title) => (line(title)?.values.clone(), title.to_string()),
        };
        let at = |i: usize| Some((mine[i]?, other[i]?));
        let value = mine.last().copied().flatten();
        for i in (1..bars.len()).rev().take_while(|i| bars[*i].t > seen) {
            let (Some((was, level_was)), Some((is, level))) = (at(i - 1), at(i)) else { continue };
            let up = was <= level_was && is > level;
            let down = was >= level_was && is < level;
            if up && a.direction != "down" || down && a.direction != "up" {
                let candles = candles_of(a.about.interval.unwrap_or(1440));
                return Ok((Some((bars[i].t, format!("{} {name} {} {called} on the {candles} candles: now {}.", a.symbol, way(if up { "up" } else { "down" }, up), short(is)))), value));
            }
        }
        Ok((None, value))
    }

    /// Writes down how an alert stands after a look, and tells it when it fired.
    fn settle(&self, mut a: Alert, out: Outcome, now: i64, events: &crate::events::EventLog) -> Result<()> {
        let fire = out.fire.filter(|_| !(a.every_time && a.fired_at.is_some_and(|t| now - t < NOT_AGAIN_FOR)));
        a.checked_at = Some(now);
        if fire.is_some() {
            a.fired_at = Some(now);
            a.fired += 1;
            if !a.every_time {
                a.state = "fired".into();
            }
        }
        match save(&self.db, &mut a) {
            Ok(true) => {}
            // Changed, turned off or deleted while it was looked at: what was seen was of another alert than there is now.
            Ok(false) => return Ok(()),
            Err(e) => return Err(Error::Other(format!("The alert for {} could not be saved, so it is looked at again: {e}", a.symbol))),
        }
        if let Some(said) = fire {
            let said = if a.message.is_empty() { said } else { format!("{said} {}", a.message) };
            let data = json!({
                "id": a.id, "symbol": a.symbol, "kind": a.kind, "level": a.level(now), "price": out.now, "direction": a.direction,
                "message": a.message, "every_time": a.every_time, "said": said,
            });
            crate::jobs::tell(events, "markets.alert", &a.id, data);
        }
        Ok(())
    }

    /// Puts a stock's alerts on the scale its shares have now, asking which splits there were when there may have been
    /// one. `false`: the price fell or rose as at a split of today, which nobody can say yet: the alerts wait, and the
    /// person is told once.
    async fn after_splits(&self, ticker: &str, mine: &mut [Alert], price: f64, now: i64, events: &crate::events::EventLog) -> Result<bool> {
        let last = mine.iter().filter_map(|a| Some((a.checked_at?, a.last_price?))).max_by_key(|l| l.0);
        let apart = |p: f64| (p / price).max(price / p);
        if let Some((at, before)) = last {
            let away = super::splits::trading_day(now) - super::splits::trading_day(at) > DAY;
            if apart(before) > super::splits::MAY_BE_A_SPLIT || away {
                self.ask_for_splits(ticker, at, now).await;
            }
        }
        for a in mine.iter_mut() {
            let factor = self.split_since(ticker, a.scaled_at)?;
            if factor == 1.0 {
                continue;
            }
            let was = a.price;
            if a.kind == "price" || a.kind == "line" {
                a.price /= factor;
                for p in a.about.points.iter_mut().flatten() {
                    p.p /= factor;
                }
                let how = if factor > 1.0 { format!("{} for 1", short(factor)) } else { format!("1 for {}", short(1.0 / factor)) };
                a.note = Some(if a.kind == "price" {
                    format!("Its price went from {} to {} when the shares were split, {how}.", short(was), short(a.price))
                } else {
                    format!("Its line was moved when the shares were split, {how}.")
                });
            }
            a.last_price = a.last_price.map(|p| p / factor);
            a.scaled_at = now;
            save(&self.db, a)?;
            events.tell("markets.alerts", Some(&a.id), json!({ "changed": true }));
        }
        let Some((_, before)) = mine.iter().filter_map(|a| Some((a.checked_at?, a.last_price?))).max_by_key(|l| l.0) else { return Ok(true) };
        let like_one = SPLITS.iter().any(|s| (apart(before) / s - 1.0).abs() < 0.05);
        if !like_one || self.splits_known_at(ticker, now)? {
            // It was none after all: what is said of it goes.
            for a in mine.iter_mut().filter(|a| a.note.as_deref().is_some_and(|n| n.starts_with(WAITS))) {
                a.note = None;
            }
            return Ok(true);
        }
        let told = mine.iter().any(|a| a.note.as_deref().is_some_and(|n| n.starts_with(WAITS)));
        for a in mine.iter_mut().filter(|a| !a.note.as_deref().is_some_and(|n| n.starts_with(WAITS))) {
            a.note = Some(format!("{WAITS} the price went from {} to {} at once, as at a split of the shares, and that is known only after the day.", short(before), short(price)));
            save(&self.db, a)?;
        }
        if !told {
            let said = format!("{ticker} went from {} to {} at once, as at a split of the shares. Your alerts on it wait until that is known.", short(before), short(price));
            crate::jobs::tell(
                events,
                "markets.alert",
                &mine[0].id,
                json!({ "id": mine[0].id, "symbol": ticker, "kind": "split", "level": before, "price": price, "direction": "cross", "message": "", "every_time": true, "said": said }),
            );
        }
        Ok(false)
    }
}

/// How a note begins that says why an alert waits.
const WAITS: &str = "It waits:";

/// Whether much was traded in a candle after that of a time; and how much, or how many times the usual.
fn traded(a: &Alert, bars: &[Candle], seen: i64) -> (Option<(i64, String)>, Option<f64>) {
    let value = |i: usize| {
        if !a.about.usual {
            return Some(bars[i].v);
        }
        let before = &bars[i.checked_sub(USUAL)?..i];
        let usual = before.iter().map(|c| c.v).sum::<f64>() / USUAL as f64;
        (usual > 0.0).then(|| bars[i].v / usual)
    };
    let now = bars.len().checked_sub(1).and_then(value);
    for i in (0..bars.len()).rev().take_while(|i| bars[*i].t > seen) {
        let Some(v) = value(i).filter(|v| *v >= a.price) else { continue };
        let candle = a_candle(a.about.interval.unwrap_or(1440));
        let said = if a.about.usual {
            format!("{} traded {} times as much as usual in {candle}: {}.", a.symbol, short((v * 10.0).round() / 10.0), short(bars[i].v))
        } else {
            format!("{} traded {} in {candle}, over {}.", a.symbol, short(v), short(a.price))
        };
        return (Some((bars[i].t, said)), now);
    }
    (None, now)
}

#[cfg(test)]
mod tests;
