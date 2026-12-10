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
                assert_eq!((q["pair"].as_str(), q["interval"].as_str()), ("XBTEUR", "1440"));
                axum::Json(json!({ "error": [], "result": { "XXBTZEUR": [[1795392000, "54875.9", "58984.3", "55799.1", "56128.1", "56500.0", "581.05", 1200], [1795478400, "56128.1", "56200.0", "55900.0", "56068.6", "56050.0", "0.37", 12]], "last": 1795392000 } }))
            }),
        )
        .route("/products/BTC-EUR/candles", get(|| async { axum::Json(json!([[1795478400, 55900.0, 56200.0, 56128.1, 56068.6, 0.37], [1795392000, 54875.9, 58984.3, 55799.1, 56128.1, 581.05]])) }))
        .route("/v1/{range}", get(|Query(q): Query<HashMap<String, String>>| async move { axum::Json(json!({ "base": q["base"], "rates": { "2026-11-23": { "USD": 1.0939 }, "2026-11-20": { "USD": 1.0901 } } })) }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    at
}

#[tokio::test]
async fn candles_come_from_kraken_from_coinbase_when_it_fails_and_are_kept_a_while() {
    let at = stand_in(false).await;
    let m = Markets::new(Feeds { kraken: at.clone(), coinbase: at.clone(), frankfurter: at.clone(), tiingo: at.clone() }, std::sync::Arc::new(crate::db::Db::memory().unwrap()));
    let got = m.candles("BTC/EUR", 1440, false).await.unwrap();
    assert_eq!((got.from.as_str(), got.candles.len()), ("Kraken", 2));
    assert_eq!(got.candles[0], Candle { t: 1_795_392_000_000, o: 54875.9, h: 58984.3, l: 55799.1, c: 56128.1, v: 581.05 });
    let again = m.candles("BTC/EUR", 1440, false).await.unwrap();
    assert!(again.age_ms < 1000 && again.candles == got.candles, "kept, not asked again");

    let at = stand_in(true).await;
    let m = Markets::new(Feeds { kraken: at.clone(), coinbase: at.clone(), frankfurter: at.clone(), tiingo: at.clone() }, std::sync::Arc::new(crate::db::Db::memory().unwrap()));
    let got = m.candles("BTC/EUR", 1440, false).await.unwrap();
    assert_eq!(got.from, "Coinbase");
    assert!(got.candles[0].t < got.candles[1].t, "oldest first, as every chart wants them");
    assert_eq!((got.candles[1].o, got.candles[1].h, got.candles[1].l), (56128.1, 56200.0, 55900.0), "Coinbase's own order of fields read right");

    let fx = m.candles("EUR/USD", 1440, false).await.unwrap();
    assert_eq!((fx.from.as_str(), fx.candles.len(), fx.candles[1].c), ("the European Central Bank", 2, 1.0939));
    assert!(m.candles("EUR/USD", 60, false).await.unwrap_err().to_string().contains("only daily candles"));
    // A stock, with no token: said plainly.
    let e = m.candles("AAPL", 1440, false).await.unwrap_err().to_string();
    assert!(e.contains("Tiingo") && e.contains("token"), "{e}");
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
    let m = Markets::new(Feeds { kraken: at.clone(), coinbase: at.clone(), frankfurter: at.clone(), tiingo: at.clone() }, Arc::new(crate::db::Db::memory().unwrap())).with_vault(vault.clone());
    // No token: Demido's own symbols only, and stocks say what they need.
    assert!(m.search("apple").await.unwrap().iter().all(|s| s.kind != "stock"));
    assert!(m.candles("AAPL", 1440, false).await.unwrap_err().to_string().contains("token"));
    vault.put(TIINGO_KEY, "tiingo-test-token-1234").unwrap();
    // Its search: stocks and ETFs still quoted, not funds, not delisted ones; kept a day.
    let found = m.search("Apple").await.unwrap();
    assert_eq!(found.iter().filter(|s| s.kind == "stock").map(|s| s.id.as_str()).collect::<Vec<_>>(), ["AAPL", "APLE"]);
    assert_eq!(found.iter().find(|s| s.id == "AAPL").unwrap().intervals, STOCK_INTERVALS);
    m.search("apple").await.unwrap();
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
    let refused = Markets::new(Feeds { kraken: at.clone(), coinbase: at.clone(), frankfurter: at.clone(), tiingo: at.clone() }, Arc::new(crate::db::Db::memory().unwrap())).with_vault(vault.clone());
    vault.put(TIINGO_KEY, "a-wrong-token-0000").unwrap();
    assert!(refused.candles("AAPL", 1440, false).await.unwrap_err().to_string().contains("refused the token"));
}

#[test]
fn the_script_in_an_answer_is_its_block_of_code_and_scripts_are_kept() {
    assert_eq!(script_in("Here it is:\n```pine\nindicator(\"x\")\nplot(close)\n```\nEnjoy."), "indicator(\"x\")\nplot(close)");
    assert_eq!(script_in("plot(close)"), "plot(close)");
    let asked = asked_to_write("an EMA of 10", Some("plot(ta.wma(close, 10))"), Some("line 1, column 6: ta.wma is not known"));
    assert!(asked.contains("The script so far:") && asked.contains("ta.wma is not known") && asked.ends_with("mended, in one block of code, and nothing else."));
    let db = crate::db::Db::memory().unwrap();
    let kept = keep(&db, None, "  My EMA ", "plot(close)").unwrap();
    assert_eq!(kept.name, "My EMA");
    keep(&db, Some(&kept.id), "My EMA", "plot(open)").unwrap();
    assert_eq!(scripts(&db).unwrap().iter().map(|s| s.source.as_str()).collect::<Vec<_>>(), ["plot(open)"]);
    forget(&db, &kept.id).unwrap();
    assert!(scripts(&db).unwrap().is_empty());
}
