//! The streams, against stand-ins of Kraken's and Coinbase's that speak as theirs do.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::extract::Query;
use axum::extract::ws::{Message as Said, WebSocket, WebSocketUpgrade};
use axum::routing::get;
use tokio::sync::broadcast;

use super::super::{Feeds, alerts};
use super::*;

struct World {
    m: Arc<Markets>,
    events: Arc<EventLog>,
    /// What the exchanges say to whoever listens.
    say: broadcast::Sender<String>,
    /// What was said to them.
    heard: Arc<Mutex<Vec<String>>>,
    asked: Arc<AtomicUsize>,
    open: Arc<AtomicUsize>,
    opened: Arc<AtomicUsize>,
}

async fn exchange(mut ws: WebSocket, w: (broadcast::Sender<String>, Arc<Mutex<Vec<String>>>, Arc<AtomicUsize>), coinbase: bool) {
    let mut say = w.0.subscribe();
    w.2.fetch_add(1, Ordering::SeqCst);
    loop {
        tokio::select! {
            came = ws.recv() => {
                let Some(Ok(Said::Text(text))) = came else { break };
                let asked: Value = serde_json::from_str(&text).unwrap();
                if asked["method"] == "ping" {
                    continue;
                }
                w.1.lock().unwrap().push(text.to_string());
                if coinbase {
                    ws.send(Said::text(json!({ "type": "subscriptions", "channels": asked["channels"] }).to_string())).await.unwrap();
                    continue;
                }
                for symbol in asked["params"]["symbol"].as_array().unwrap() {
                    let answer = json!({ "method": asked["method"], "req_id": asked["req_id"], "success": true, "result": { "channel": asked["params"]["channel"], "symbol": symbol } });
                    ws.send(Said::text(answer.to_string())).await.unwrap();
                }
            }
            Ok(text) = say.recv() => {
                if text == "break" {
                    break;
                }
                if ws.send(Said::text(text)).await.is_err() {
                    break;
                }
            }
        }
    }
    w.2.fetch_sub(1, Ordering::SeqCst);
}

fn start() -> i64 {
    bucket(crate::now_ms(), 60)
}

async fn world() -> World {
    let (say, _) = broadcast::channel(64);
    let heard: Arc<Mutex<Vec<String>>> = Arc::default();
    let (asked, open, opened) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let stream = |coinbase: bool| {
        let (w, opened) = ((say.clone(), heard.clone(), open.clone()), opened.clone());
        get(move |up: WebSocketUpgrade| {
            let w = w.clone();
            opened.fetch_add(1, Ordering::SeqCst);
            async move { up.on_upgrade(move |ws| exchange(ws, w, coinbase)) }
        })
    };
    let counted = asked.clone();
    let counted_too = asked.clone();
    let app = axum::Router::new()
        .route("/kraken", stream(false))
        .route("/coinbase", stream(true))
        .route(
            "/0/public/OHLC",
            get(move |Query(q): Query<HashMap<String, String>>| {
                counted.fetch_add(1, Ordering::SeqCst);
                let step = q["interval"].parse::<i64>().unwrap() * 60;
                let newest = bucket(crate::now_ms(), step as u32 / 60) / 1000;
                async move {
                    axum::Json(json!({ "error": [], "result": { "PAIR": [[newest - step, "100", "101", "99", "100", "0", "5", 1], [newest, "100", "101", "99", "100", "0", "1", 1]], "last": 0 } }))
                }
            }),
        )
        .route(
            "/products/{product}/candles",
            get(move || {
                counted_too.fetch_add(1, Ordering::SeqCst);
                async move { axum::Json(json!([[start() / 1000, 99.0, 101.0, 100.0, 100.0, 2.0]])) }
            }),
        );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let db = Arc::new(crate::db::Db::memory().unwrap());
    db.with(|c| {
        c.execute(
            "INSERT INTO market_lists (source, body, asked_at) VALUES ('coinbase', ?1, ?2)",
            rusqlite::params![json!({ "pairs": [["CGLD-USD", 0.01]], "names": {} }).to_string(), crate::now_ms()],
        )
    })
    .unwrap();
    let (m, events) = (Arc::new(Markets::new(Feeds::at(&at), db.clone())), Arc::new(EventLog::new(db)));
    let (kept, told) = (m.clone(), events.clone());
    tokio::spawn(async move { kept.keep_live(&told).await });
    World { m, events, say, heard, asked, open, opened }
}

