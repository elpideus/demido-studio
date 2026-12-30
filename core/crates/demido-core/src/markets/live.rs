//! Prices as they change (DECISIONS M36): the public streams of Kraken (WebSocket v2: `ohlc` and `ticker`) and of
//! Coinbase (`matches`, `ticker_batch` and `heartbeat`), with no key. A stream is open only while someone looks or an
//! alert needs it: a window says what it shows and says so again while it does (`look`), the alerts say theirs
//! (`alerts.rs`), and half a minute after the last of them the connection is closed. Rates and stocks have no public
//! stream, and are asked as before.
//!
//! What comes is put into the candles kept (`Markets::kept`), so that everything that reads them has the newest, and is
//! told to the open windows a few times a second at most (`markets.live`, told and not kept in the log). A connection
//! that breaks is made again, waiting longer each time; what was missed meanwhile is asked for the usual way.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Notify, watch};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{Message, handshake, protocol::Role};
use utoipa::ToSchema;

use super::catalogue::Source;
use super::history::bucket;
use super::{Candle, Markets};
use crate::events::EventLog;
use crate::{Error, Result};

/// A window's word on what it shows holds this long: it says it again every half minute.
const LOOKS_FOR: Duration = Duration::from_secs(90);
/// A stream nobody needs any more is closed after this.
const LINGERS: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 30 });
/// How often what changed is told.
const TOLD_EVERY: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 400 });
/// How often a connection is looked at, and one that said nothing for so long is taken for dead: both exchanges say
/// something every second.
const BEAT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 15 });
const SILENT: Duration = Duration::from_secs(60);
/// The wait before a connection is made again: it doubles from the first to the longest.
const FIRST_PAUSE: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 2_000 });
const LONGEST_PAUSE: Duration = Duration::from_secs(120);
/// So many symbols in one request.
const AT_ONCE: usize = 50;
/// A window follows at most so many charts and prices.
const MOST_CHARTS: usize = 16;
const MOST_PRICES: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Exchange {
    Kraken,
    Coinbase,
}

impl Exchange {
    fn name(self) -> &'static str {
        match self {
            Exchange::Kraken => super::catalogue::KRAKEN,
            Exchange::Coinbase => super::catalogue::COINBASE,
        }
    }
}

/// A chart's candles.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
pub struct LiveChart {
    pub symbol: String,
    pub interval: u32,
}

/// What a window shows, to be told of as it changes.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
#[schema(as = MarketsLook)]
pub struct Look {
    /// A name the window gives itself, one for each.
    pub window: String,
    #[serde(default)]
    pub charts: Vec<LiveChart>,
    /// Symbols whose price alone is shown.
    #[serde(default)]
    pub prices: Vec<String>,
}

/// How a stream stands.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
pub struct Stream {
    pub exchange: String,
    /// `off` (nobody needs it), `connecting`, `on` or `down`.
    pub state: String,
    pub problem: Option<String>,
}

/// How the streams stand, and what they say the changes of.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
pub struct LiveNow {
    pub streams: Vec<Stream>,
    pub charts: Vec<LiveChart>,
    pub prices: Vec<String>,
}

/// What a price did while it was followed: its last, and its highest and lowest since the alerts last looked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moved {
    pub last: f64,
    pub high: f64,
    pub low: f64,
    /// Followed without a break since, in ms since 1970.
    pub since: i64,
}

struct Looked {
    charts: Vec<LiveChart>,
    prices: Vec<String>,
    /// Every trade counts: an alert's.
    closely: bool,
    until: Instant,
}

/// What an exchange is to say, by its own names, with Demido's.
#[derive(Clone, Debug, Default, PartialEq)]
struct Wanted {
    charts: BTreeMap<(u32, String), String>,
    prices: BTreeMap<String, String>,
    closely: BTreeSet<String>,
}

