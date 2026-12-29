//! Markets: prices from public feeds, indicators worked out here, and a Pine-compatible engine of Demido's own
//! (DECISIONS M2, M3, M7, M9, M15 to M19; research note 33). Nothing here places an order, and nothing reads
//! TradingView.
//!
//! Crypto comes from Kraken's public candles, and from Coinbase's when Kraken does not answer; currencies from the
//! European Central Bank's daily reference rates, through Frankfurter. No key, and only what the person asks
//! for, kept for a while (the caching rule, P): a candle list for a quarter of its interval, and at least 15 s.
//!
//! Stocks and ETFs (M21 to M23; research note 55) come from Tiingo, with the person's own token (`tiingo.main` in the
//! vault): no stock feed answers without a key, and Tiingo's free plan lets a person show its prices to themselves.
//! Daily and weekly candles from its end-of-day prices, adjusted for splits and dividends; shorter ones from its 24x5
//! consolidated feed, adjusted here for splits (`splits.rs`); symbols from its search. Its free plan answers 50 requests an hour, so a stock's candles are
//! kept 5 to 30 minutes, and Demido stops asking a little before the hour's 50, showing what it kept instead.

pub mod alerts;
pub mod backtest;
pub mod history;
pub mod mend;
pub mod pine;
mod splits;
pub mod ta;

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use crate::{Error, Result};

/// The built-in indicators: each a script of the engine's (M2, M17): an id, its name, its source.
pub const BUILT_IN: &[(&str, &str, &str)] = &[
    ("ema20", "EMA 20", "//@version=6\nindicator(\"EMA 20\", overlay=true)\nplot(ta.ema(close, 20), \"EMA 20\", color=color.orange)"),
    ("sma50", "SMA 50", "//@version=6\nindicator(\"SMA 50\", overlay=true)\nplot(ta.sma(close, 50), \"SMA 50\", color=color.blue)"),
    (
        "bb20",
        "Bollinger Bands 20, 2",
        "//@version=6\nindicator(\"Bollinger Bands\", overlay=true)\nbasis = ta.sma(close, 20)\ndev = 2 * ta.stdev(close, 20)\nplot(basis, \"Basis\", color=color.gray)\nplot(basis + dev, \"Upper\", color=color.teal)\nplot(basis - dev, \"Lower\", color=color.teal)",
    ),
    ("rsi14", "RSI 14", "//@version=6\nindicator(\"RSI 14\")\nplot(ta.rsi(close, 14), \"RSI\", color=color.purple)\nhline(70, \"Overbought\")\nhline(30, \"Oversold\")"),
    (
        "macd",
        "MACD 12, 26, 9",
        "//@version=6\nindicator(\"MACD\")\nmacd = ta.ema(close, 12) - ta.ema(close, 26)\nsignal = ta.ema(macd, 9)\nplot(macd, \"MACD\", color=color.blue)\nplot(signal, \"Signal\", color=color.orange)\nplot(macd - signal, \"Histogram\", color=color.gray)\nhline(0)",
    ),
];

/// One candle: when it opened (milliseconds since 1970), its prices, and how much was traded.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Candle {
    pub t: i64,
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
    pub v: f64,
}

/// A symbol Demido can show, and where its prices come from.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Symbol {
    /// `BTC/EUR`.
    pub id: String,
    pub name: String,
    /// `crypto`, `currency` or `stock` (a stock or an ETF, M21).
    pub kind: String,
    /// Who gives its prices: `Kraken (Coinbase if not)`, `the European Central Bank`.
    pub from: String,
    /// The timeframes it has, in minutes.
    pub intervals: Vec<u32>,
}

/// Crypto pairs: Demido's name, Kraken's, Coinbase's.
const CRYPTO: &[(&str, &str, &str, &str)] = &[
    ("BTC/EUR", "Bitcoin in euros", "XBTEUR", "BTC-EUR"),
    ("BTC/USD", "Bitcoin in dollars", "XBTUSD", "BTC-USD"),
    ("ETH/EUR", "Ether in euros", "ETHEUR", "ETH-EUR"),
    ("ETH/USD", "Ether in dollars", "ETHUSD", "ETH-USD"),
    ("SOL/EUR", "Solana in euros", "SOLEUR", "SOL-EUR"),
    ("SOL/USD", "Solana in dollars", "SOLUSD", "SOL-USD"),
    ("XRP/EUR", "XRP in euros", "XRPEUR", "XRP-EUR"),
    ("ADA/EUR", "Cardano in euros", "ADAEUR", "ADA-EUR"),
    ("DOGE/USD", "Dogecoin in dollars", "XDGUSD", "DOGE-USD"),
];
/// Currencies against the euro and the dollar, from the ECB's daily rates.
const CURRENCIES: &[(&str, &str)] =
    &[("EUR/USD", "Euro in dollars"), ("EUR/GBP", "Euro in pounds"), ("EUR/CHF", "Euro in Swiss francs"), ("EUR/JPY", "Euro in yen"), ("GBP/USD", "Pound in dollars"), ("USD/JPY", "Dollar in yen")];
/// The step each crypto pair's price moves in, on Kraken and on Coinbase (a tick, Pine's `syminfo.mintick`).
const TICKS: &[(&str, f64, f64)] = &[
    ("BTC/EUR", 0.1, 0.01),
    ("BTC/USD", 0.1, 0.01),
    ("ETH/EUR", 0.01, 0.01),
    ("ETH/USD", 0.01, 0.01),
    ("SOL/EUR", 0.01, 0.01),
    ("SOL/USD", 0.01, 0.01),
    ("XRP/EUR", 0.00001, 0.0001),
    ("ADA/EUR", 0.000001, 0.0001),
    ("DOGE/USD", 0.0000001, 0.00001),
];
/// Kraken's intervals, in minutes; Coinbase has 1, 5, 15, 60, 360 and 1440 of them.
const KRAKEN_INTERVALS: &[u32] = &[1, 5, 15, 30, 60, 240, 1440, 10080];

