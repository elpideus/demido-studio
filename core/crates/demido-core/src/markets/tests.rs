//! The feeds, against a stand-in on this computer that answers as Kraken, Coinbase and Frankfurter do.

use axum::extract::Query;
use axum::routing::get;
use serde_json::json;

use super::*;

async fn stand_in(kraken_fails: bool) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let app = axum::Router::new()
        .route(
            "/0/public/OHLC",
            get(move |Query(q): Query<HashMap<String, String>>| async move {
                if kraken_fails {
                    return axum::Json(json!({ "error": ["EService:Unavailable"] }));
                }
                assert_eq!((q["pair"].as_str(), q["interval"].as_str()), ("BTC/EUR", "1440"));
                axum::Json(json!({ "error": [], "result": { "XXBTZEUR": [[1795392000, "54875.9", "58984.3", "55799.1", "56128.1", "56500.0", "581.05", 1200], [1795478400, "56128.1", "56200.0", "55900.0", "56068.6", "56050.0", "0.37", 12]], "last": 1795392000 } }))
            }),
        )
        .route("/products/BTC-EUR/candles", get(|| async { axum::Json(json!([[1795478400, 55900.0, 56200.0, 56128.1, 56068.6, 0.37], [1795392000, 54875.9, 58984.3, 55799.1, 56128.1, 581.05]])) }))
        .route(
            "/v2/providers/ecb/rates",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                let row = |day: &str, rate: f64| json!({ "date": day, "base": q["base"], "quote": q["quotes"], "rate": rate });
                axum::Json(json!([row("2026-11-20", 1.0901), row("2026-11-21", 1.0905), row("2026-11-23", 1.0939)]))
            }),
        );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    at
}

#[tokio::test]
async fn candles_come_from_kraken_from_coinbase_when_it_fails_and_are_kept_a_while() {
    let at = stand_in(false).await;
    let m = Markets::new(Feeds::at(&at), std::sync::Arc::new(crate::db::Db::memory().unwrap()));
    let got = m.candles("BTC/EUR", 1440, false).await.unwrap();
    assert_eq!((got.from.as_str(), got.candles.len()), ("Kraken", 2));
    assert_eq!(got.candles[0], Candle { t: 1_795_392_000_000, o: 54875.9, h: 58984.3, l: 55799.1, c: 56128.1, v: 581.05 });
    let again = m.candles("BTC/EUR", 1440, false).await.unwrap();
    assert!(again.age_ms < 1000 && again.candles == got.candles, "kept, not asked again");

    let at = stand_in(true).await;
    let m = Markets::new(Feeds::at(&at), std::sync::Arc::new(crate::db::Db::memory().unwrap()));
    let got = m.candles("BTC/EUR", 1440, false).await.unwrap();
    assert_eq!(got.from, "Coinbase");
    assert!(got.candles[0].t < got.candles[1].t, "oldest first, as every chart wants them");
    assert_eq!((got.candles[1].o, got.candles[1].h, got.candles[1].l), (56128.1, 56200.0, 55900.0), "Coinbase's own order of fields read right");

    let fx = m.candles("EUR/USD", 1440, false).await.unwrap();
    assert_eq!((fx.from.as_str(), fx.candles.len(), fx.candles[1].c), ("the European Central Bank", 2, 1.0939), "no candle for a Saturday");
    assert!(m.candles("EUR/USD", 60, false).await.unwrap_err().to_string().contains("only daily candles"));
    // A stock, with no token: said plainly.
    let e = m.candles("AAPL", 1440, false).await.unwrap_err().to_string();
    assert!(e.contains("Tiingo") && e.contains("token"), "{e}");
}

#[tokio::test]
async fn a_keyring_that_asks_first_holds_nothing_else_up() {
    let home = crate::testing::TempDir::new("demido-stocks-asked");
    let vault = crate::vault::tests::asking_first(&home, TIINGO_KEY, "tiingo-test-token-1234");
    let m = Markets::new(Feeds::default(), Arc::new(crate::db::Db::memory().unwrap())).with_vault(vault);
    let (key, turns) = crate::vault::tests::turns_beside(m.tiingo_key()).await;
    assert_eq!(key.unwrap(), "tiingo-test-token-1234");
    assert!(turns > 5, "{turns}");
}