impl Wanted {
    fn is_empty(&self) -> bool {
        self.charts.is_empty() && self.prices.is_empty()
    }
    /// Coinbase's pairs of which every trade is told, and those of which the price now and then is.
    fn channels(&self) -> (BTreeSet<&String>, BTreeSet<&String>) {
        let all: BTreeSet<&String> = self.charts.keys().map(|k| &k.1).chain(&self.closely).collect();
        let some = self.prices.keys().filter(|p| !all.contains(p)).collect();
        (all, some)
    }
}

#[derive(Default)]
struct Side {
    stream: Stream,
    /// Followed since.
    charts: HashMap<LiveChart, Instant>,
    prices: HashMap<String, Instant>,
}

/// What changed and is not told yet.
#[derive(Default)]
struct News {
    candles: BTreeMap<(String, u32, i64), Candle>,
    prices: BTreeMap<String, f64>,
}

pub struct Live {
    looks: Mutex<HashMap<String, Looked>>,
    changed: watch::Sender<u64>,
    sides: [Mutex<Side>; 2],
    moved: Mutex<HashMap<String, Moved>>,
    news: Mutex<News>,
    something: Notify,
    /// A price an alert is on moved.
    pub(super) alerted: Notify,
    /// The closes that alerts in percent are from, by symbol and how long ago, for the day they hold.
    pub(super) before: Mutex<HashMap<(String, u32), (i64, f64)>>,
    http: reqwest::Client,
}

impl Default for Live {
    fn default() -> Self {
        // A WebSocket begins as a request of HTTP 1.1. The system's proxy and certificates are the client's, as with any
        // other request.
        let http = reqwest::Client::builder().user_agent(crate::web::name()).http1_only().connect_timeout(Duration::from_secs(10)).build().expect("a client can be made");
        let side = |e: Exchange| Mutex::new(Side { stream: Stream { exchange: e.name().into(), state: "off".into(), problem: None }, ..Side::default() });
        Self {
            looks: Mutex::default(),
            changed: watch::Sender::new(0),
            sides: [side(Exchange::Kraken), side(Exchange::Coinbase)],
            moved: Mutex::default(),
            news: Mutex::default(),
            something: Notify::new(),
            alerted: Notify::new(),
            before: Mutex::default(),
            http,
        }
    }
}

fn held<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Live {
    /// Says what a window shows. With nothing, it is forgotten.
    pub(super) fn look(&self, who: &str, mut charts: Vec<LiveChart>, mut prices: Vec<String>, closely: bool) {
        charts.sort();
        charts.dedup();
        prices.sort();
        prices.dedup();
        if !closely {
            charts.truncate(MOST_CHARTS);
            prices.truncate(MOST_PRICES);
        }
        let mut looks = held(&self.looks);
        looks.retain(|_, l| l.until > Instant::now());
        let same = looks.get(who).map_or(charts.is_empty() && prices.is_empty(), |l| l.charts == charts && l.prices == prices);
        if charts.is_empty() && prices.is_empty() {
            looks.remove(who);
        } else {
            looks.insert(who.into(), Looked { charts, prices, closely, until: Instant::now() + LOOKS_FOR });
        }
        drop(looks);
        if !same {
            self.changed.send_modify(|n| *n += 1);
        }
    }

    /// Whether the stream has said every change of these candles since they were asked for.
    pub(super) fn follows(&self, symbol: &str, interval: u32, asked: Instant) -> bool {
        self.since(symbol, interval).is_some_and(|since| asked >= since)
    }

    /// Whether the stream says the changes of these candles now, though it may have begun after they were asked for.
    pub(super) fn since(&self, symbol: &str, interval: u32) -> Option<Instant> {
        let chart = LiveChart { symbol: symbol.into(), interval };
        self.sides.iter().find_map(|s| held(s).charts.get(&chart).copied())
    }

    /// What a price did since the alerts last looked, when it is followed.
    pub(super) fn moved(&self, symbol: &str) -> Option<Moved> {
        held(&self.moved).get(symbol).copied()
    }

    /// The alerts have looked: the highest and lowest begin anew.
    pub(super) fn looked_at(&self, symbol: &str) {
        if let Some(m) = held(&self.moved).get_mut(symbol) {
            (m.high, m.low) = (m.last, m.last);
        }
    }

    pub fn now(&self) -> LiveNow {
        let mut now = LiveNow::default();
        for side in &self.sides {
            let side = held(side);
            now.streams.push(side.stream.clone());
            now.charts.extend(side.charts.keys().cloned());
            now.prices.extend(side.prices.keys().cloned());
        }
        now.charts.sort();
        now.prices.sort();
        now
    }

    fn price(&self, symbol: &str, price: f64) {
        if !price.is_finite() || price <= 0.0 {
            return;
        }
        let mut moved = held(&self.moved);
        let m = moved.entry(symbol.into()).or_insert(Moved { last: price, high: price, low: price, since: crate::now_ms() });
        (m.last, m.high, m.low) = (price, m.high.max(price), m.low.min(price));
        drop(moved);
        held(&self.news).prices.insert(symbol.into(), price);
        self.something.notify_one();
        if held(&self.looks).values().any(|l| l.closely && l.prices.iter().any(|p| p == symbol)) {
            self.alerted.notify_one();
        }
    }

    fn candle(&self, symbol: &str, interval: u32, candle: Candle) {
        held(&self.news).candles.insert((symbol.into(), interval, candle.t), candle);
        self.something.notify_one();
    }
}

