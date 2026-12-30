//! Alerts on more than a price, and a stock's across a split, against stand-ins of Kraken and Tiingo whose prices the test
//! sets.

use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query};
use axum::routing::get;

use super::super::{Feeds, TIINGO_KEY};
use super::*;
use crate::events::EventLog;

const HOUR: i64 = 3_600_000;

/// What the stand-ins say.
#[derive(Default)]
struct Said {
    /// Kraken's candles, by interval.
    candles: HashMap<u32, Vec<Candle>>,
    /// A stock's price now, and its splits, as (day, shares for one), once they are known.
    quote: f64,
    splits: Vec<(i64, f64)>,
    /// The last day Tiingo's days have.
    days_to: i64,
    asked: Vec<String>,
}

struct World {
    m: Markets,
    events: Arc<EventLog>,
    said: Arc<Mutex<Said>>,
    _home: crate::testing::TempDir,
}

async fn world() -> World {
    let said: Arc<Mutex<Said>> = Arc::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let (a, b, c) = (said.clone(), said.clone(), said.clone());
    let app = axum::Router::new()
        .route(
            "/0/public/OHLC",
            get(move |Query(q): Query<HashMap<String, String>>| {
                let mut s = a.lock().unwrap();
                s.asked.push(format!("kraken {}", q["interval"]));
                let rows: Vec<Value> = s
                    .candles
                    .get(&q["interval"].parse().unwrap())
                    .into_iter()
                    .flatten()
                    .map(|k| json!([k.t / 1000, k.o.to_string(), k.h.to_string(), k.l.to_string(), k.c.to_string(), "0", k.v.to_string(), 1]))
                    .collect();
                async move { axum::Json(json!({ "error": [], "result": { "PAIR": rows, "last": 0 } })) }
            }),
        )
        .route(
            "/iex/",
            get(move |Query(q): Query<HashMap<String, String>>| {
                let mut s = b.lock().unwrap();
                s.asked.push(format!("quotes {}", q["tickers"]));
                let rows: Vec<Value> = q["tickers"].split(',').map(|t| json!({ "ticker": t.to_uppercase(), "tngoLast": s.quote })).collect();
                async move { axum::Json(json!(rows)) }
            }),
        )
        .route(
            "/tiingo/daily/{ticker}/prices",
            get(move |Path(_): Path<String>, Query(q): Query<HashMap<String, String>>| {
                let mut s = c.lock().unwrap();
                s.asked.push(format!("days {}", q["startDate"]));
                let mut t = format!("{}T00:00:00Z", q["startDate"]).parse::<jiff::Timestamp>().unwrap().as_millisecond();
                let mut rows = Vec::new();
                while t <= s.days_to {
                    let factor = s.splits.iter().find(|x| x.0 == t).map_or(1.0, |x| x.1);
                    rows.push(json!({ "date": jiff::Timestamp::from_millisecond(t).unwrap().to_string(), "open": 1.0, "high": 1.0, "low": 1.0, "close": 1.0, "volume": 1, "splitFactor": factor }));
                    t += DAY;
                }
                async move { axum::Json(json!(rows)) }
            }),
        );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let home = crate::testing::TempDir::new("demido-alerts");
    let vault = Arc::new(crate::vault::Vault::in_file(&home));
    vault.put(TIINGO_KEY, "tiingo-test-token-1234").unwrap();
    let db = Arc::new(crate::db::Db::memory().unwrap());
    World { m: Markets::new(Feeds::at(&at), db.clone()).with_vault(vault), events: Arc::new(EventLog::new(db)), said, _home: home }
}

impl World {
    /// What was told, in words.
    fn told(&self) -> Vec<String> {
        self.events.after(0, 100).unwrap().into_iter().filter(|e| e.kind == "markets.alert").map(|e| e.data["said"].as_str().unwrap_or_default().to_string()).collect()
    }
    /// A look, as if so much time had gone by since the last one.
    async fn look(&self, later: i64) {
        self.m.db.with(|c| c.execute("UPDATE market_alerts SET checked_at = checked_at - ?1, fired_at = fired_at - ?1", [later])).unwrap();
        self.m.kept.lock().unwrap().clear();
        self.m.check_alerts(&self.events).await.unwrap();
    }
    fn alert(&self, id: &str) -> Alert {
        one(&self.m.db, id).unwrap()
    }
    fn set(&self, interval: u32, candles: Vec<Candle>) {
        self.said.lock().unwrap().candles.insert(interval, candles);
    }
    fn asked(&self, what: &str) -> usize {
        self.said.lock().unwrap().asked.iter().filter(|a| a.starts_with(what)).count()
    }
}

fn flat(t: i64, p: f64, v: f64) -> Candle {
    Candle { t, o: p, h: p, l: p, c: p, v }
}