pub fn symbols() -> Vec<Symbol> {
    let mut out: Vec<Symbol> = CRYPTO
        .iter()
        .map(|(id, name, _, _)| Symbol {
            id: (*id).into(),
            name: (*name).into(),
            kind: "crypto".into(),
            from: "Kraken (Coinbase when Kraken does not answer)".into(),
            intervals: KRAKEN_INTERVALS.to_vec(),
        })
        .collect();
    out.extend(CURRENCIES.iter().map(|(id, name)| Symbol {
        id: (*id).into(),
        name: (*name).into(),
        kind: "currency".into(),
        from: "the European Central Bank's daily reference rates, through Frankfurter".into(),
        intervals: vec![1440],
    }));
    out
}

/// A stock's timeframes, in minutes (M21): the 24x5 consolidated feed's below a day, end-of-day prices for a day and
/// a week.
pub const STOCK_INTERVALS: &[u32] = &[5, 15, 30, 60, 240, 1440, 10080];
/// Tiingo's free plan answers this many requests an hour; Demido stops asking at `TIINGO_STOPS_AT`.
pub const TIINGO_PER_HOUR: usize = 50;
const TIINGO_STOPS_AT: usize = 46;
/// The vault's name for the person's Tiingo token.
pub const TIINGO_KEY: &str = "tiingo.main";

/// Whether this is a stock's symbol as Tiingo writes it: letters, digits, `.` and `-`, no pair.
pub fn is_stock(symbol: &str) -> bool {
    !symbol.is_empty() && symbol.len() <= 12 && symbol.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') && symbol.chars().any(|c| c.is_ascii_alphabetic())
}

/// A stock's symbol, as Demido shows it.
pub fn stock(ticker: &str, name: &str) -> Symbol {
    Symbol { id: ticker.to_ascii_uppercase(), name: name.into(), kind: "stock".into(), from: "Tiingo, with your token".into(), intervals: STOCK_INTERVALS.to_vec() }
}

/// Where the feeds are: a test points them at a stand-in.
#[derive(Clone, Debug)]
pub struct Feeds {
    pub kraken: String,
    pub coinbase: String,
    pub frankfurter: String,
    pub tiingo: String,
}

impl Default for Feeds {
    fn default() -> Self {
        Self {
            kraken: "https://api.kraken.com".into(),
            coinbase: "https://api.exchange.coinbase.com".into(),
            frankfurter: "https://api.frankfurter.dev".into(),
            tiingo: "https://api.tiingo.com".into(),
        }
    }
}

/// How stocks stand: the person's token (never its value), and how much of the hour's requests is used.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Stocks {
    pub key: Option<crate::vault::KeyFacts>,
    /// Requests asked of Tiingo in the last hour, by this Demido.
    pub asked_this_hour: usize,
    /// What its free plan answers in an hour.
    pub per_hour: usize,
}

/// Candles as given, with where they came from and how old the answer is.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Candles {
    pub symbol: String,
    pub interval: u32,
    pub from: String,
    pub candles: Vec<Candle>,
    /// Milliseconds since the feed was asked.
    pub age_ms: u64,
}

/// Candles kept: when they were asked for, from whom, and what came.
type Kept = (Instant, String, Vec<Candle>);
/// When a kept history was brought up to now, and its candles that were still being made.
type Tail = (Instant, Vec<Candle>);
/// Held while something is asked for that is asked once at a time.
type Turn = Arc<tokio::sync::Mutex<()>>;

pub struct Markets {
    http: reqwest::Client,
    feeds: Feeds,
    kept: Mutex<HashMap<(String, u32), Kept>>,
    pub(crate) db: std::sync::Arc<crate::db::Db>,
    /// Where the person's Tiingo token is (M21).
    vault: Option<Arc<crate::vault::Vault>>,
    /// When Tiingo was asked, in the last hour.
    asked: Mutex<VecDeque<Instant>>,
    /// Searches answered, kept a day.
    found: Mutex<HashMap<String, (Instant, Vec<Symbol>)>>,
    /// When each kept history was last brought up to now, and its candles still being made then (M24).
    tails: Mutex<HashMap<(String, u32), Tail>>,
    /// One download at a time of each history.
    loading: Mutex<HashMap<(String, u32), Turn>>,
    /// When a stock's splits were last asked for.
    splits_asked: Mutex<HashMap<String, Instant>>,
}

/// How long candles are kept before their feed is asked again. A stock's longer: Tiingo's free plan answers 50 requests
/// an hour (M21).
fn fresh_for(stock: bool, interval: u32) -> Duration {
    Duration::from_secs(match (stock, interval) {
        (true, 1440..) => 1800,
        (true, _) => (interval as u64 * 60 / 2).max(300),
        _ => (interval as u64 * 60 / 4).max(15),
    })
}