/// One of an exchange's candles, as its stream says it.
fn kraken_candle(d: &Value) -> Option<Candle> {
    let n = |k: &str| d[k].as_f64();
    let t = d["interval_begin"].as_str()?.parse::<jiff::Timestamp>().ok()?.as_millisecond();
    Some(Candle { t, o: n("open")?, h: n("high")?, l: n("low")?, c: n("close")?, v: n("volume")? })
}

/// Puts a candle among others by its time.
fn put(candles: &mut Vec<Candle>, new: Candle) {
    match candles.last() {
        Some(last) if last.t < new.t => candles.push(new),
        Some(last) if last.t == new.t => *candles.last_mut().expect("there is one") = new,
        _ => {
            if let Ok(at) = candles.binary_search_by_key(&new.t, |c| c.t) {
                candles[at] = new;
            }
        }
    }
}

impl Markets {
    /// A window's word on what it shows; the answer is how the streams stand.
    pub async fn look(&self, look: &Look) -> Result<LiveNow> {
        if look.window.trim().is_empty() || look.window.len() > 80 || look.window == "alerts" {
            return Err(Error::Invalid("A window gives itself a name.".into()));
        }
        // A name from a layout may be of a pair whose list was never asked for.
        for symbol in look.charts.iter().map(|c| &c.symbol).chain(&look.prices) {
            if self.entry(symbol).is_none() {
                self.ask_for_lists().await;
                break;
            }
        }
        self.live.look(&look.window, look.charts.clone(), look.prices.clone(), false);
        Ok(self.live.now())
    }

    /// Keeps the streams while something needs them, and tells what they say. Runs as long as Demido does.
    pub async fn keep_live(&self, events: &EventLog) {
        tokio::join!(self.keep_side(Exchange::Kraken, events), self.keep_side(Exchange::Coinbase, events), self.tell_news(events));
    }

    async fn tell_news(&self, events: &EventLog) {
        loop {
            self.live.something.notified().await;
            tokio::time::sleep(TOLD_EVERY).await;
            let news = std::mem::take(&mut *held(&self.live.news));
            if news.candles.is_empty() && news.prices.is_empty() {
                continue;
            }
            let candles: Vec<Value> = news.candles.into_iter().map(|((symbol, interval, _), candle)| json!({ "symbol": symbol, "interval": interval, "candle": candle })).collect();
            let prices: Vec<Value> = news.prices.into_iter().map(|(symbol, price)| json!({ "symbol": symbol, "price": price })).collect();
            events.tell("markets.live", None, json!({ "candles": candles, "prices": prices, "at": crate::now_ms() }));
        }
    }