fn new(kind: &str, price: f64, direction: &str, about: About) -> NewAlert {
    NewAlert { symbol: "BTC/EUR".into(), kind: Some(kind.into()), price, direction: direction.into(), about, ..Default::default() }
}

#[tokio::test]
async fn a_change_in_percent_is_told_when_it_comes_to_be_so_and_again_only_after_it_was_not() {
    let w = world().await;
    let (now, today) = (crate::now_ms(), bucket(crate::now_ms(), 1440));
    w.set(1440, vec![flat(today - 2 * DAY, 90.0, 1.0), flat(today - DAY, 100.0, 1.0), flat(today, 101.0, 1.0)]);
    w.set(1, vec![flat(now - 60_000, 101.0, 1.0)]);
    let up = w.m.add_alert(&NewAlert { every_time: true, ..new("percent", 5.0, "up", About { over: Some(1440), ..Default::default() }) }).await.unwrap();
    let either = w.m.add_alert(&new("percent", 5.0, "cross", About { over: Some(1440), ..Default::default() })).await.unwrap();
    w.look(0).await;
    assert!(w.told().is_empty(), "one percent is not five");
    w.set(1, vec![flat(now - 1000, 106.0, 1.0)]);
    w.look(120_000).await;
    assert_eq!(w.told(), vec!["BTC/EUR is up 6% since the last day's close: now 106."; 2]);
    w.look(120_000).await;
    assert_eq!(w.told().len(), 2, "still up, and told already");
    assert_eq!((w.alert(&up.id).state.as_str(), w.alert(&either.id).state.as_str()), ("on", "fired"));
    // Down again, and up again.
    w.set(1, vec![flat(now - 1000, 102.0, 1.0)]);
    w.look(120_000).await;
    w.set(1, vec![flat(now - 1000, 107.0, 1.0)]);
    w.look(120_000).await;
    assert_eq!(w.told().len(), 3);
    // A day's close is asked for once a day, not at each look.
    assert_eq!(w.asked("kraken 1440"), 1);
}

#[tokio::test]
async fn much_traded_is_told_once_a_candle_and_only_a_closed_one_when_asked() {
    let w = world().await;
    let start = bucket(crate::now_ms(), 60);
    let candles = |newest: f64, last_closed: f64| -> Vec<Candle> {
        (0..30)
            .map(|k| {
                flat(
                    start - (29 - k) * HOUR,
                    100.0,
                    if k == 29 {
                        newest
                    } else if k == 28 {
                        last_closed
                    } else {
                        10.0
                    },
                )
            })
            .collect()
    };
    w.set(60, candles(12.0, 10.0));
    let amount = w.m.add_alert(&NewAlert { every_time: true, ..new("volume", 40.0, "up", About { interval: Some(60), ..Default::default() }) }).await.unwrap();
    let usual = w.m.add_alert(&new("volume", 3.0, "up", About { interval: Some(60), usual: true, ..Default::default() })).await.unwrap();
    let closed = w.m.add_alert(&new("volume", 40.0, "up", About { interval: Some(60), at_close: true, ..Default::default() })).await.unwrap();
    w.look(0).await;
    assert!(w.told().is_empty());
    w.set(60, candles(45.0, 10.0));
    w.look(120_000).await;
    let mut told = w.told();
    told.sort();
    assert_eq!(told, ["BTC/EUR traded 4.5 times as much as usual in an hour's candle: 45.", "BTC/EUR traded 45 in an hour's candle, over 40."]);
    w.look(120_000).await;
    assert_eq!(w.told().len(), 2, "once a candle");
    assert_eq!((w.alert(&usual.id).state.as_str(), w.alert(&closed.id).state.as_str(), w.alert(&amount.id).fired), ("fired", "on", 1));
    // The candle closes with that much.
    w.set(60, candles(5.0, 50.0));
    w.m.db.with(|c| c.execute("UPDATE market_alerts SET seen_t = seen_t - ?1", [HOUR])).unwrap();
    w.look(120_000).await;
    assert_eq!(w.alert(&closed.id).state, "fired");
}