/// The smallest step of a symbol's price: the instrument's own, never read off adjusted prices. A stock's is a cent, and
/// a hundredth of one under a dollar; a currency pair's is a tenth of a pip, as TradingView has them; a crypto pair's is
/// its exchange's (`TICKS`), or a finer one when its prices show that the exchange has changed it.
fn price_step(of: &Candles) -> Option<f64> {
    if let Some((_, kraken, coinbase)) = TICKS.iter().find(|t| t.0 == of.symbol) {
        let listed = if of.from.starts_with("Kraken") { *kraken } else { *coinbase };
        return Some(listed.min(backtest::mintick(&of.candles)));
    }
    if CURRENCIES.iter().any(|c| c.0 == of.symbol) {
        return Some(if of.symbol.ends_with("JPY") { 0.001 } else { 0.00001 });
    }
    is_stock(&of.symbol).then(|| if of.candles.last().is_some_and(|c| c.c < 1.0) { 0.0001 } else { 0.01 })
}

/// What a script is told of the chart it runs on.
fn context_of(candles: &Candles) -> pine::Context {
    let pair = CRYPTO.iter().any(|c| c.0 == candles.symbol) || CURRENCIES.iter().any(|c| c.0 == candles.symbol);
    pine::Context { whole_units: !pair && is_stock(&candles.symbol), mintick: price_step(candles) }
}

/// Coinbase's candles in an answer, oldest first. It gives time, low, high, open, close and volume, the newest first.
async fn coinbase_candles(answer: reqwest::Response) -> Result<Vec<Candle>> {
    let status = answer.status();
    let got: Value = answer.json().await.map_err(net("Coinbase"))?;
    if !status.is_success() {
        return Err(Error::Net(format!("Coinbase answered {status}: {}.", got["message"].as_str().unwrap_or("no reason given"))));
    }
    let mut out: Vec<Candle> = got
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let r = r.as_array()?;
            let n = |i: usize| r.get(i).and_then(Value::as_f64).unwrap_or(f64::NAN);
            Some(Candle { t: r.first()?.as_i64()? * 1000, l: n(1), h: n(2), o: n(3), c: n(4), v: n(5) })
        })
        .collect();
    out.sort_by_key(|c| c.t);
    Ok(out)
}

fn net(who: &str) -> impl Fn(reqwest::Error) -> Error + '_ {
    move |e| Error::Net(format!("{who} could not be reached ({}).", e.without_url()))
}