    fn stands(&self, which: Exchange, state: &str, problem: Option<String>, events: &EventLog) {
        let mut side = held(&self.live.sides[which as usize]);
        let new = Stream { exchange: which.name().into(), state: state.into(), problem };
        if side.stream == new {
            return;
        }
        side.stream = new;
        drop(side);
        self.tell_standing(events);
    }

    fn tell_standing(&self, events: &EventLog) {
        events.tell("markets.streams", None, serde_json::to_value(self.live.now()).unwrap_or(Value::Null));
    }

    fn wanted(&self, which: Exchange) -> Wanted {
        let theirs = |symbol: &str| match (self.entry(symbol)?.source, which) {
            (Source::Pair { kraken: Some(name), .. }, Exchange::Kraken) => Some(name),
            (Source::Pair { kraken: None, coinbase: Some(name), .. }, Exchange::Coinbase) => Some(name),
            _ => None,
        };
        let mut wanted = Wanted::default();
        let mut looks = held(&self.live.looks);
        looks.retain(|_, l| l.until > Instant::now());
        for look in looks.values() {
            for c in &look.charts {
                if let Some(name) = theirs(&c.symbol) {
                    wanted.charts.insert((c.interval, name), c.symbol.clone());
                }
            }
            for p in &look.prices {
                if let Some(name) = theirs(p) {
                    if look.closely {
                        wanted.closely.insert(name.clone());
                    }
                    wanted.prices.insert(name, p.clone());
                }
            }
        }
        wanted
    }

    async fn keep_side(&self, which: Exchange, events: &EventLog) {
        let mut changed = self.live.changed.subscribe();
        let mut pause = FIRST_PAUSE;
        loop {
            while self.wanted(which).is_empty() {
                // The sender is the same struct's: it is there as long as this is.
                let _ = changed.changed().await;
            }
            self.stands(which, "connecting", None, events);
            let began = Instant::now();
            let went = self.follow(which, &mut changed, events).await;
            {
                let mut side = held(&self.live.sides[which as usize]);
                let mut moved = held(&self.live.moved);
                // What was followed is not any more: a high or a low may be missed from here on.
                for symbol in side.prices.keys().chain(side.charts.keys().map(|c| &c.symbol)) {
                    moved.remove(symbol);
                }
                side.charts.clear();
                side.prices.clear();
            }
            if began.elapsed() > Duration::from_secs(60) {
                pause = FIRST_PAUSE;
            }
            match went {
                Ok(()) => self.stands(which, "off", None, events),
                Err(e) => {
                    tracing::info!("{}'s stream: {e}", which.name());
                    self.stands(which, "down", Some(e.to_string()), events);
                    // Not all of Demido's at the same moment after an exchange was away.
                    tokio::time::sleep(pause + Duration::from_millis(crate::now_ms() as u64 % 500)).await;
                    pause = (pause * 2).min(LONGEST_PAUSE);
                }
            }
        }
    }

    async fn open_stream(&self, which: Exchange) -> Result<WebSocketStream<reqwest::Upgraded>> {
        let who = which.name();
        let at = match which {
            Exchange::Kraken => &self.feeds.kraken_stream,
            Exchange::Coinbase => &self.feeds.coinbase_stream,
        };
        let key = handshake::client::generate_key();
        let answer = self
            .live
            .http
            .get(at.replacen("ws", "http", 1))
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header("Sec-WebSocket-Key", &key)
            .send()
            .await
            .map_err(super::net(who))?;
        if answer.status() != reqwest::StatusCode::SWITCHING_PROTOCOLS {
            return Err(Error::Net(format!("{who} answered {} where its stream is.", answer.status())));
        }
        if answer.headers().get("sec-websocket-accept").and_then(|v| v.to_str().ok()) != Some(handshake::derive_accept_key(key.as_bytes()).as_str()) {
            return Err(Error::Net(format!("What answered for {who} is no stream.")));
        }
        Ok(WebSocketStream::from_raw_socket(answer.upgrade().await.map_err(super::net(who))?, Role::Client, None).await)
    }