#[tokio::test]
async fn an_indicator_is_watched_for_crossing_a_value_the_price_or_a_line_of_its_own() {
    let w = world().await;
    let start = bucket(crate::now_ms(), 60);
    // It falls faster and faster, so that MACD is under its signal, and turns up in the candles that closed last.
    let falls = |turned: bool| -> Vec<Candle> { (0..80).map(|k| flat(start - (79 - k) * HOUR, if turned && k >= 76 { 200.0 } else { 180.0 - k as f64 - (k * k) as f64 / 100.0 }, 1.0)).collect() };
    w.set(60, falls(false));
    let about = |script: &str, line: &str, against: Option<&str>| About {
        interval: Some(60),
        script: Some(script.into()),
        line: Some(line.into()),
        against: against.map(Into::into),
        at_close: true,
        inputs: [("Length".to_string(), json!(10))].into(),
        ..Default::default()
    };
    let rsi = w.m.add_alert(&new("indicator", 50.0, "up", about("rsi14", "RSI", None))).await.unwrap();
    let price = w.m.add_alert(&new("indicator", 0.0, "down", about("ema20", "EMA", Some("price")))).await.unwrap();
    let own = w.m.add_alert(&new("indicator", 0.0, "cross", about("macd", "MACD", Some("Signal")))).await.unwrap();
    let wrong = w.m.add_alert(&new("indicator", 0.0, "cross", about("macd", "Weather", None))).await.unwrap();
    assert!(w.m.add_alert(&new("indicator", 0.0, "cross", about("nothing", "x", None))).await.unwrap_err().to_string().contains("no indicator"));
    w.look(0).await;
    assert!(w.told().is_empty());
    assert!(w.alert(&wrong.id).note.unwrap().contains("no line \"Weather\""), "said in the list, not in the log alone");
    let asked = w.asked("kraken");
    w.look(120_000).await;
    assert_eq!(w.asked("kraken") - asked, 1, "nothing closed since: only the one that could not be looked at asks");
    w.set(60, falls(true));
    w.m.db.with(|c| c.execute("UPDATE market_alerts SET seen_t = seen_t - ?1", [5 * HOUR])).unwrap();
    w.look(120_000).await;
    for id in [&rsi.id, &price.id, &own.id] {
        assert_eq!(w.alert(id).state, "fired", "{:?} {:?}", w.alert(id), w.told());
    }
    assert!(w.told().iter().any(|t| t.starts_with("BTC/EUR RSI crossed up through 50 on the hourly candles: now ")), "{:?}", w.told());
    assert!(w.told().iter().any(|t| t.starts_with("BTC/EUR EMA crossed down through the price")), "{:?}", w.told());
}

#[tokio::test]
async fn an_alert_ends_and_one_on_a_drawn_line_follows_it() {
    let w = world().await;
    let now = crate::now_ms();
    w.set(1, vec![flat(now - 60_000, 100.0, 1.0)]);
    // The line rises from 100 to 110 in the ten minutes around now: it is at 105.
    let line = About { points: Some([Point { t: now - 300_000, p: 100.0 }, Point { t: now + 300_000, p: 110.0 }]), ..Default::default() };
    let drawn = w.m.add_alert(&new("line", 0.0, "up", line)).await.unwrap();
    let soon = w.m.add_alert(&NewAlert { ends_at: Some(now + 60_000), ..new("price", 104.0, "up", About::default()) }).await.unwrap();
    assert!(w.m.add_alert(&NewAlert { ends_at: Some(now - 1), ..new("price", 104.0, "up", About::default()) }).await.is_err());
    w.look(0).await;
    w.m.db.with(|c| c.execute("UPDATE market_alerts SET ends_at = ?1 WHERE id = ?2", rusqlite::params![now - 1, soon.id])).unwrap();
    w.set(1, vec![flat(now - 1000, 106.0, 1.0)]);
    w.look(120_000).await;
    let told = w.told();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].starts_with("BTC/EUR crossed up through your line at 105"), "{told:?}");
    assert_eq!((w.alert(&drawn.id).state.as_str(), w.alert(&soon.id).state.as_str()), ("fired", "ended"));
    // Turned on again, its old end is gone.
    assert_eq!(w.m.change_alert(&soon.id, &AlertChange { state: Some("on".into()), ..Default::default() }).unwrap().ends_at, None);
}

fn stock(price: f64, direction: &str) -> NewAlert {
    NewAlert { symbol: "NVDA".into(), price, direction: direction.into(), ..Default::default() }
}