impl Markets {
    pub fn new(feeds: Feeds, db: std::sync::Arc<crate::db::Db>) -> Self {
        let http = reqwest::Client::builder().user_agent(crate::web::name()).connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(20)).build().expect("a client can be made");
        Self {
            http,
            feeds,
            kept: Mutex::default(),
            db,
            vault: None,
            asked: Mutex::default(),
            found: Mutex::default(),
            tails: Mutex::default(),
            loading: Mutex::default(),
            splits_asked: Mutex::default(),
        }
    }

    /// The same, with the vault the person's Tiingo token is kept in (M21).
    pub fn with_vault(mut self, vault: Arc<crate::vault::Vault>) -> Self {
        self.vault = Some(vault);
        self
    }

    async fn tiingo_key(&self) -> Result<String> {
        let vault = self.vault.as_ref().ok_or_else(|| Error::Invalid("Stocks need a Tiingo token, and this Demido keeps no keys.".into()))?;
        vault.read(TIINGO_KEY).await?.ok_or_else(|| {
            Error::Invalid("Stocks come from Tiingo, with your own token: free for your own use at tiingo.com. Add it in Markets (the search's \"Stocks\"), or `demido keys add tiingo`.".into())
        })
    }

    /// How stocks stand.
    pub fn stocks(&self) -> Stocks {
        Stocks { key: self.vault.as_ref().and_then(|v| v.facts(TIINGO_KEY)), asked_this_hour: self.asked_in_the_hour(), per_hour: TIINGO_PER_HOUR }
    }

    fn asked_in_the_hour(&self) -> usize {
        let mut asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
        while asked.front().is_some_and(|at| at.elapsed() > Duration::from_secs(3600)) {
            asked.pop_front();
        }
        asked.len()
    }

    /// Asks Tiingo, counting the request; refused here, before Tiingo would, near the hour's limit.
    async fn tiingo(&self, path: &str, query: &[(&str, String)]) -> Result<Value> {
        let key = self.tiingo_key().await?;
        if self.asked_in_the_hour() >= TIINGO_STOPS_AT {
            return Err(Error::Busy(format!(
                "Tiingo's free plan answers {TIINGO_PER_HOUR} requests an hour, and this hour's are almost used: stocks show what was kept, and are asked again in a few minutes."
            )));
        }
        self.asked.lock().unwrap_or_else(|e| e.into_inner()).push_back(Instant::now());
        let mut url = url::Url::parse(&format!("{}{path}", self.feeds.tiingo)).map_err(|_| Error::Other("Tiingo's address is wrong".into()))?;
        for (k, v) in query {
            url.query_pairs_mut().append_pair(k, v);
        }
        let answer = self.http.get(url).header("Authorization", format!("Token {key}")).header("Content-Type", "application/json").send().await.map_err(net("Tiingo"))?;
        let status = answer.status();
        let said: Value = answer.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let detail = said["detail"].as_str().or(said["message"].as_str()).unwrap_or("no reason given");
            return Err(match status.as_u16() {
                401 | 403 => Error::Invalid(format!("Tiingo refused the token: {detail}. Check it at tiingo.com (Account, API Token).")),
                404 => Error::NotFound(format!("Tiingo has no such symbol: {detail}.")),
                429 => Error::Busy(format!("Tiingo says its limit is reached: {detail}.")),
                _ => Error::Net(format!("Tiingo answered {status}: {detail}.")),
            });
        }
        Ok(said)
    }

    /// Symbols by their name or ticker: Demido's own, and stocks and ETFs from Tiingo's search when the person gave a
    /// token (M22). A search is kept a day; with no token, only Demido's own.
    pub async fn search(&self, query: &str) -> Result<Vec<Symbol>> {
        let needle = query.trim().to_lowercase();
        let mut out: Vec<Symbol> = symbols().into_iter().filter(|s| needle.is_empty() || format!("{} {}", s.id, s.name).to_lowercase().contains(&needle)).collect();
        if needle.chars().count() < 2 || self.vault.as_ref().and_then(|v| v.facts(TIINGO_KEY)).is_none() {
            return Ok(out);
        }
        let kept = self.found.lock().unwrap_or_else(|e| e.into_inner()).get(&needle).filter(|(at, _)| at.elapsed() < Duration::from_secs(86_400)).map(|(_, s)| s.clone());
        let stocks = match kept {
            Some(s) => s,
            None => {
                let said = self.tiingo("/tiingo/utilities/search", &[("query", needle.clone())]).await?;
                let found: Vec<Symbol> = said
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|r| r["isActive"] != false && matches!(r["assetType"].as_str(), Some("Stock") | Some("ETF")))
                    .filter_map(|r| {
                        let ticker = r["ticker"].as_str()?;
                        is_stock(ticker).then(|| stock(ticker, r["name"].as_str().unwrap_or_default()))
                    })
                    .take(20)
                    .collect();
                self.found.lock().unwrap_or_else(|e| e.into_inner()).insert(needle, (Instant::now(), found.clone()));
                found
            }
        };
        out.extend(stocks);
        Ok(out)
    }

    /// A stock's candles from Tiingo (M21): end-of-day prices for a day or a week, adjusted for splits and dividends;
    /// the 24x5 consolidated feed's below a day, in regular hours.
    async fn stock_candles(&self, ticker: &str, interval: u32) -> Result<Vec<Candle>> {
        self.stock_since(ticker, interval, None).await
    }

    /// A stock's candles from a day on (`since`, in ms), or as far back as the chart shows.
    async fn stock_since(&self, ticker: &str, interval: u32, since: Option<i64>) -> Result<Vec<Candle>> {
        let day = |days_back: i64| {
            let at = since.unwrap_or(crate::now_ms() - days_back * 86_400_000);
            jiff::Timestamp::from_millisecond(at).map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::UTC).strftime("%Y-%m-%d").to_string()).unwrap_or_else(|_| "2025-01-01".into())
        };
        let ticker = ticker.to_ascii_lowercase();
        let (said, adjusted) = match interval {
            1440 | 10080 => {
                let (back, every) = if interval == 1440 { (730, "daily") } else { (3650, "weekly") };
                (self.tiingo(&format!("/tiingo/daily/{ticker}/prices"), &[("startDate", day(back)), ("resampleFreq", every.into())]).await?, true)
            }
            _ => {
                let (back, every) = match interval {
                    5 => (4, "5min"),
                    15 => (10, "15min"),
                    30 => (20, "30min"),
                    60 => (45, "1hour"),
                    _ => (180, "4hour"),
                };
                let query = [("startDate", day(back)), ("resampleFreq", every.into()), ("columns", "open,high,low,close,volume".into())];
                (self.tiingo(&format!("/tiingo/equity/intraday/{ticker}/prices"), &query).await?, false)
            }
        };
        let n = |r: &Value, plain: &str, adj: &str| (if adjusted { r[adj].as_f64() } else { None }).or_else(|| r[plain].as_f64()).unwrap_or(f64::NAN);
        let mut out: Vec<Candle> = said
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| {
                let t = r["date"].as_str()?.parse::<jiff::Timestamp>().ok()?.as_millisecond();
                Some(Candle { t, o: n(r, "open", "adjOpen"), h: n(r, "high", "adjHigh"), l: n(r, "low", "adjLow"), c: n(r, "close", "adjClose"), v: n(r, "volume", "adjVolume") })
            })
            .collect();
        out.sort_by_key(|c| c.t);
        if interval == 1440 {
            self.keep_splits(&ticker.to_ascii_uppercase(), &said)?;
        }
        if out.is_empty() {
            return Err(Error::NotFound(format!("Tiingo has no {} prices for {}.", if interval >= 1440 { "daily" } else { "intraday" }, ticker.to_ascii_uppercase())));
        }
        Ok(out)
    }

    /// Runs a script on a symbol's candles: the chart's, or its history kept on this computer (M24) up to now.
    pub async fn run(&self, source: &str, symbol: &str, interval: u32, history: bool) -> Result<(Candles, std::result::Result<pine::Ran, pine::PineError>)> {
        let candles = if history { self.history_to_now(symbol, interval).await? } else { self.candles(symbol, interval, false).await? };
        let ctx = context_of(&candles);
        let source = source.to_string();
        let bars = candles.candles.clone();
        // A backtest over years of minutes is arithmetic enough to keep off the async threads.
        let ran = tokio::task::spawn_blocking(move || pine::run_with(&source, &bars, ctx)).await.map_err(|e| Error::Other(e.to_string()))?;
        Ok((candles, ran))
    }

    /// Has a session's model write a script for what the person asked, runs it, and hands any error back to be
    /// mended, three tries at most (M3). Every try is in the session, for the person to read.
    pub async fn write(&self, chat: &std::sync::Arc<crate::chat::Chat>, ask: &Write) -> Result<Written> {
        let session = match &ask.session {
            Some(id) => id.clone(),
            None => chat.start(Some("Pine scripts"), ask.model.as_deref()).await?.id,
        };
        // What is wanted is the script in the answer: no tools while it is written (M28).
        chat.without_tools(&session, true);
        let written = self.write_in(chat, ask, session.clone()).await;
        chat.without_tools(&session, false);
        written
    }

    async fn write_in(&self, chat: &std::sync::Arc<crate::chat::Chat>, ask: &Write, session: String) -> Result<Written> {
        let candles = self.candles(&ask.symbol, ask.interval, false).await?;
        let ctx = context_of(&candles);
        let mut source = ask.source.clone().unwrap_or_default();
        let mut error: Option<String> = None;
        // A script that ran but did not do what was asked (a strategy that never trades, an indicator when a
        // strategy was asked for): handed back once more, and given if nothing better comes.
        let mut best: Option<Written> = None;
        let trading = trading_asked(&ask.request, ask.source.as_deref());
        // A strategy that runs is nearer what was asked than an indicator; of two alike, the later.
        let is_strategy = |w: &Written| w.ran.as_ref().is_some_and(|r| r.strategy.is_some());
        for tries in 1..=3 {
            let said = asked_to_write(&ask.request, Some(&source), error.as_deref());
            chat.say(&session, &said)?;
            // The answer, once it is written.
            let mut waited = 0;
            while chat.answering(&session) && waited < 20 * 60 * 10 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                waited += 1;
            }
            let answer = chat.sessions().messages(&session)?.into_iter().rev().find(|m| m.role == "assistant").map(|m| m.content).unwrap_or_default();
            source = script_in(&answer);
            let mut mended = Vec::new();
            let ran = match pine::run_with(&source, &candles.candles, ctx) {
                Ok(ran) => Ok(ran),
                // What small models get wrong is mended, when that makes it run (M28).
                Err(e) => match mend::mend(&source).and_then(|(m, said)| pine::run_with(&m, &candles.candles, ctx).ok().map(|ran| (m, said, ran))) {
                    Some((m, said, ran)) => {
                        source = m;
                        mended = said.into_iter().map(String::from).collect();
                        Ok(ran)
                    }
                    None => Err(e),
                },
            };
            match ran {
                Ok(ran) => {
                    let short = match &ran.strategy {
                        Some(test) if test.trades.is_empty() => Some(format!(
                            "it ran over the chart's {} candles and placed no order: the condition of its entry never held. Check the conditions of its if blocks{}",
                            candles.candles.len(),
                            own_bar_level(&source)
                                .map(|f| format!(". A level worked out with this bar's own price, {f}(…), is never passed by its close: compare with the bar before's, {f}(…)[1]"))
                                .unwrap_or_default()
                        )),
                        None if trading => Some("it is an indicator, and what was asked trades: it starts with strategy(…) and places its orders inside if blocks".to_string()),
                        _ => None,
                    };
                    let written = Written { session: session.clone(), source: source.clone(), tries, ran: Some(ran), error: None, mended };
                    match short {
                        Some(why) if tries < 3 => {
                            error = Some(why);
                            if best.as_ref().is_none_or(|b| is_strategy(&written) || !is_strategy(b)) {
                                best = Some(written);
                            }
                        }
                        Some(_) if best.as_ref().is_some_and(|b| is_strategy(b) && !is_strategy(&written)) => return Ok(Written { tries, ..best.unwrap_or(written) }),
                        _ => return Ok(written),
                    }
                }
                Err(e) => error = Some(e.to_string()),
            }
        }
        Ok(match best {
            Some(best) => Written { tries: 3, ..best },
            None => Written { session, source, tries: 3, ran: None, error, mended: Vec::new() },
        })
    }

    /// The candles of a symbol at an interval: kept from before while fresh, otherwise asked of its feed. A stock's are
    /// all on one scale: across a split, those before it are as if it had been made already.
    pub async fn candles(&self, symbol: &str, interval: u32, fresh: bool) -> Result<Candles> {
        let mut given = self.candles_given(symbol, interval, fresh).await?;
        if given.from == "Tiingo" && interval < 1440 {
            self.learn_splits(&given.symbol, &given.candles).await;
            given.candles = self.split_adjusted(&given.symbol, given.candles)?;
        }
        Ok(given)
    }

    /// The same, as the feed gives them.
    async fn candles_given(&self, symbol: &str, interval: u32, fresh: bool) -> Result<Candles> {
        let stock_asked = !CRYPTO.iter().any(|c| c.0 == symbol) && !CURRENCIES.iter().any(|c| c.0 == symbol) && is_stock(symbol);
        let symbol = &(if stock_asked { symbol.to_ascii_uppercase() } else { symbol.to_string() });
        let key = (symbol.to_string(), interval);
        let kept = self.kept.lock().unwrap_or_else(|e| e.into_inner()).get(&key).cloned();
        if let Some((at, from, candles)) = kept.clone()
            && (!fresh || stock_asked && at.elapsed() < Duration::from_secs(60))
            && at.elapsed() < fresh_for(stock_asked, interval)
        {
            return Ok(Candles { symbol: symbol.clone(), interval, from, candles, age_ms: at.elapsed().as_millis() as u64 });
        }
        if stock_asked {
            if !STOCK_INTERVALS.contains(&interval) {
                return Err(Error::Invalid(format!("{symbol} has candles of 5, 15, 30, 60 and 240 minutes, a day and a week, not {interval} minutes.")));
            }
            return match self.stock_candles(symbol, interval).await {
                Ok(candles) => {
                    self.kept.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (Instant::now(), "Tiingo".into(), candles.clone()));
                    Ok(Candles { symbol: symbol.clone(), interval, from: "Tiingo".into(), candles, age_ms: 0 })
                }
                // Near the hour's limit, what was kept is shown, with its age.
                Err(Error::Busy(why)) => match kept {
                    Some((at, from, candles)) => Ok(Candles { symbol: symbol.clone(), interval, from, candles, age_ms: at.elapsed().as_millis() as u64 }),
                    None => Err(Error::Busy(why)),
                },
                Err(e) => Err(e),
            };
        }
        let (from, candles) = if let Some((_, _, kraken, coinbase)) = CRYPTO.iter().find(|c| c.0 == symbol) {
            if !KRAKEN_INTERVALS.contains(&interval) {
                return Err(Error::Invalid(format!("{symbol} has candles of 1, 5, 15, 30, 60, 240, 1440 and 10080 minutes, not {interval}.")));
            }
            match self.kraken(kraken, interval).await {
                Ok(c) => ("Kraken".to_string(), c),
                Err(first) => match self.coinbase(coinbase, interval).await {
                    Ok(c) => ("Coinbase".to_string(), c),
                    Err(_) => return Err(first),
                },
            }
        } else if CURRENCIES.iter().any(|c| c.0 == symbol) {
            if interval != 1440 {
                return Err(Error::Invalid(format!("{symbol} comes from the ECB's daily rates: only daily candles.")));
            }
            ("the European Central Bank".to_string(), self.ecb(symbol, crate::now_ms() - 365 * 86_400_000).await?)
        } else {
            return Err(Error::NotFound(format!("Demido has no prices for \"{symbol}\".")));
        };
        self.kept.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (Instant::now(), from.clone(), candles.clone()));
        Ok(Candles { symbol: symbol.into(), interval, from, candles, age_ms: 0 })
    }

    async fn kraken(&self, pair: &str, interval: u32) -> Result<Vec<Candle>> {
        let mut url = url::Url::parse(&format!("{}/0/public/OHLC", self.feeds.kraken)).map_err(|_| Error::Other("Kraken's address is wrong".into()))?;
        url.query_pairs_mut().append_pair("pair", pair).append_pair("interval", &interval.to_string());
        let got: Value = self.http.get(url).send().await.map_err(net("Kraken"))?.json().await.map_err(net("Kraken"))?;
        if let Some(e) = got["error"].as_array().and_then(|e| e.first()) {
            return Err(Error::Net(format!("Kraken said: {}", e.as_str().unwrap_or("an error"))));
        }
        let rows = got["result"].as_object().and_then(|r| r.iter().find(|(k, _)| *k != "last").map(|(_, v)| v.clone())).unwrap_or(Value::Null);
        let num = |v: &Value| v.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| v.as_f64()).unwrap_or(f64::NAN);
        Ok(rows
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| {
                let r = r.as_array()?;
                Some(Candle { t: r.first()?.as_i64()? * 1000, o: num(&r[1]), h: num(&r[2]), l: num(&r[3]), c: num(&r[4]), v: num(r.get(6)?) })
            })
            .collect())
    }

    async fn coinbase(&self, product: &str, interval: u32) -> Result<Vec<Candle>> {
        let granularity = match interval {
            1 => 60,
            5 => 300,
            15 => 900,
            60 => 3600,
            1440 => 86400,
            _ => return Err(Error::Invalid("Coinbase has no candles of that size".into())),
        };
        let mut url = url::Url::parse(&format!("{}/products/{product}/candles", self.feeds.coinbase)).map_err(|_| Error::Other("Coinbase's address is wrong".into()))?;
        url.query_pairs_mut().append_pair("granularity", &granularity.to_string());
        coinbase_candles(self.http.get(url).send().await.map_err(net("Coinbase"))?).await
    }

    /// The ECB's daily rates for a pair from a day on, as candles whose four prices are the day's rate.
    async fn ecb(&self, symbol: &str, since_ms: i64) -> Result<Vec<Candle>> {
        let (base, quote) = symbol.split_once('/').ok_or_else(|| Error::Invalid("a currency pair is two codes".into()))?;
        let since = jiff::Timestamp::from_millisecond(since_ms.max(915_408_000_000))
            .map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::UTC).strftime("%Y-%m-%d").to_string())
            .unwrap_or_else(|_| "2025-01-01".into());
        let mut url = url::Url::parse(&format!("{}/v1/{since}..", self.feeds.frankfurter)).map_err(|_| Error::Other("Frankfurter's address is wrong".into()))?;
        url.query_pairs_mut().append_pair("base", base).append_pair("symbols", quote);
        let answer = self.http.get(url).send().await.map_err(net("Frankfurter"))?;
        let status = answer.status();
        let got: Value = answer.json().await.map_err(net("Frankfurter"))?;
        if !status.is_success() {
            return Err(Error::Net(format!("Frankfurter answered {status}: {}.", got["message"].as_str().unwrap_or("no reason given"))));
        }
        let mut out: Vec<Candle> = got["rates"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(day, rates)| {
                let rate = rates.get(quote)?.as_f64()?;
                let t = format!("{day}T00:00:00").parse::<jiff::civil::DateTime>().ok()?.to_zoned_datetime(jiff::tz::TimeZone::UTC).ok()?.timestamp().as_millisecond();
                Some(Candle { t, o: rate, h: rate, l: rate, c: rate, v: 0.0 })
            })
            .collect();
        out.sort_by_key(|c| c.t);
        Ok(out)
    }
}