/// Stocks from Tiingo, with the person's token (M21, M22), against a stand-in that answers as its documentation says.
#[tokio::test]
async fn stocks_come_from_tiingo_with_the_persons_token_and_are_kept_under_its_hourly_limit() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let asked = Arc::new(AtomicUsize::new(0));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let token_ok = |h: &axum::http::HeaderMap| h.get("authorization").and_then(|v| v.to_str().ok()) == Some("Token tiingo-test-token-1234");
    let app = axum::Router::new()
        .route(
            "/tiingo/utilities/search",
            get(move |h: axum::http::HeaderMap, Query(q): Query<HashMap<String, String>>| async move {
                assert!(token_ok(&h));
                assert_eq!(q["query"], "apple");
                axum::Json(json!([
                    { "ticker": "AAPL", "name": "Apple Inc", "assetType": "Stock", "isActive": true },
                    { "ticker": "APLE", "name": "Apple Hospitality REIT", "assetType": "Stock", "isActive": true },
                    { "ticker": "APPLX", "name": "Some Apple Fund", "assetType": "Mutual Fund", "isActive": true },
                    { "ticker": "APLL", "name": "Delisted Apple", "assetType": "Stock", "isActive": false }
                ]))
            }),
        )
        .route(
            "/tiingo/daily/aapl/prices",
            get({
                let asked = asked.clone();
                move |h: axum::http::HeaderMap, Query(q): Query<HashMap<String, String>>| async move {
                    asked.fetch_add(1, Ordering::SeqCst);
                    if !token_ok(&h) {
                        return (axum::http::StatusCode::UNAUTHORIZED, axum::Json(json!({ "detail": "Invalid token." })));
                    }
                    assert_eq!(q["resampleFreq"], "daily");
                    (axum::http::StatusCode::OK, axum::Json(json!([
                        { "date": "2026-12-08T00:00:00.000Z", "open": 400.0, "high": 410.0, "low": 395.0, "close": 405.0, "volume": 1000, "adjOpen": 200.0, "adjHigh": 205.0, "adjLow": 197.5, "adjClose": 202.5, "adjVolume": 2000 },
                        { "date": "2026-12-09T00:00:00.000Z", "open": 405.0, "high": 420.0, "low": 404.0, "close": 418.0, "volume": 1100, "adjOpen": 202.5, "adjHigh": 210.0, "adjLow": 202.0, "adjClose": 209.0, "adjVolume": 2200 }
                    ])))
                }
            }),
        )
        .route(
            "/tiingo/equity/intraday/aapl/prices",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                assert_eq!((q["resampleFreq"].as_str(), q["columns"].as_str()), ("1hour", "open,high,low,close,volume"));
                axum::Json(json!([{ "date": "2026-12-09T15:30:00.000Z", "open": 209.0, "high": 210.0, "low": 208.5, "close": 209.5, "volume": 12000 }]))
            }),
        );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let home = crate::testing::TempDir::new("demido-stocks");
    let vault = Arc::new(crate::vault::Vault::in_file(&home));
    let m = Markets::new(Feeds::at(&at), Arc::new(crate::db::Db::memory().unwrap())).with_vault(vault.clone());
    // No token: Demido's own symbols only, and stocks say what they need.
    let find = |words: &str| catalogue::Wanted { words: words.into(), ..Default::default() };
    let none = m.search(&find("apple")).await.unwrap();
    assert!(none.symbols.iter().all(|s| s.kind != "stock") && none.problem.is_some_and(|p| p.starts_with("Not every symbol")), "the lists did not come, which is said");
    assert!(m.candles("AAPL", 1440, false).await.unwrap_err().to_string().contains("token"));
    vault.put(TIINGO_KEY, "tiingo-test-token-1234").unwrap();
    // Its search: stocks and ETFs still quoted, not funds, not delisted ones; kept a day.
    let found = m.search(&find("Apple")).await.unwrap().symbols;
    assert_eq!(found.iter().filter(|s| s.kind == "stock").map(|s| s.id.as_str()).collect::<Vec<_>>(), ["AAPL", "APLE"]);
    assert_eq!(found.iter().find(|s| s.id == "AAPL").unwrap().intervals, STOCK_INTERVALS);
    m.search(&find("apple")).await.unwrap();
    // Daily candles, adjusted for splits and dividends, oldest first, with the ticker as written; then kept.
    let daily = m.candles("aapl", 1440, false).await.unwrap();
    assert_eq!((daily.symbol.as_str(), daily.from.as_str(), daily.candles.len()), ("AAPL", "Tiingo", 2));
    assert_eq!(daily.candles[1], Candle { t: 1_796_774_400_000, o: 202.5, h: 210.0, l: 202.0, c: 209.0, v: 2200.0 });
    m.candles("AAPL", 1440, true).await.unwrap();
    assert_eq!(asked.load(Ordering::SeqCst), 1, "asked once: kept, even when asked again within the minute");
    let hourly = m.candles("AAPL", 60, false).await.unwrap();
    assert_eq!(hourly.candles[0].c, 209.5);
    assert!(m.candles("AAPL", 1, false).await.unwrap_err().to_string().contains("not 1 minutes"));
    assert_eq!(m.stocks().asked_this_hour, 3, "the search, the day, the hour");
    // Near the hour's limit, what was kept is shown, and nothing more is asked.
    for _ in 0..TIINGO_STOPS_AT {
        m.asked.lock().unwrap().push_back(Instant::now());
    }
    m.kept.lock().unwrap().values_mut().for_each(|k| k.0 = Instant::now() - Duration::from_secs(4000));
    let kept = m.candles("AAPL", 1440, false).await.unwrap();
    assert!(kept.age_ms > 3_000_000 && asked.load(Ordering::SeqCst) == 1, "shown as kept, with its age");
    assert!(matches!(m.candles("MSFT", 1440, false).await, Err(Error::Busy(_))));
    // A token Tiingo refuses is said so.
    let refused = Markets::new(Feeds::at(&at), Arc::new(crate::db::Db::memory().unwrap())).with_vault(vault.clone());
    vault.put(TIINGO_KEY, "a-wrong-token-0000").unwrap();
    assert!(refused.candles("AAPL", 1440, false).await.unwrap_err().to_string().contains("refused the token"));
}