/// Ten shares for one: the price falls by nine tenths at once. Nothing is said to have crossed; the alerts wait until it is
/// known, and go on at a tenth of their price.
#[tokio::test]
async fn an_alert_on_a_stock_survives_a_split() {
    let w = world().await;
    let today = super::super::splits::trading_day(crate::now_ms());
    (w.said.lock().unwrap().quote, w.said.lock().unwrap().days_to) = (1000.0, today - DAY);
    let under = w.m.add_alert(&stock(900.0, "down")).await.unwrap();
    let over = w.m.add_alert(&stock(1100.0, "up")).await.unwrap();
    // They were set some days ago, and looked at yesterday.
    w.look(0).await;
    w.m.db.with(|c| c.execute("UPDATE market_alerts SET scaled_at = scaled_at - ?1, checked_at = checked_at - ?1", [3 * DAY])).unwrap();
    w.said.lock().unwrap().quote = 100.5;
    w.look(0).await;
    assert_eq!(w.told(), ["NVDA went from 1000 to 100.5 at once, as at a split of the shares. Your alerts on it wait until that is known."]);
    assert!(w.alert(&under.id).note.unwrap().starts_with("It waits:") && w.alert(&under.id).state == "on");
    w.look(600_000).await;
    assert_eq!(w.told().len(), 1, "said once");
    // The day is over, and its split is in Tiingo's days.
    {
        let mut said = w.said.lock().unwrap();
        (said.days_to, said.splits) = (today, vec![(today, 10.0)]);
    }
    w.m.splits_asked.lock().unwrap().clear();
    w.look(600_000).await;
    assert_eq!(w.told().len(), 1, "{:?}", w.told());
    assert_eq!((w.alert(&under.id).price, w.alert(&over.id).price), (90.0, 110.0));
    assert_eq!(w.alert(&under.id).note.as_deref(), Some("Its price went from 900 to 90 when the shares were split, 10 for 1."));
    w.said.lock().unwrap().quote = 89.0;
    w.look(600_000).await;
    assert_eq!(w.told()[1], "NVDA crossed down through 90: now 89.");
    assert_eq!((w.alert(&under.id).state.as_str(), w.alert(&over.id).state.as_str()), ("fired", "on"));
}

/// A fall by half that was no split: known to be none, the alert is told, late but not lost.
#[tokio::test]
async fn a_fall_like_a_split_that_was_none_is_told_once_that_is_known() {
    let w = world().await;
    let today = super::super::splits::trading_day(crate::now_ms());
    (w.said.lock().unwrap().quote, w.said.lock().unwrap().days_to) = (200.0, today - DAY);
    let under = w.m.add_alert(&stock(150.0, "down")).await.unwrap();
    w.look(0).await;
    w.said.lock().unwrap().quote = 101.0;
    w.look(600_000).await;
    assert_eq!((w.told().len(), w.alert(&under.id).state.as_str()), (1, "on"));
    w.said.lock().unwrap().days_to = today;
    w.m.splits_asked.lock().unwrap().clear();
    w.look(600_000).await;
    assert_eq!(w.told()[1], "NVDA crossed down through 150: now 101.");
    // An ordinary fall is told at once.
    let more = w.m.add_alert(&stock(95.0, "down")).await.unwrap();
    w.look(600_000).await;
    w.said.lock().unwrap().quote = 94.0;
    w.look(600_000).await;
    assert_eq!(w.alert(&more.id).state, "fired");
}

/// A look takes as long as a feed takes to answer. What the person does meanwhile holds: an alert deleted then is not back
/// afterwards, one turned off or put on another level stays so, and nothing is told of what it was.
#[tokio::test]
async fn what_the_person_changes_while_an_alert_is_looked_at_holds() {
    let w = world().await;
    let new = |price| NewAlert { symbol: "BTC/USD".into(), price, direction: "up".into(), ..NewAlert::default() };
    let mut set = Vec::new();
    for price in [100.0, 101.0, 102.0, 103.0] {
        set.push(w.m.add_alert(&new(price)).await.unwrap());
    }
    let met = || Outcome { fire: Some("It crossed.".into()), now: 110.0 };
    remove(&w.m.db, &set[0].id).unwrap();
    w.m.change_alert(&set[1].id, &AlertChange { state: Some("off".into()), ..AlertChange::default() }).unwrap();
    w.m.change_alert(&set[2].id, &AlertChange { price: Some(200.0), ..AlertChange::default() }).unwrap();
    for a in &set {
        w.m.settle(Alert { last_price: Some(110.0), ..a.clone() }, met(), crate::now_ms(), &w.events).unwrap();
    }
    assert_eq!(w.told(), ["It crossed."], "only the one nobody touched");
    let now: HashMap<String, Alert> = all(&w.m.db).unwrap().into_iter().map(|a| (a.id.clone(), a)).collect();
    assert_eq!(now.len(), 3);
    assert_eq!(now[&set[1].id].state, "off");
    assert_eq!((now[&set[2].id].price, now[&set[2].id].last_price, now[&set[2].id].state.as_str()), (200.0, None, "on"));
    assert_eq!((now[&set[3].id].state.as_str(), now[&set[3].id].fired), ("fired", 1));
    // And a change is made to what the check wrote.
    let a = w.m.change_alert(&set[3].id, &AlertChange { message: Some("Look".into()), ..AlertChange::default() }).unwrap();
    assert_eq!((a.state.as_str(), a.fired, a.message.as_str()), ("fired", 1, "Look"));
}