    /// One connection, until nobody needs it (`Ok`) or it breaks.
    async fn follow(&self, which: Exchange, changed: &mut watch::Receiver<u64>, events: &EventLog) -> Result<()> {
        let who = which.name();
        let broke = |e: &dyn std::fmt::Display| Error::Net(crate::refused::logged(format!("The connection to {who} broke."), e));
        let mut ws = tokio::time::timeout(Duration::from_secs(20), self.open_stream(which)).await.map_err(|_| Error::Net(format!("{who} did not answer.")))??;
        self.stands(which, "on", None, events);
        let mut asked = Wanted::default();
        let mut requests = 0;
        let mut waiting: HashMap<i64, u32> = HashMap::new();
        let mut beat = tokio::time::interval(BEAT);
        beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let (mut heard, mut alone, mut look) = (Instant::now(), None::<Instant>, true);
        loop {
            if look {
                changed.mark_unchanged();
                let wanted = self.wanted(which);
                let say = match which {
                    Exchange::Kraken => to_kraken(&asked, &wanted, &mut requests, &mut waiting),
                    Exchange::Coinbase => to_coinbase(&asked, &wanted),
                };
                for m in say {
                    ws.send(Message::text(m.to_string())).await.map_err(|e| broke(&e))?;
                }
                if wanted != asked {
                    // What is not asked for any more is not followed any more.
                    let mut side = held(&self.live.sides[which as usize]);
                    side.charts.retain(|c, _| wanted.charts.iter().any(|(k, id)| k.0 == c.interval && *id == c.symbol));
                    side.prices.retain(|p, _| wanted.prices.values().any(|id| id == p));
                    held(&self.live.moved).retain(|p, _| asked.prices.values().all(|id| id != p) || wanted.prices.values().any(|id| id == p));
                    asked = wanted;
                }
                if !asked.is_empty() {
                    alone = None;
                } else if alone.get_or_insert_with(Instant::now).elapsed() >= LINGERS {
                    let _ = ws.close(None).await;
                    return Ok(());
                }
            }
            look = tokio::select! {
                came = ws.next() => {
                    heard = Instant::now();
                    match came {
                        None => return Err(broke(&"it was closed")),
                        Some(Err(e)) => return Err(broke(&e)),
                        Some(Ok(Message::Close(c))) => return Err(broke(&c.map_or_else(|| "it was closed".to_string(), |c| c.to_string()))),
                        Some(Ok(Message::Text(text))) => {
                            if let Ok(said) = serde_json::from_str::<Value>(&text) {
                                let new = match which {
                                    Exchange::Kraken => self.heard_kraken(&said, &asked, &mut waiting),
                                    Exchange::Coinbase => self.heard_coinbase(&said, &asked)?,
                                };
                                if new {
                                    self.tell_standing(events);
                                }
                            }
                        }
                        // The library answers a ping by itself.
                        Some(Ok(_)) => {}
                    }
                    false
                }
                _ = changed.changed() => true,
                _ = beat.tick() => {
                    if heard.elapsed() > SILENT {
                        return Err(broke(&"it said nothing for a minute"));
                    }
                    if which == Exchange::Kraken {
                        ws.send(Message::text(json!({ "method": "ping" }).to_string())).await.map_err(|e| broke(&e))?;
                    }
                    true
                }
            };
        }
    }