/// What the person asks a model to write, on which chart.
#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct Write {
    pub request: String,
    pub symbol: String,
    pub interval: u32,
    /// The script to start from, when there is one.
    #[serde(default)]
    pub source: Option<String>,
    /// The session to write it in; a new one, "Pine scripts", when left out.
    #[serde(default)]
    pub session: Option<String>,
    /// The model, for a new session.
    #[serde(default)]
    pub model: Option<String>,
}

/// What came of it: the last script, how many tries, and what it gave or the error it still has.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Written {
    pub session: String,
    pub source: String,
    pub tries: u32,
    pub ran: Option<pine::Ran>,
    pub error: Option<String>,
    /// What Demido mended in the model's script so that it runs (M28), said in the window.
    pub mended: Vec<String>,
}

/// A script of the person's, kept on this computer (M12).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Script {
    pub id: String,
    pub name: String,
    pub source: String,
    pub updated_at: i64,
}

/// The scripts kept, the newest first.
pub fn scripts(db: &crate::db::Db) -> Result<Vec<Script>> {
    db.with(|c| {
        c.prepare("SELECT id, name, source, updated_at FROM pine_scripts ORDER BY updated_at DESC")?
            .query_map([], |r| Ok(Script { id: r.get(0)?, name: r.get(1)?, source: r.get(2)?, updated_at: r.get(3)? }))?
            .collect()
    })
}