#[test]
fn the_script_in_an_answer_is_its_block_of_code_and_scripts_are_kept() {
    assert_eq!(script_in("Here it is:\n```pine\nindicator(\"x\")\nplot(close)\n```\nEnjoy."), "indicator(\"x\")\nplot(close)");
    assert_eq!(script_in("plot(close)"), "plot(close)");
    assert_eq!(script_in("The flow:\n```mermaid\nflowchart TD\n  A --> B\n```\nThe script:\n```\nstrategy(\"x\")\n```"), "strategy(\"x\")");
    assert_eq!(script_in("Sorry about that. Here it is:\n//@version=6\nindicator(\"x\")\nplot(close)"), "//@version=6\nindicator(\"x\")\nplot(close)");
    assert_eq!(script_in("```pinescript\nplot(close)\n```"), "plot(close)");
    let asked = asked_to_write("an EMA of 10", Some("plot(ta.wma(close, 10))"), Some("line 1, column 6: ta.wma is not known"));
    assert!(asked.contains("The script so far:") && asked.contains("ta.wma is not known") && asked.ends_with("mended, in one block of code, and nothing else."));
    // An example of the kind asked for, the three slips small models made, and the ask last (M28, L13).
    assert!(asked.contains("indicator(\"RSI and its levels\"") && !asked.contains("EMA cross") && !asked.contains("strategy.exit("));
    for (asked, lang) in [("Buy when RSI(14) crosses above 30, sell above 70", "en"), ("Strategia: compra quando la EMA 20 incrocia la EMA 50", "it"), ("Achète quand le RSI passe sous 30", "fr")] {
        let a = asked_to_write(asked, None, None);
        assert!(a.contains(EXAMPLE_STRATEGY) && a.contains("strategy.exit(\"Exit\""), "{lang}");
        assert!(a.contains("never both") && a.contains("Never when=") && a.contains("no semicolons"));
        assert!(a.find(EXAMPLE_STRATEGY) < a.find("The person asked") && a.ends_with("Write the whole script, in one block of code, and nothing else."));
    }
    assert!(asked_to_write("make the lines thicker", Some("strategy(\"x\")\nplot(close)"), None).contains("EMA cross"), "a strategy to change is still a strategy");
    assert!(!asked_to_write("a 200-day moving average and the price's highest of the year", None, None).contains("EMA cross"));
    // A strategy that never trades because its close is compared with a level holding the bar's own high.
    assert_eq!(own_bar_level("h = ta.highest(high, 20)\nif ta.crossover(close, h)\n    strategy.entry(\"L\", strategy.long)"), Some("ta.highest"));
    assert_eq!(own_bar_level("h = ta.highest(high, 20)[1]\nl = ta.lowest(low, math.max(10, 2)) [1]"), None);
    let db = crate::db::Db::memory().unwrap();
    let kept = keep(&db, None, "  My EMA ", "plot(close)").unwrap();
    assert_eq!(kept.name, "My EMA");
    keep(&db, Some(&kept.id), "My EMA", "plot(open)").unwrap();
    assert_eq!(scripts(&db).unwrap().iter().map(|s| s.source.as_str()).collect::<Vec<_>>(), ["plot(open)"]);
    forget(&db, &kept.id).unwrap();
    assert!(scripts(&db).unwrap().is_empty());
}