    /// Reads what Kraken said. `true`: something more is followed.
    fn heard_kraken(&self, said: &Value, asked: &Wanted, waiting: &mut HashMap<i64, u32>) -> bool {
        if said["method"] == "subscribe" {
            let interval = said["req_id"].as_i64().and_then(|id| waiting.get(&id)).copied().unwrap_or(0);
            let name = said["result"]["symbol"].as_str().or(said["symbol"].as_str()).unwrap_or_default();
            if said["success"] != true {
                tracing::info!("Kraken does not stream {name}: {}", said["error"].as_str().unwrap_or("no reason given"));
                return false;
            }
            let mut side = held(&self.live.sides[Exchange::Kraken as usize]);
            return if interval > 0 {
                let Some(symbol) = asked.charts.get(&(interval, name.to_string())) else { return false };
                side.charts.insert(LiveChart { symbol: symbol.clone(), interval }, Instant::now()).is_none()
            } else {
                let Some(symbol) = asked.prices.get(name) else { return false };
                side.prices.insert(symbol.clone(), Instant::now()).is_none()
            };
        }
        for d in said["data"].as_array().into_iter().flatten() {
            let name = d["symbol"].as_str().unwrap_or_default().to_string();
            match said["channel"].as_str() {
                Some("ohlc") => {
                    let interval = d["interval"].as_u64().unwrap_or(0) as u32;
                    if let (Some(symbol), Some(candle)) = (asked.charts.get(&(interval, name)), kraken_candle(d)) {
                        if let Some(kept) = held(&self.kept).get_mut(&(symbol.clone(), interval)) {
                            put(&mut kept.2, candle);
                        }
                        self.live.candle(symbol, interval, candle);
                    }
                }
                Some("ticker") => {
                    if let (Some(symbol), Some(price)) = (asked.prices.get(&name), d["last"].as_f64()) {
                        self.price_moved(symbol, price);
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// Reads what Coinbase said, making candles of its trades. `true`: something more is followed.
    fn heard_coinbase(&self, said: &Value, asked: &Wanted) -> Result<bool> {
        let product = said["product_id"].as_str().unwrap_or_default().to_string();
        let price = said["price"].as_str().and_then(|p| p.parse::<f64>().ok());
        match said["type"].as_str() {
            Some("error") => return Err(Error::Net(format!("Coinbase said: {} {}", said["message"].as_str().unwrap_or("an error"), said["reason"].as_str().unwrap_or_default()).trim().to_string())),
            Some("subscriptions") => {
                let mut side = held(&self.live.sides[Exchange::Coinbase as usize]);
                let before = side.charts.len() + side.prices.len();
                for ((interval, _), symbol) in &asked.charts {
                    side.charts.entry(LiveChart { symbol: symbol.clone(), interval: *interval }).or_insert_with(Instant::now);
                }
                for symbol in asked.prices.values() {
                    side.prices.entry(symbol.clone()).or_insert_with(Instant::now);
                }
                return Ok(side.charts.len() + side.prices.len() > before);
            }
            // The first is a trade from before: it is in the candles that were asked for.
            Some("last_match" | "ticker") => {
                if let (Some(symbol), Some(price)) = (asked.prices.get(&product), price) {
                    self.price_moved(symbol, price);
                }
            }
            Some("match") => {
                let Some(price) = price.filter(|p| p.is_finite()) else { return Ok(false) };
                let size = said["size"].as_str().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                let at = said["time"].as_str().and_then(|t| t.parse::<jiff::Timestamp>().ok()).map_or_else(crate::now_ms, |t| t.as_millisecond());
                for ((interval, _), symbol) in asked.charts.iter().filter(|(k, _)| k.1 == product) {
                    let t = bucket(at, *interval);
                    let mut all = held(&self.kept);
                    let Some(kept) = all.get_mut(&(symbol.clone(), *interval)) else { continue };
                    let candle = match kept.2.last() {
                        Some(last) if last.t == t => Candle { h: last.h.max(price), l: last.l.min(price), c: price, v: last.v + size, ..*last },
                        Some(last) if last.t > t => continue,
                        _ => Candle { t, o: price, h: price, l: price, c: price, v: size },
                    };
                    put(&mut kept.2, candle);
                    drop(all);
                    self.live.candle(symbol, *interval, candle);
                }
                if let Some(symbol) = asked.prices.get(&product) {
                    self.price_moved(symbol, price);
                }
            }
            _ => {}
        }
        Ok(false)
    }

    /// A price of its own: told, and put into the day's candle when that is not followed by itself.
    fn price_moved(&self, symbol: &str, price: f64) {
        self.live.price(symbol, price);
        if self.live.since(symbol, 1440).is_some() {
            return;
        }
        let today = bucket(crate::now_ms(), 1440);
        if let Some(kept) = held(&self.kept).get_mut(&(symbol.to_string(), 1440))
            && let Some(last) = kept.2.last().copied()
        {
            let day = if last.t == today { Candle { h: last.h.max(price), l: last.l.min(price), c: price, ..last } } else { Candle { t: today, o: price, h: price, l: price, c: price, v: 0.0 } };
            put(&mut kept.2, day);
        }
    }
}

/// What is said to Kraken for it to go from saying one thing to saying another.
fn to_kraken(asked: &Wanted, wanted: &Wanted, requests: &mut i64, waiting: &mut HashMap<i64, u32>) -> Vec<Value> {
    let mut out = Vec::new();
    let mut say = |method: &str, interval: u32, names: Vec<&String>| {
        for some in names.chunks(AT_ONCE) {
            *requests += 1;
            waiting.insert(*requests, interval);
            let mut params = json!({ "channel": if interval > 0 { "ohlc" } else { "ticker" }, "symbol": some });
            if interval > 0 {
                params["interval"] = json!(interval);
                params["snapshot"] = json!(false);
            }
            out.push(json!({ "method": method, "params": params, "req_id": *requests }));
        }
    };
    for (method, from, to) in [("unsubscribe", asked, wanted), ("subscribe", wanted, asked)] {
        let intervals: BTreeSet<u32> = from.charts.keys().map(|k| k.0).collect();
        for interval in intervals {
            say(method, interval, from.charts.keys().filter(|k| k.0 == interval && !to.charts.contains_key(*k)).map(|k| &k.1).collect());
        }
        say(method, 0, from.prices.keys().filter(|k| !to.prices.contains_key(*k)).collect());
    }
    out
}

/// The same for Coinbase.
fn to_coinbase(asked: &Wanted, wanted: &Wanted) -> Vec<Value> {
    let mut out = Vec::new();
    for (kind, from, to) in [("subscribe", wanted, asked), ("unsubscribe", asked, wanted)] {
        let ((every, some), (other_every, other_some)) = (from.channels(), to.channels());
        let all = |a: &BTreeSet<&String>, b: &BTreeSet<&String>| -> Vec<String> { a.union(b).map(|s| s.to_string()).collect() };
        let less = |a: Vec<String>, b: Vec<String>| -> Vec<String> { a.into_iter().filter(|x| !b.contains(x)).collect() };
        let names = |a: &BTreeSet<&String>| -> Vec<String> { a.iter().map(|s| s.to_string()).collect() };
        let channels: Vec<Value> =
            [("matches", less(names(&every), names(&other_every))), ("ticker_batch", less(names(&some), names(&other_some))), ("heartbeat", less(all(&every, &some), all(&other_every, &other_some)))]
                .into_iter()
                .filter(|(_, ids)| !ids.is_empty())
                .map(|(name, ids)| json!({ "name": name, "product_ids": ids }))
                .collect();
        if !channels.is_empty() {
            out.push(json!({ "type": kind, "channels": channels }));
        }
    }
    out
}

#[cfg(test)]
mod tests;