async fn until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..400 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never: {what}");
}

fn look(charts: &[(&str, u32)], prices: &[&str]) -> Look {
    Look { window: "one".into(), charts: charts.iter().map(|(s, i)| LiveChart { symbol: s.to_string(), interval: *i }).collect(), prices: prices.iter().map(|p| p.to_string()).collect() }
}

fn krakens(close: f64, high: f64, volume: f64) -> String {
    let begin = jiff::Timestamp::from_millisecond(start()).unwrap().to_string();
    json!({ "channel": "ohlc", "type": "update", "data": [{ "symbol": "BTC/EUR", "open": 100.0, "high": high, "low": 99.0, "close": close, "volume": volume, "interval_begin": begin, "interval": 60 }] }).to_string()
}

fn ticks(symbol: &str, price: f64) -> String {
    json!({ "channel": "ticker", "type": "update", "data": [{ "symbol": symbol, "last": price }] }).to_string()
}

#[tokio::test]
async fn a_chart_is_followed_while_someone_looks_and_nothing_is_asked_again_meanwhile() {
    let w = world().await;
    let mut told = w.events.listen();
    assert_eq!(w.opened.load(Ordering::SeqCst), 0, "nobody looks: no connection");
    w.m.candles("BTC/EUR", 60, false).await.unwrap();
    w.m.look(&look(&[("BTC/EUR", 60)], &["ETH/EUR"])).await.unwrap();
    until("the chart and the price are followed", || w.m.live.now().charts.len() == 1 && w.m.live.now().prices.len() == 1).await;
    assert_eq!(w.m.live.now().streams[0].state, "on");
    // What came before the stream began is asked for once more; after that the stream is enough, whoever asks.
    w.m.candles("BTC/EUR", 60, false).await.unwrap();
    let asked = w.asked.load(Ordering::SeqCst);
    assert_eq!(asked, 2);
    w.say.send(krakens(107.0, 108.0, 3.0)).unwrap();
    w.say.send(ticks("ETH/EUR", 2000.0)).unwrap();
    let news = loop {
        let e = tokio::time::timeout(Duration::from_secs(5), told.recv()).await.unwrap().unwrap();
        if e.kind == "markets.live" && e.data["candles"].as_array().is_some_and(|c| !c.is_empty()) {
            break e;
        }
    };
    assert_eq!(news.seq, 0, "told, and not kept in the log");
    assert_eq!((&news.data["candles"][0]["symbol"], &news.data["candles"][0]["candle"]["c"]), (&json!("BTC/EUR"), &json!(107.0)));
    let now = w.m.candles("BTC/EUR", 60, true).await.unwrap();
    assert_eq!((now.candles.len(), now.candles[1].c, now.candles[1].v, now.age_ms), (2, 107.0, 3.0, 0));
    assert_eq!(w.asked.load(Ordering::SeqCst), asked);
    // Another symbol: the first is let go, on the same connection.
    w.m.look(&look(&[], &["ETH/EUR"])).await.unwrap();
    until("the chart is let go", || w.heard.lock().unwrap().iter().any(|h| h.contains("unsubscribe") && h.contains("BTC/EUR"))).await;
    assert!(w.m.live.now().charts.is_empty());
    // Nobody looks any more.
    w.m.look(&look(&[], &[])).await.unwrap();
    until("the connection is closed", || w.open.load(Ordering::SeqCst) == 0).await;
    until("which is said", || w.m.live.now().streams[0].state == "off").await;
    assert_eq!(w.opened.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_connection_that_breaks_is_made_again_and_what_was_missed_is_asked_for() {
    let w = world().await;
    w.m.look(&look(&[("BTC/EUR", 60)], &[])).await.unwrap();
    until("it is followed", || !w.m.live.now().charts.is_empty()).await;
    w.m.candles("BTC/EUR", 60, false).await.unwrap();
    let asked = w.asked.load(Ordering::SeqCst);
    w.say.send("break".into()).unwrap();
    until("it is made again", || w.opened.load(Ordering::SeqCst) == 2 && !w.m.live.now().charts.is_empty()).await;
    w.m.candles("BTC/EUR", 60, false).await.unwrap();
    assert_eq!(w.asked.load(Ordering::SeqCst), asked + 1);
}

/// Coinbase tells of trades, not of candles: they are made here.
#[tokio::test]
async fn coinbases_trades_are_made_into_candles() {
    let w = world().await;
    w.m.look(&look(&[("CGLD/USD", 60)], &["CGLD/USD"])).await.unwrap();
    until("it is followed", || !w.m.live.now().charts.is_empty()).await;
    w.m.candles("CGLD/USD", 60, false).await.unwrap();
    let trade = |kind: &str, price: &str, at: i64| {
        json!({ "type": kind, "product_id": "CGLD-USD", "price": price, "size": "3", "time": jiff::Timestamp::from_millisecond(at).unwrap().to_string() }).to_string()
    };
    w.say.send(trade("last_match", "90", start() - 1)).unwrap();
    w.say.send(trade("match", "105", start() + 1)).unwrap();
    until("the trade is in", || w.m.live.moved("CGLD/USD").is_some_and(|m| m.last == 105.0)).await;
    let c = w.m.candles("CGLD/USD", 60, false).await.unwrap().candles;
    assert_eq!(c, [Candle { t: start(), o: 100.0, h: 105.0, l: 99.0, c: 105.0, v: 5.0 }]);
    // One in the next hour begins the next candle.
    w.say.send(trade("match", "104", start() + 3_600_001)).unwrap();
    until("the next candle", || held(&w.m.kept)[&("CGLD/USD".to_string(), 60)].2.len() == 2).await;
    // Kraken has none of it: no connection there.
    assert!(w.heard.lock().unwrap().iter().all(|h| h.contains("CGLD-USD")));
}

/// An alert needs no window: its price is followed, and it is told as the price goes by, a spike included.
#[tokio::test]
async fn an_alert_is_told_as_the_price_goes_by() {
    let w = world().await;
    let a = w.m.add_alert(&alerts::NewAlert { symbol: "BTC/EUR".into(), price: 110.0, direction: "up".into(), ..Default::default() }).await.unwrap();
    let (m, events) = (w.m.clone(), w.events.clone());
    tokio::spawn(async move {
        loop {
            m.look_at_alerts(&events).await.unwrap();
        }
    });
    until("its price is followed", || w.m.live.now().prices == ["BTC/EUR"]).await;
    w.say.send(ticks("BTC/EUR", 104.0)).unwrap();
    let state = || alerts::all(&w.m.db).unwrap()[0].clone();
    // Looked at once more, a minute later, so that the stream has all of it since.
    until("the price is known", || w.m.live.moved("BTC/EUR").is_some()).await;
    w.m.db.with(|c| c.execute("UPDATE market_alerts SET checked_at = ?1, last_price = 104", [crate::now_ms()])).unwrap();
    let asked = w.asked.load(Ordering::SeqCst);
    w.say.send(ticks("BTC/EUR", 112.0)).unwrap();
    w.say.send(ticks("BTC/EUR", 105.0)).unwrap();
    until("it is told", || state().state == "fired").await;
    assert_eq!(w.asked.load(Ordering::SeqCst), asked, "with nothing asked for");
    assert_eq!(state().id, a.id);
    // The last alert is gone, and with it the need for the stream.
    until("the connection is closed", || w.open.load(Ordering::SeqCst) == 0).await;
}