/// A symbol's history (M24): Coinbase asked newest first, a page at a time, stopping where the pair began; only what
/// is newer asked again; made into Coinbase's missing sizes; written out as CSV. Against a stand-in.
#[tokio::test]
async fn history_is_downloaded_from_one_source_kept_and_only_the_new_part_asked_again() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let asked = Arc::new(AtomicUsize::new(0));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    // Hourly candles exist from 2026-01-01 on; anything earlier is not listed.
    let listed = 1_767_225_600i64;
    let counter = asked.clone();
    let app = axum::Router::new()
        .route(
            "/products/BTC-EUR/candles",
            get(move |Query(q): Query<HashMap<String, String>>| {
                let counter = counter.clone();
                async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    let g: i64 = q["granularity"].parse().unwrap();
                    let start = q["start"].parse::<jiff::Timestamp>().unwrap().as_second();
                    let end = q["end"].parse::<jiff::Timestamp>().unwrap().as_second();
                    assert!((end - start) / g < 300, "never more than 300 a page: {start} {end}");
                    let mut rows = Vec::new();
                    let mut t = end - end.rem_euclid(g);
                    while t >= start {
                        if t >= listed {
                            let p = 100.0 + ((t - listed) / g) as f64;
                            rows.push(json!([t, p - 1.0, p + 1.0, p, p + 0.5, 2.0]));
                        }
                        t -= g;
                    }
                    axum::Json(json!(rows))
                }
            }),
        )
        .route(
            "/v2/providers/ecb/rates",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                assert_eq!(q["from"], "1999-01-04", "the ECB from its first day");
                axum::Json(json!([{ "date": "1999-01-04", "base": "EUR", "quote": "USD", "rate": 1.1789 }, { "date": "1999-01-05", "base": "EUR", "quote": "USD", "rate": 1.179 }]))
            }),
        );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let m = Markets::new(Feeds::at(&at), Arc::new(crate::db::Db::memory().unwrap()));
    // From before the listing: paged back until a page comes back empty.
    let since = listed * 1000 - 30 * 86_400_000;
    let h = m.download(&history::Download { symbol: "BTC/EUR".into(), interval: 60, since: Some(since) }).await.unwrap();
    assert_eq!((h.source.as_str(), h.first), ("Coinbase", Some(listed * 1000)));
    let pages = asked.load(Ordering::SeqCst);
    assert_eq!(h.asked, pages);
    assert!(h.count > 8000, "nearly a year of hours: {}", h.count);
    let kept = m.history_candles("BTC/EUR", 60).unwrap();
    assert!(kept.windows(2).all(|w| w[1].t - w[0].t == 3_600_000), "every hour once, oldest first");
    // Again: only the newest part.
    let again = m.download(&history::Download { symbol: "BTC/EUR".into(), interval: 60, since: Some(since) }).await.unwrap();
    assert!(again.asked <= 2, "{} pages asked again", again.asked);
    assert_eq!(again.first, h.first);
    // Four hours, made from hours, never cut at a page's edge.
    let four = m.download(&history::Download { symbol: "BTC/EUR".into(), interval: 240, since: Some(listed * 1000) }).await.unwrap();
    let k = m.history_candles("BTC/EUR", 240).unwrap();
    assert!(k.iter().all(|c| c.t % 14_400_000 == 0) && k.windows(2).all(|w| w[1].t - w[0].t == 14_400_000), "{}", four.count);
    assert_eq!((k[0].o, k[0].c, k[0].v), (100.0, 103.5, 8.0), "first open, last close, volumes added");
    // A backtest over it, and a file of it.
    let (candles, ran) = m
        .run("strategy(\"x\")\nif bar_index % 10 == 0\n    strategy.entry(\"L\", strategy.long)\nif bar_index % 10 == 5\n    strategy.close(\"L\")", "BTC/EUR", 240, Over::History, pine::Given::new())
        .await
        .unwrap();
    assert!(candles.from.starts_with("Coinbase"), "{}", candles.from);
    assert!(candles.candles.windows(2).all(|w| w[1].t > w[0].t), "the newest after the kept, each once");
    assert!(ran.unwrap().strategy.unwrap().figures.closed_trades > 100);
    let csv = history::csv(&k[..2]);
    assert_eq!(csv.lines().next(), Some("time,open,high,low,close,volume"));
    assert!(csv.lines().nth(1).unwrap().starts_with("2026-01-01T00:00:00Z,100,"), "{csv}");
    // The ECB, from its first day; a stock with no token, said plainly.
    let fx = m.download(&history::Download { symbol: "EUR/USD".into(), interval: 1440, since: None }).await.unwrap();
    assert_eq!((fx.count, fx.source.as_str()), (2, "the European Central Bank"));
    assert!(m.download(&history::Download { symbol: "AAPL".into(), interval: 1440, since: None }).await.unwrap_err().to_string().contains("token"));
    assert_eq!(m.histories().unwrap().len(), 3);
    m.forget_history("BTC/EUR", 60).unwrap();
    assert!(m.run("strategy(\"x\")\nstrategy.entry(\"L\", strategy.long)", "BTC/EUR", 60, Over::History, pine::Given::new()).await.unwrap_err().to_string().contains("download it first"));
    // Weeks start on Mondays.
    assert_eq!(history::bucket(1_767_225_600_000, 10080), 1_766_966_400_000, "2026-01-01, a Thursday, is in the week of Monday 2025-12-29");
}

