//! Kept histories are whole and on one scale, against stand-ins of Coinbase, Kraken, Tiingo and Frankfurter that answer
//! as they do, and count what they are asked.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query};
use axum::routing::get;
use serde_json::{Value, json};

use super::super::{Feeds, TIINGO_KEY};
use super::*;

const HOUR: i64 = 3_600_000;
const MINUTE: i64 = 60_000;

fn at(day: &str) -> i64 {
    format!("{day}T00:00:00Z").parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

/// What the stand-ins have, and what they were asked.
struct Source {
    /// Whether anything was traded in the minute that starts then (Coinbase, Kraken).
    traded: Box<dyn Fn(i64) -> bool + Send>,
    /// Tiingo's days: what each was traded at, and the splits and dividends since, as (day, factor on what is before).
    adjusts: Vec<(i64, f64)>,
    /// Splits among them, as (day, shares for one).
    splits: Vec<(i64, f64)>,
    /// They were no splits: the price fell so on the news.
    news: bool,
    /// Requests, as they came: the feed, and its address after the host.
    asked: Vec<String>,
    /// Coinbase answers this many more, and then an error.
    answers: usize,
}

type Shared = Arc<Mutex<Source>>;

/// What a share was traded at on a day, before any split of `splits` that was later: it rises from 100 to 102.45, and
/// again from there.
fn traded_at(source: &Source, t: i64) -> f64 {
    let day = t.div_euclid(DAY) as f64;
    let today = 100.0 + (day % 50.0) / 20.0;
    source.splits.iter().filter(|s| t.div_euclid(DAY) * DAY < s.0).fold(today, |p, s| p * s.1)
}

/// What a coin was traded at in a minute.
fn price(t: i64) -> f64 {
    100.0 + (t.div_euclid(HOUR) % 100) as f64 / 10.0
}

async fn world(traded: impl Fn(i64) -> bool + Send + 'static) -> (Markets, Shared, crate::testing::TempDir) {
    let source: Shared = Arc::new(Mutex::new(Source { traded: Box::new(traded), adjusts: Vec::new(), splits: Vec::new(), news: false, asked: Vec::new(), answers: usize::MAX }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let candle = |source: &Source, t: i64, size: i64| (0..size / MINUTE).map(|m| t + m * MINUTE).find(|m| (source.traded)(*m)).map(|_| (price(t), price(t) + 1.0, price(t) - 1.0, price(t) + 0.5));
    let coinbase = {
        let source = source.clone();
        move |Path(product): Path<String>, Query(q): Query<HashMap<String, String>>| {
            let source = source.clone();
            async move {
                let mut s = source.lock().unwrap();
                s.asked.push(format!("coinbase {product} {} {} {}", q["granularity"], q["start"], q["end"]));
                if s.answers == 0 {
                    return (axum::http::StatusCode::INTERNAL_SERVER_ERROR, axum::Json(json!({ "message": "Internal server error" })));
                }
                s.answers -= 1;
                let size = q["granularity"].parse::<i64>().unwrap() * 1000;
                let time = |k: &str| q[k].parse::<jiff::Timestamp>().unwrap().as_millisecond();
                let (start, end) = (time("start"), time("end"));
                assert!((end - start) / size < 300, "never more than 300 a page");
                let now = crate::now_ms();
                let rows: Vec<Value> = (0..300)
                    .map(|k| bucket(end, (size / MINUTE) as u32) - k * size)
                    .take_while(|t| *t >= start)
                    .filter(|t| *t <= now)
                    .filter_map(|t| candle(&s, t, size).map(|(o, h, l, c)| json!([t / 1000, l, h, o, c, 2.0])))
                    .collect();
                (axum::http::StatusCode::OK, axum::Json(json!(rows)))
            }
        }
    };
    let kraken = {
        let source = source.clone();
        move |Query(q): Query<HashMap<String, String>>| {
            let source = source.clone();
            async move {
                let mut s = source.lock().unwrap();
                s.asked.push("kraken".into());
                let size = q["interval"].parse::<i64>().unwrap() * MINUTE;
                let now = crate::now_ms();
                let rows: Vec<Value> = (0..720)
                    .rev()
                    .map(|k| bucket(now, (size / MINUTE) as u32) - k * size)
                    .filter_map(|t| candle(&s, t, size).map(|(o, h, l, c)| json!([t / 1000, format!("{o}"), format!("{h}"), format!("{l}"), format!("{c}"), "0", "2", 1])))
                    .collect();
                axum::Json(json!({ "error": [], "result": { "PAIR": rows, "last": 0 } }))
            }
        }
    };
    let days = {
        let source = source.clone();
        move |Path(ticker): Path<String>, Query(q): Query<HashMap<String, String>>| {
            let source = source.clone();
            async move {
                let mut s = source.lock().unwrap();
                s.asked.push(format!("tiingo {} {ticker} {}", q["resampleFreq"], q["startDate"]));
                let step = if q["resampleFreq"] == "weekly" { 7 } else { 1 };
                // Weeks are written on their Fridays; a day is there once it is over.
                let mut t = at(&q["startDate"]);
                let mut rows = Vec::new();
                while t < bucket(crate::now_ms(), 1440) {
                    let weekday = t.div_euclid(DAY).rem_euclid(7); // 0: a Thursday
                    if if step == 7 { weekday == 1 } else { weekday != 2 && weekday != 3 } {
                        let p = traded_at(&s, t);
                        let k: f64 = s.adjusts.iter().filter(|a| t < a.0).map(|a| a.1).product();
                        let split = s.splits.iter().find(|x| x.0 == t && !s.news).map_or(1.0, |x| x.1);
                        rows.push(json!({ "date": iso(t), "open": p, "high": p + 0.2, "low": p - 0.2, "close": p + 0.1, "volume": 1000,
                            "adjOpen": p * k, "adjHigh": (p + 0.2) * k, "adjLow": (p - 0.2) * k, "adjClose": (p + 0.1) * k, "adjVolume": 1000, "splitFactor": split, "divCash": 0.0 }));
                    }
                    t += DAY;
                }
                axum::Json(json!(rows))
            }
        }
    };
    let minutes = {
        let source = source.clone();
        move |Path(ticker): Path<String>, Query(q): Query<HashMap<String, String>>| {
            let source = source.clone();
            async move {
                let mut s = source.lock().unwrap();
                s.asked.push(format!("tiingo {} {ticker} {}", q["resampleFreq"], q["startDate"]));
                let now = crate::now_ms();
                // Seven hours a day, on weekdays, as traded; the newest 2,000 at most.
                let mut t = at(&q["startDate"]);
                let mut rows = Vec::new();
                while t <= now {
                    if ![2, 3].contains(&t.div_euclid(DAY).rem_euclid(7)) && (14 * HOUR..21 * HOUR).contains(&t.rem_euclid(DAY)) {
                        let p = traded_at(&s, t);
                        rows.push(json!({ "date": iso(t), "open": p, "high": p + 0.2, "low": p - 0.2, "close": p + 0.1, "volume": 100 }));
                    }
                    t += HOUR;
                }
                let newest = rows.len().saturating_sub(2000);
                axum::Json(json!(rows[newest..]))
            }
        }
    };
    let rates = {
        let source = source.clone();
        move |Query(q): Query<HashMap<String, String>>| {
            let source = source.clone();
            async move {
                source.lock().unwrap().asked.push(format!("ecb {}", q["from"]));
                let mut t = at(&q["from"]);
                let mut rates = Vec::new();
                while t < crate::now_ms() {
                    if ![2, 3].contains(&t.div_euclid(DAY).rem_euclid(7)) {
                        rates.push(json!({ "date": iso(t)[..10], "base": q["base"], "quote": q["quotes"], "rate": 1.1 + (t / DAY % 10) as f64 / 1000.0 }));
                    }
                    t += DAY;
                }
                axum::Json(json!(rates))
            }
        }
    };
    let app = axum::Router::new()
        .route("/products/{product}/candles", get(coinbase))
        .route("/0/public/OHLC", get(kraken))
        .route("/tiingo/daily/{ticker}/prices", get(days))
        .route("/tiingo/equity/intraday/{ticker}/prices", get(minutes))
        .route("/v2/providers/ecb/rates", get(rates));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let home = crate::testing::TempDir::new("demido-history");
    let vault = Arc::new(crate::vault::Vault::in_file(&home));
    vault.put(TIINGO_KEY, "tiingo-test-token-1234").unwrap();
    (Markets::new(Feeds::at(&host), Arc::new(crate::db::Db::memory().unwrap())).with_vault(vault), source, home)
}

fn asked(source: &Shared) -> Vec<String> {
    source.lock().unwrap().asked.clone()
}

/// Puts candles in the database as Demido kept them before it knew which stretches it had.
fn kept_before(m: &Markets, symbol: &str, interval: u32, source: &str, candles: &[Candle]) {
    m.db.with(|c| {
        let tx = c.unchecked_transaction()?;
        for k in candles {
            tx.execute("INSERT INTO market_history (symbol, interval, t, o, h, l, c, v) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)", rusqlite::params![symbol, interval, k.t, k.o, k.h, k.l, k.c, k.v])?;
        }
        tx.execute("INSERT INTO market_histories (symbol, interval, source, updated_at) VALUES (?1, ?2, ?3, ?4)", rusqlite::params![symbol, interval, source, crate::now_ms()])?;
        tx.commit()
    })
    .unwrap();
}

fn hours(from: i64, to: i64) -> Vec<Candle> {
    (0..(to - from) / HOUR).map(|k| from + k * HOUR).map(|t| Candle { t, o: price(t), h: price(t) + 1.0, l: price(t) - 1.0, c: price(t) + 0.5, v: 2.0 }).collect()
}

fn ask(symbol: &str, interval: u32, since: Option<i64>) -> Download {
    Download { symbol: symbol.into(), interval, since }
}

/// The first place where a candle does not follow the one before it.
fn hole(candles: &[Candle], step: i64) -> Option<(String, String)> {
    candles.windows(2).find(|w| w[1].t - w[0].t != step).map(|w| (iso(w[0].t), iso(w[1].t)))
}

/// Not updated for years: more is missing than one download asks for. What it stops at is a history that is whole up to
/// there, and the next goes on.
#[tokio::test]
async fn a_history_left_alone_for_long_goes_on_from_where_it_ended() {
    let (m, source, _home) = world(|_| true).await;
    let began = at("2020-06-01");
    kept_before(&m, "BTC/EUR", 60, "Coinbase", &hours(began, began + 1000 * HOUR));
    let h = m.download(&ask("BTC/EUR", 60, Some(began))).await.unwrap();
    assert!(h.stopped_at_limit && h.asked == COINBASE_REQUESTS, "{h:?}");
    let kept = m.history_candles("BTC/EUR", 60).unwrap();
    assert_eq!((kept[0].t, hole(&kept, HOUR)), (began, None));
    assert!(kept.len() > 36_000);
    let mut more = 0;
    while m.download(&ask("BTC/EUR", 60, Some(began))).await.unwrap().stopped_at_limit {
        more += 1;
        assert!(more < 3);
    }
    let kept = m.history_candles("BTC/EUR", 60).unwrap();
    assert_eq!((kept[0].t, hole(&kept, HOUR)), (began, None));
    assert!(kept.last().unwrap().t > crate::now_ms() - 3 * HOUR);
    // No page was asked for twice.
    let mut pages: Vec<String> = asked(&source).iter().map(|a| a.rsplit_once(' ').unwrap().0.to_string()).collect();
    let all = pages.len();
    pages.sort();
    pages.dedup();
    assert!(all - pages.len() <= 1, "{} of {all} asked twice", all - pages.len());
}

/// A hole an earlier Demido left is filled when the history is next used, once; hours when nothing was traded are asked
/// about in the same go, and never again.
#[tokio::test]
async fn an_old_hole_is_filled_by_itself_and_a_pause_is_asked_about_once() {
    let now = bucket(crate::now_ms(), 60);
    let began = now - 200 * DAY;
    // Coinbase was down for seven hours, 150 days ago.
    let down = (began + 50 * DAY, began + 50 * DAY + 7 * HOUR);
    let (m, source, _home) = world(move |t| !(down.0..down.1).contains(&t)).await;
    let hole_at = (began + 90 * DAY, began + 120 * DAY);
    let kept: Vec<Candle> = hours(began, now - DAY).into_iter().filter(|c| !(down.0..down.1).contains(&c.t) && !(hole_at.0..hole_at.1).contains(&c.t)).collect();
    kept_before(&m, "BTC/EUR", 60, "Coinbase", &kept);
    let shown = m.history_to_now("BTC/EUR", 60).await.unwrap();
    let whole: Vec<i64> = hours(began, now + HOUR).iter().map(|c| c.t).filter(|t| !(down.0..down.1).contains(t)).collect();
    assert_eq!(shown.candles.iter().map(|c| c.t).collect::<Vec<_>>(), whole);
    assert!(asked(&source).len() <= 6, "a page for the newest, one for the pause, three for the hole: {:?}", asked(&source));
    let count = m.histories().unwrap()[0].count;
    assert!(count < whole.len() && count + 2 >= whole.len(), "all but the hour going on, and the one that has only just ended: {count} of {}", whole.len());
    // Again: the newest only.
    let before = asked(&source).len();
    m.download(&ask("BTC/EUR", 60, Some(began))).await.unwrap();
    assert_eq!(asked(&source).len() - before, 1, "{:?}", &asked(&source)[before..]);
}

/// A coin that was halted for a year and a half: the time before it is history too, and the pause is not paged through.
#[tokio::test]
async fn a_halted_coin_is_not_one_that_was_just_listed() {
    let (listed, halted, back) = (at("2024-01-01"), at("2024-04-01"), at("2025-10-01"));
    let (m, source, _home) = world(move |t| (listed..halted).contains(&t) || t >= back).await;
    let since = at("2023-06-01");
    let h = m.download(&ask("XRP/EUR", 60, Some(since))).await.unwrap();
    assert_eq!((h.first, h.stopped_at_limit), (Some(listed), false));
    let kept = m.history_candles("XRP/EUR", 60).unwrap();
    assert_eq!(hole(&kept, HOUR), Some((iso(halted - HOUR), iso(back))));
    let traded = (kept.len() / 300) as i64 + 1;
    assert!((h.asked as i64) < traded + 10, "{} requests for {traded} pages with something in them", h.asked);
    let before = asked(&source).len();
    m.download(&ask("XRP/EUR", 60, Some(since))).await.unwrap();
    m.history_to_now("XRP/EUR", 60).await.unwrap();
    assert!(asked(&source).len() - before <= 2, "{:?}", &asked(&source)[before..]);
}

/// Coinbase stops answering in the middle: what it gave is kept, and not asked for again.
#[tokio::test]
async fn what_came_before_an_error_is_kept() {
    let (m, source, _home) = world(|_| true).await;
    source.lock().unwrap().answers = 5;
    let since = bucket(crate::now_ms(), 60) - 3000 * HOUR;
    let said = m.download(&ask("ETH/EUR", 60, Some(since))).await.unwrap_err().to_string();
    assert!(said.contains("500"), "{said}");
    let kept = m.history_candles("ETH/EUR", 60).unwrap();
    assert!(kept.len() >= 1490 && hole(&kept, HOUR).is_none(), "{}", kept.len());
    source.lock().unwrap().answers = usize::MAX;
    let h = m.download(&ask("ETH/EUR", 60, Some(since))).await.unwrap();
    assert!(h.asked <= 7, "the newest, and the half that was missing: {}", h.asked);
    let kept = m.history_candles("ETH/EUR", 60).unwrap();
    assert_eq!((kept[0].t, hole(&kept, HOUR)), (since, None));
}

/// The chart and a backtest over a history that ended days ago: what is between is loaded, from the same exchange. When
/// that is too much for one go, they get what follows on, and it is said up to when that is.
#[tokio::test]
async fn a_chart_never_jumps_from_the_kept_to_the_newest() {
    let (m, source, _home) = world(|_| true).await;
    let now = bucket(crate::now_ms(), 1);
    let minutes = |from: i64, n: i64| (0..n).map(|k| from + k * MINUTE).map(|t| Candle { t, o: price(t), h: price(t) + 1.0, l: price(t) - 1.0, c: price(t) + 0.5, v: 2.0 }).collect::<Vec<_>>();
    kept_before(&m, "BTC/EUR", 1, "Coinbase", &minutes(now - 4 * DAY, 1440));
    let (shown, ran) = m.run("indicator(\"x\")\nplot(close)", "BTC/EUR", 1, crate::markets::Over::History, Default::default()).await.unwrap();
    assert_eq!((shown.candles[0].t, hole(&shown.candles, MINUTE)), (now - 4 * DAY, None));
    assert!(shown.candles.last().unwrap().t >= now, "up to the candle being made");
    assert_eq!(ran.unwrap().plots[0].values.len(), shown.candles.len());
    assert!(asked(&source).iter().all(|a| a.starts_with("coinbase")), "one exchange, never two");
    // Asked again at once: nothing more.
    let before = asked(&source).len();
    m.history_to_now("BTC/EUR", 1).await.unwrap();
    assert_eq!(asked(&source).len(), before);
    // Two months behind.
    kept_before(&m, "ETH/EUR", 1, "Coinbase", &minutes(now - 60 * DAY, 1440));
    let shown = m.history_to_now("ETH/EUR", 1).await.unwrap();
    assert_eq!((shown.candles[0].t, hole(&shown.candles, MINUTE)), (now - 60 * DAY, None));
    assert!(shown.from.contains("so far") && shown.candles.len() > 1440 + 20 * 300, "{}: {}", shown.from, shown.candles.len());
    let next = m.history_to_now("ETH/EUR", 1).await.unwrap();
    assert!(next.candles.len() > shown.candles.len() && hole(&next.candles, MINUTE).is_none(), "the next look goes on from there");
}

/// The largest step from a close to the next open.
fn step(candles: &[Candle]) -> f64 {
    candles.windows(2).map(|w| (w[1].o / w[0].c).max(w[0].c / w[1].o)).fold(1.0, f64::max)
}

/// A stock splits ten for one, and pays a dividend, after its history was kept: the past is put on the new scale, by the
/// chart as by a download, and nothing falls by nine tenths.
#[tokio::test]
async fn a_split_after_a_history_was_kept_does_not_show_in_it() {
    for interval in [1440, 10080] {
        for by_download in [true, false] {
            let (m, source, _home) = world(|_| true).await;
            let today = bucket(crate::now_ms(), 1440);
            let (split, dividend) = (today - 40 * DAY, today - 20 * DAY);
            source.lock().unwrap().splits = vec![(split, 10.0)];
            // As Tiingo gave it before the split: up to the day before, at ten times the price.
            let mut before: Vec<Candle> = Vec::new();
            let mut t = at("2015-01-02"); // a Friday
            while t < split {
                if interval == 10080 || ![2, 3].contains(&t.div_euclid(DAY).rem_euclid(7)) {
                    let p = traded_at(&source.lock().unwrap(), t);
                    before.push(Candle { t, o: p, h: p + 0.2, l: p - 0.2, c: p + 0.1, v: 1000.0 });
                }
                t += if interval == 10080 { WEEK } else { DAY };
            }
            source.lock().unwrap().adjusts = vec![(split, 0.1), (dividend, 0.97)];
            kept_before(&m, "ACME", interval, "Tiingo", &before);
            assert!(before.last().unwrap().c > 900.0);
            if by_download {
                m.download(&ask("ACME", interval, Some(before[0].t))).await.unwrap();
            } else {
                let shown = m.history_to_now("ACME", interval).await.unwrap();
                assert!(step(&shown.candles) < 1.05, "a step of {} on the chart", step(&shown.candles));
                assert_eq!(shown.candles[0].t, before[0].t);
            }
            let kept = m.history_candles("ACME", interval).unwrap();
            assert!(step(&kept) < 1.05, "a step of {} in what is kept", step(&kept));
            assert_eq!(kept[0].t, before[0].t, "all of it still there");
            assert!((kept[0].c - before[0].c * 0.097).abs() < 1e-6, "{} was {}", kept[0].c, before[0].c);
            assert_eq!(asked(&source).len(), 1, "one request puts it right: {:?}", asked(&source));
        }
    }
}

/// A history an earlier Demido had already mixed: put right when it is next used, with the chart's own request.
#[tokio::test]
async fn a_mixed_history_is_put_right_by_itself() {
    let (m, source, _home) = world(|_| true).await;
    let today = bucket(crate::now_ms(), 1440);
    let split = today - 30 * DAY;
    {
        let mut s = source.lock().unwrap();
        s.splits = vec![(split, 4.0)];
        s.adjusts = vec![(split, 0.25)];
    }
    let mut mixed = Vec::new();
    let mut t = at("2012-01-02");
    while t < today - 10 * DAY {
        if ![2, 3].contains(&t.div_euclid(DAY).rem_euclid(7)) {
            // Before the split at the old scale, after it at the new.
            let p = traded_at(&source.lock().unwrap(), t);
            mixed.push(Candle { t, o: p, h: p + 0.2, l: p - 0.2, c: p + 0.1, v: 1000.0 });
        }
        t += DAY;
    }
    kept_before(&m, "ACME", 1440, "Tiingo", &mixed);
    assert!(step(&mixed) > 3.9);
    let shown = m.history_to_now("acme", 1440).await.unwrap();
    assert_eq!((shown.candles[0].t, step(&shown.candles) < 1.05), (mixed[0].t, true));
    assert!(step(&m.kept_history("ACME", 1440).unwrap().candles) < 1.05, "the CSV file too");
    m.history_to_now("ACME", 1440).await.unwrap();
    assert_eq!(asked(&source).len(), 1, "{:?}", asked(&source));
}

/// Below a day Tiingo gives prices as they were traded: a split in them is taken out, on the chart and in what is kept. A
/// price that really jumped is left alone, and what it was is asked once.
#[tokio::test]
async fn a_split_is_taken_out_of_a_stocks_hours_too() {
    let (m, source, _home) = world(|_| true).await;
    let today = bucket(crate::now_ms(), 1440);
    // The weekday two weeks ago.
    let split = (0..).map(|k| today - (14 + k) * DAY).find(|t| ![2, 3].contains(&t.div_euclid(DAY).rem_euclid(7))).unwrap();
    source.lock().unwrap().splits = vec![(split, 10.0)];
    let chart = m.candles("ACME", 60, false).await.unwrap();
    assert!(chart.candles[0].t < split && step(&chart.candles) < 1.05, "a step of {}", step(&chart.candles));
    assert_eq!(chart.candles[0].v, 1000.0, "ten times the shares");
    m.download(&ask("ACME", 60, None)).await.unwrap();
    let kept = m.history_candles("ACME", 60).unwrap();
    assert!(kept[0].t < split && step(&kept) < 1.05);
    let shown = m.history_to_now("ACME", 60).await.unwrap();
    assert!(step(&shown.candles) < 1.05);
    assert_eq!(asked(&source).iter().filter(|a| a.contains("daily")).count(), 1, "{:?}", asked(&source));
    // It fell by half on the news, and was not split: the days say so, once.
    let (m, source, _home) = world(|_| true).await;
    {
        let mut s = source.lock().unwrap();
        (s.splits, s.news) = (vec![(split, 2.0)], true);
    }
    for interval in [60, 30, 60] {
        assert!(step(&m.candles("ACME", interval, false).await.unwrap().candles) > 1.9);
    }
    assert_eq!(asked(&source).iter().filter(|a| a.contains("daily")).count(), 1, "{:?}", asked(&source));
}

/// A currency's rates kept over a year ago: the chart asks for one year, and the rest between is loaded.
#[tokio::test]
async fn rates_kept_long_ago_are_joined_to_todays() {
    let (m, source, _home) = world(|_| true).await;
    let (from, to) = (at("2022-01-03"), at("2023-01-02"));
    let days: Vec<Candle> =
        (0..(to - from) / DAY).map(|k| from + k * DAY).filter(|t| ![2, 3].contains(&t.div_euclid(DAY).rem_euclid(7))).map(|t| Candle { t, o: 1.1, h: 1.1, l: 1.1, c: 1.1, v: 0.0 }).collect();
    kept_before(&m, "EUR/USD", 1440, "the European Central Bank", &days);
    let shown = m.history_to_now("EUR/USD", 1440).await.unwrap();
    assert_eq!(shown.candles[0].t, from);
    assert!(shown.candles.windows(2).all(|w| w[1].t - w[0].t <= 3 * DAY), "weekends, and nothing longer");
    assert!(shown.candles.last().unwrap().t > crate::now_ms() - 4 * DAY);
    assert_eq!(asked(&source).len(), 1);
}

/// The price step is the instrument's own: a hundred ticks of a stock are a dollar, whatever dividends did to the prices
/// of its past.
#[tokio::test]
async fn a_tick_is_the_instruments_own() {
    let (m, source, _home) = world(|_| true).await;
    source.lock().unwrap().adjusts = vec![(bucket(crate::now_ms(), 1440) - 5 * DAY, 0.99561)];
    let script = "strategy(\"x\")\nif strategy.position_size == 0\n    strategy.entry(\"L\", strategy.long)\nstrategy.exit(\"X\", \"L\", profit=100, loss=100)\nplot(syminfo.mintick)";
    let (_, ran) = m.run(script, "ACME", 1440, crate::markets::Over::Chart, Default::default()).await.unwrap();
    let ran = ran.unwrap();
    let test = ran.strategy.unwrap();
    assert_eq!((test.properties.mintick, ran.plots[0].values[0]), (0.01, Some(0.01)));
    let closed: Vec<f64> = test.trades.iter().filter_map(|t| Some((t.exit.as_ref()?.price - t.entry.price).abs())).collect();
    assert!(!closed.is_empty() && closed.iter().all(|p| (p - 1.0).abs() < 1e-6 || *p > 1.0), "a dollar, or more in a gap: {closed:?}");
    for (symbol, step) in [("BTC/EUR", 0.1), ("ETH/EUR", 0.01), ("EUR/USD", 0.00001)] {
        let (_, ran) = m.run("indicator(\"x\")\nplot(syminfo.mintick)", symbol, 1440, crate::markets::Over::Chart, Default::default()).await.unwrap();
        assert_eq!(ran.unwrap().plots[0].values[0], Some(step), "{symbol}");
    }
}

/// Scrolled back all the way: the chart's own candles are Kraken's newest, and what is before them comes a page at a time
/// from Coinbase, each asked for once, to the pair's first day.
#[tokio::test]
async fn a_chart_scrolled_back_gets_what_is_before_it_to_the_first_there_is() {
    let listed = at("2021-03-01");
    let (m, source, _home) = world(move |t| t >= listed).await;
    let mut chart = m.candles("BTC/EUR", 1440, false).await.unwrap().candles;
    assert_eq!(chart.len(), 720);
    let mut pages = 0;
    loop {
        let older = m.older("BTC/EUR", 1440, chart[0].t).await.unwrap();
        assert_eq!(older.from, "Coinbase");
        assert!(older.candles.last().is_none_or(|c| c.t < chart[0].t) && older.candles.len() <= PAGE);
        chart.splice(0..0, older.candles);
        pages += 1;
        if older.first {
            break;
        }
        assert!(pages < 8);
    }
    assert_eq!((chart[0].t, hole(&chart, DAY)), (listed, None), "each day once, from the first");
    let requests = asked(&source).len();
    assert!(requests < 20, "{requests}");
    // Again, from what is kept.
    assert!(!m.older("BTC/EUR", 1440, chart[900].t).await.unwrap().first);
    assert!(m.older("BTC/EUR", 1440, chart[10].t).await.unwrap().first);
    assert_eq!(asked(&source).len(), requests);
    // What is worked out over the chart as it was scrolled back is over the same candles.
    let since = m.candles_since("BTC/EUR", 1440, chart[100].t).await.unwrap();
    assert_eq!((since.candles[0].t, since.candles.len(), hole(&since.candles, DAY)), (chart[100].t, chart.len() - 100, None));
    assert_eq!(asked(&source).len(), requests);
}

/// A pair that began to be traded lately, at a small timeframe: its first minute is found with few requests, and never
/// looked for again.
#[tokio::test]
async fn the_first_day_of_a_pair_is_looked_for_once() {
    let listed = bucket(crate::now_ms(), 60) - 1000 * HOUR;
    let (m, source, _home) = world(move |t| t >= listed).await;
    let mut before = bucket(crate::now_ms(), 60) - 700 * HOUR;
    let mut got = 0;
    for _ in 0..4 {
        let older = m.older("BTC/EUR", 60, before).await.unwrap();
        got += older.candles.len();
        before = older.candles.first().map_or(before, |c| c.t);
        if older.first {
            break;
        }
    }
    assert_eq!((got, before), (300, listed));
    let requests = asked(&source).len();
    assert!(requests <= 30, "{requests}");
    assert!(m.older("BTC/EUR", 60, before).await.unwrap().first);
    assert_eq!(asked(&source).len(), requests, "what is known not to be there is not asked for");
}

/// Rates and a stock's days come in one answer, to the first; a stock's are on the chart's own scale.
#[tokio::test]
async fn rates_and_days_of_a_stock_go_back_to_the_first_in_one_request() {
    let (m, source, _home) = world(|_| true).await;
    let chart = m.candles("EUR/USD", 1440, false).await.unwrap().candles;
    let older = m.older("EUR/USD", 1440, chart[0].t).await.unwrap();
    assert!(!older.first && older.candles.len() == PAGE && older.candles.last().unwrap().t < chart[0].t);
    let mut first = older.candles[0].t;
    while let Some(c) = m.older("EUR/USD", 1440, first).await.unwrap().candles.first() {
        first = c.t;
    }
    assert_eq!(first, ECB_FIRST);
    assert_eq!(asked(&source).iter().filter(|a| a.starts_with("ecb")).count(), 2, "the chart's year, and the rest once");
    // The stock paid a dividend since: what is before the chart is written on the same scale.
    source.lock().unwrap().adjusts = vec![(bucket(crate::now_ms(), 1440) - 30 * DAY, 0.98)];
    let chart = m.candles("AAPL", 1440, false).await.unwrap().candles;
    let older = m.older("AAPL", 1440, chart[0].t).await.unwrap();
    let (last, next) = (older.candles.last().unwrap(), &chart[0]);
    assert!((last.c / next.c - 1.0).abs() < 0.03 && last.t < next.t, "{last:?} {next:?}");
    assert!((older.candles[0].c / (traded_at(&source.lock().unwrap(), older.candles[0].t) + 0.1) - 0.98).abs() < 1e-6);
}

/// A pair only Kraken has: no more than its newest 720, which is said; kept as a history, it grows from there.
#[tokio::test]
async fn a_pair_only_kraken_has_goes_back_720_candles_and_says_so() {
    let (m, source, _home) = world(|_| true).await;
    m.db.with(|c| c.execute("INSERT INTO market_lists (source, body, asked_at) VALUES ('kraken', ?1, ?2)", rusqlite::params![json!({ "pairs": [["PEPE/EUR", 0.0001]] }).to_string(), crate::now_ms()]))
        .unwrap();
    let chart = m.candles("PEPE/EUR", 60, false).await.unwrap();
    assert_eq!((chart.from.as_str(), chart.candles.len()), ("Kraken", 720));
    let older = m.older("PEPE/EUR", 60, chart.candles[0].t).await.unwrap();
    assert!(older.first && older.candles.is_empty() && older.note.unwrap().contains("newest 720"));
    let h = m.download(&ask("PEPE/EUR", 60, None)).await.unwrap();
    assert_eq!((h.source.as_str(), h.missing), ("Kraken", 0));
    assert!(h.count >= 718, "{}", h.count);
    assert!(asked(&source).iter().all(|a| a == "kraken"));
}