/// Keeps a script: a new one without an id, or in place of the one with it.
pub fn keep(db: &crate::db::Db, id: Option<&str>, name: &str, source: &str) -> Result<Script> {
    if source.len() > 100_000 {
        return Err(Error::Invalid("A script is kept up to 100,000 characters.".into()));
    }
    let name = if name.trim().is_empty() { "Script".to_string() } else { name.trim().chars().take(80).collect() };
    let id = id.map(str::to_string).unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string()[..8].to_string());
    let at = crate::now_ms();
    db.with(|c| {
        c.execute(
            "INSERT INTO pine_scripts (id, name, source, updated_at) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (id) DO UPDATE SET name = ?2, source = ?3, updated_at = ?4",
            rusqlite::params![id, name, source, at],
        )
    })?;
    Ok(Script { id, name, source: source.into(), updated_at: at })
}

pub fn forget(db: &crate::db::Db, id: &str) -> Result<()> {
    db.with(|c| c.execute("DELETE FROM pine_scripts WHERE id = ?1", [id]))?;
    Ok(())
}

/// A saved layout of the chart (M30): its name, and what it holds, as the window gives it (symbol, timeframe, chart
/// type, indicators, drawings, compared symbols).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Layout {
    pub id: String,
    pub name: String,
    pub layout: Value,
    pub updated_at: i64,
}