/// Alerts (M29): fired once when the price crosses, from the highs and lows since the last check; each time when
/// asked; never on the first look. Against a stand-in of Kraken's minute candles.
#[tokio::test]
async fn an_alert_fires_when_the_price_crosses_its_level_and_once_unless_asked_each_time() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let step = Arc::new(AtomicUsize::new(0));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let s = step.clone();
    let app = axum::Router::new().route(
        "/0/public/OHLC",
        get(move || {
            let s = s.clone();
            async move {
                let now = crate::now_ms() / 1000;
                // First 100; then a spike to 111 inside the minute, closing at 104; then back under.
                let (h, c) = match s.load(Ordering::SeqCst) {
                    0 => (100.5, 100.0),
                    1 => (111.0, 104.0),
                    _ => (104.0, 99.0),
                };
                axum::Json(json!({ "error": [], "result": { "XXBTZEUR": [[now - 60, "100", format!("{h}"), "98", format!("{c}"), "0", "1", 1]], "last": 0 } }))
            }
        }),
    );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let db = Arc::new(crate::db::Db::memory().unwrap());
    let events = crate::events::EventLog::new(db.clone());
    let m = Markets::new(Feeds::at(&at), db.clone());
    let once =
        m.add_alert(&alerts::NewAlert { symbol: "BTC/EUR".into(), price: 110.0, direction: "up".into(), every_time: false, message: "Take profit?".into(), ..Default::default() }).await.unwrap();
    let each = m.add_alert(&alerts::NewAlert { symbol: "BTC/EUR".into(), price: 101.0, direction: "cross".into(), every_time: true, message: String::new(), ..Default::default() }).await.unwrap();
    assert!(m.add_alert(&alerts::NewAlert { symbol: "NOPE/EUR".into(), price: 1.0, direction: "up".into(), every_time: false, message: String::new(), ..Default::default() }).await.is_err());
    let fired = || events.after(0, 100).unwrap().into_iter().filter(|e| e.kind == "markets.alert").map(|e| e.subject.unwrap_or_default()).collect::<Vec<_>>();
    let rewind = || db.with(|c| c.execute("UPDATE market_alerts SET checked_at = checked_at - 120000, fired_at = fired_at - 120000", [])).unwrap();
    m.check_alerts(&events).await.unwrap();
    assert!(fired().is_empty(), "the first look only learns the price");
    step.store(1, Ordering::SeqCst);
    rewind();
    // That it fired cannot be saved: it is not told, it is said why, and the next check finds the crossing again.
    db.with(|c| c.execute_batch("PRAGMA query_only = 1")).unwrap();
    assert!(m.check_alerts(&events).await.unwrap_err().to_string().contains("could not be saved"));
    db.with(|c| c.execute_batch("PRAGMA query_only = 0")).unwrap();
    assert!(fired().is_empty());
    m.check_alerts(&events).await.unwrap();
    let got = fired();
    assert!(got.contains(&once.id) && got.contains(&each.id), "the spike to 111 crossed both: {got:?}");
    assert_eq!(alerts::all(&db).unwrap().iter().find(|a| a.id == once.id).unwrap().state, "fired");
    step.store(2, Ordering::SeqCst);
    rewind();
    m.check_alerts(&events).await.unwrap();
    let got = fired();
    assert_eq!(got.iter().filter(|x| **x == each.id).count(), 2, "each time: down through 101 again");
    assert_eq!(got.iter().filter(|x| **x == once.id).count(), 1, "once");
    let off = m.change_alert(&each.id, &alerts::AlertChange { state: Some("off".into()), ..Default::default() }).unwrap();
    assert_eq!(off.state, "off");
    alerts::remove(&db, &once.id).unwrap();
    assert_eq!(alerts::all(&db).unwrap().len(), 1);
    assert!(alerts::crossed("down", 50.0, 51.0, 52.0, 49.0) && !alerts::crossed("up", 50.0, 51.0, 52.0, 49.0));
}

#[test]
fn layouts_are_kept_by_name() {
    let db = crate::db::Db::memory().unwrap();
    let a = keep_layout(&db, None, " Swing ", &json!({ "symbol": "BTC/EUR", "interval": 240, "on": ["ema20"] })).unwrap();
    assert_eq!(a.name, "Swing");
    assert!(keep_layout(&db, None, "swing", &json!({})).unwrap_err().to_string().contains("already called"));
    keep_layout(&db, Some(&a.id), "Swing", &json!({ "symbol": "ETH/EUR" })).unwrap();
    assert_eq!(layouts(&db).unwrap()[0].layout["symbol"], "ETH/EUR");
    forget_layout(&db, &a.id).unwrap();
    assert!(layouts(&db).unwrap().is_empty());
}