/// The saved layouts, the newest first.
pub fn layouts(db: &crate::db::Db) -> Result<Vec<Layout>> {
    db.with(|c| {
        c.prepare("SELECT id, name, layout, updated_at FROM market_layouts ORDER BY updated_at DESC")?
            .query_map([], |r| Ok(Layout { id: r.get(0)?, name: r.get(1)?, layout: serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or(Value::Null), updated_at: r.get(3)? }))?
            .collect()
    })
}

/// Saves a layout: a new one without an id, or in place of the one with it. Two may not share a name.
pub fn keep_layout(db: &crate::db::Db, id: Option<&str>, name: &str, layout: &Value) -> Result<Layout> {
    let name: String = name.trim().chars().take(80).collect();
    if name.is_empty() {
        return Err(Error::Invalid("A layout needs a name.".into()));
    }
    let text = layout.to_string();
    if text.len() > 1_000_000 {
        return Err(Error::Invalid("A layout is kept up to 1 MB.".into()));
    }
    if layouts(db)?.iter().any(|l| l.name.to_lowercase() == name.to_lowercase() && Some(l.id.as_str()) != id) {
        return Err(Error::Invalid(format!("A layout is already called \"{name}\".")));
    }
    let id = id.map(str::to_string).unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string()[..10].to_string());
    let at = crate::now_ms();
    db.with(|c| {
        c.execute(
            "INSERT INTO market_layouts (id, name, layout, updated_at) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (id) DO UPDATE SET name = ?2, layout = ?3, updated_at = ?4",
            rusqlite::params![id, name, text, at],
        )
    })?;
    Ok(Layout { id, name, layout: layout.clone(), updated_at: at })
}

pub fn forget_layout(db: &crate::db::Db, id: &str) -> Result<()> {
    db.with(|c| c.execute("DELETE FROM market_layouts WHERE id = ?1", [id]))?;
    Ok(())
}

/// The script in a model's answer: its block of code that is Pine (one block, or one that says so, not a chart in
/// Mermaid), or else the answer from its first line of Pine (`//@version`, `indicator(`, `strategy(`), or the whole.
pub fn script_in(answer: &str) -> String {
    let blocks: Vec<(&str, &str)> = answer
        .split("```")
        .skip(1)
        .step_by(2)
        .map(|block| {
            let lang = block.split('\n').next().unwrap_or_default().trim();
            let lang = if lang.chars().all(|c| c.is_alphanumeric() || c == '-') { lang } else { "" };
            (lang, block[lang.len()..].trim_start_matches('\n').trim())
        })
        .collect();
    let pine = |b: &&(&str, &str)| b.0.to_lowercase().starts_with("pine") || ["indicator(", "strategy(", "plot("].iter().any(|w| b.1.contains(w));
    if let Some((_, block)) = blocks.iter().find(pine).or_else(|| blocks.iter().find(|b| b.0 != "mermaid")).or(blocks.first()) {
        return block.to_string();
    }
    let lines: Vec<&str> = answer.lines().collect();
    match lines.iter().position(|l| ["//@version", "indicator(", "strategy(", "study("].iter().any(|w| l.trim_start().starts_with(w))) {
        Some(at) => lines[at..].join("\n").trim().to_string(),
        None => answer.trim().to_string(),
    }
}

/// A strategy written as Demido's engine wants it, and the window's example: shown to a model asked for one (M28).
pub const EXAMPLE_STRATEGY: &str = "//@version=6
strategy(\"EMA cross\", overlay=true, initial_capital=10000, default_qty_type=strategy.percent_of_equity, default_qty_value=100, commission_value=0.1)
fast = ta.ema(close, input.int(9, \"Fast\"))
slow = ta.ema(close, input.int(21, \"Slow\"))
plot(fast, \"Fast\", color=color.green)
plot(slow, \"Slow\", color=color.red)
if ta.crossover(fast, slow)
    strategy.entry(\"Long\", strategy.long)
if ta.crossunder(fast, slow)
    strategy.close(\"Long\")";

/// An indicator written the same way, shown when what is asked is not about trading.
const EXAMPLE_INDICATOR: &str = "//@version=6
indicator(\"RSI and its levels\", overlay=false)
r = ta.rsi(close, input.int(14, \"Length\"))
plot(r, \"RSI\", color=color.purple)
hline(70, \"Overbought\")
hline(30, \"Oversold\")";

/// Whether a request asks for something that trades (a strategy), in the languages Demido's people write in; or
/// the script to change is one already.
fn trading_asked(request: &str, current: Option<&str>) -> bool {
    let r = format!(" {} ", request.to_lowercase());
    const WORDS: [&str; 30] = [
        "strateg",
        "backtest",
        "buy",
        "sell",
        "go long",
        "go short",
        "long and short",
        "entry",
        "entries",
        "exit",
        "stop loss",
        "stop-loss",
        "take profit",
        "take-profit",
        " trade",
        "compra",
        "vend",
        " entra ",
        "esci",
        "posizion",
        "comprar",
        "vender",
        "acheter",
        "vendre",
        "achète",
        "kaufen",
        "verkauf",
        "einstieg",
        "ausstieg",
        "trading",
    ];
    WORDS.iter().any(|w| r.contains(w)) || current.is_some_and(|c| c.contains("strategy("))
}

/// The `ta.highest` or `ta.lowest` a script compares the close with on the same bar, which it can never pass (the
/// level holds this bar's own high or low): the commonest strategy that never trades.
fn own_bar_level(source: &str) -> Option<&'static str> {
    ["ta.highest", "ta.lowest"].into_iter().find(|f| {
        source.match_indices(f).any(|(at, _)| {
            let rest = &source[at..];
            let mut depth = 0;
            let end = rest.char_indices().find(|&(_, c)| {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                depth == 0 && c == ')'
            });
            end.is_some_and(|(e, _)| !rest[e + 1..].trim_start().starts_with('['))
        })
    })
}

/// What a model is asked, to write a script for the person (M3, M28): a script of the kind asked for, written as
/// the engine wants it; the three ways small models were seen to go wrong; the rest of what the engine reads, as a
/// list; then the script to mend and its error when there are, and the request. Material first, the ask last (L13).
pub fn asked_to_write(request: &str, current: Option<&str>, error: Option<&str>) -> String {
    let strategy = trading_asked(request, current);
    let mut out = format!(
        "Demido's chart runs a part of Pine Script v6. {} written for it:\n```pine\n{}\n```\n\n",
        if strategy { "A strategy (Demido backtests it on the chart's candles)" } else { "An indicator" },
        if strategy { EXAMPLE_STRATEGY } else { EXAMPLE_INDICATOR }
    );
    out.push_str("Write it the same way:\n");
    out.push_str("- after //@version=6, one line: strategy(…) for a script that trades, or indicator(…) for one that only draws. One of them, never both.\n");
    out.push_str("- an order (strategy.entry, strategy.close, strategy.exit) goes inside an if block, its line indented by 4 spaces. Never when=.\n");
    out.push_str("- one statement on each line, with no semicolons. plot(…) and hline(…) at the left edge, never inside an if.\n\n");
    out.push_str("It also knows: open, high, low, close, volume, hl2, hlc3, bar_index; x[1], the bar before; ta.sma, ta.ema, ta.rma, ta.wma, ta.rsi, ta.stdev, ta.atr(length), ta.highest, ta.lowest, ta.change, ta.crossover, ta.crossunder, ta.barssince, ta.valuewhen; math.abs, math.max, math.min, math.round; nz; input.int, input.float; a ? b : c; and, or, not; else if and else; var and :=.");
    if strategy {
        out.push_str(" Orders: strategy.entry(\"Short\", strategy.short), strategy.close(\"Long\"), strategy.close_all(), strategy.exit(\"Exit\", \"Long\", stop=strategy.position_avg_price * 0.95, limit=strategy.position_avg_price * 1.1) for a stop 5% under the entry and a target 10% over it; read strategy.position_size and strategy.position_avg_price. In strategy(…): initial_capital, default_qty_type=strategy.percent_of_equity or strategy.fixed or strategy.cash, default_qty_value, commission_value (percent), pyramiding.");
    }
    out.push_str(" Not known: for, while, switch, functions of your own, request.*, ta.macd and ta.bb (work them out with ta.ema, ta.sma and ta.stdev), plotshape, labels, tables.\n\n");
    if let Some(current) = current.filter(|c| !c.trim().is_empty()) {
        out.push_str(&format!("The script so far:\n```pine\n{}\n```\n\n", current.trim()));
    }
    if let Some(error) = error {
        out.push_str(&format!("When it was run, Demido's chart said: {error}\n\n"));
    }
    out.push_str(&format!("The person asked: \"{}\"\n\n", request.trim()));
    out.push_str(if error.is_some() { "Write the whole script again, mended, in one block of code, and nothing else." } else { "Write the whole script, in one block of code, and nothing else." });
    out
}

#[cfg(test)]
mod tests;
