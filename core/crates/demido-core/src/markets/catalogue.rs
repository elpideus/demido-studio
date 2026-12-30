//! What there are prices for (DECISIONS M34): the lists Kraken and Coinbase give anyone of the pairs traded there, the
//! currencies of the European Central Bank and of the other central banks through Frankfurter, and the ounces of gold,
//! silver, platinum and palladium among them. The lists are asked for when a person first searches or opens a symbol
//! that is not one of the few Demido knows by itself, kept in the database, and asked again after a week.
//!
//! A pair traded on both exchanges is there twice, as two markets with prices of their own: `BTC/EUR` is Kraken's (and
//! Coinbase's while Kraken does not answer, M7), `COINBASE:BTC/EUR` is Coinbase's alone. A pair of currencies is the
//! central banks' daily rate; the same pair traded on Kraken is `KRAKEN:EUR/USD`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::{CRYPTO, CURRENCIES, KRAKEN_INTERVALS, Markets, Symbol, TICKS, is_stock, net, stock};
use crate::{Error, Result};

/// How long the lists are kept before they are asked again.
const KEPT_FOR: i64 = 7 * 86_400_000;
/// A list that did not come is not asked again sooner.
const TRIED_AGAIN: Duration = Duration::from_secs(600);
/// A search gives at most this many unless more are asked for.
const MOST: usize = 60;

pub(super) const KRAKEN: &str = "Kraken";
pub(super) const COINBASE: &str = "Coinbase";
pub(super) const ECB: &str = "European Central Bank";
pub(super) const BANKS: &str = "Central banks";
pub(super) const TIINGO: &str = "US exchanges";

/// The currencies the European Central Bank publishes a rate for each working day.
const ECB_NOW: &[&str] = &[
    "EUR", "USD", "GBP", "JPY", "CHF", "AUD", "CAD", "NZD", "SEK", "NOK", "DKK", "PLN", "CZK", "HUF", "RON", "ISK", "TRY", "CNY", "HKD", "SGD", "KRW", "INR", "IDR", "MYR", "PHP", "THB", "ILS", "MXN",
    "BRL", "ZAR",
];
/// What people look for first, in that order: a search with many answers begins with these.
const KNOWN_BEST: &[&str] = &[
    "BTC", "ETH", "SOL", "XRP", "XAU", "EUR", "USD", "GBP", "ADA", "DOGE", "BNB", "LTC", "LINK", "DOT", "AVAX", "TRX", "SUI", "XLM", "BCH", "UNI", "AAVE", "XMR", "ZEC", "XAG", "CHF", "JPY", "USDT",
    "USDC", "XPT", "XPD", "CAD", "AUD", "SEK", "NOK", "DKK", "PLN", "CNY", "INR", "TRY", "AAPLx", "NVDAx", "TSLAx", "MSFTx", "GOOGLx", "AMZNx", "METAx", "SPYx", "QQQx", "GLDx",
];
const QUOTES_BEST: &[&str] = &["EUR", "USD", "GBP", "CHF", "USDC", "USDT", "JPY", "CAD", "AUD", "BTC", "ETH"];
/// The names of the shares behind the tokens Kraken lists; its list has only their letters.
const SHARES: &[(&str, &str)] = &[
    ("AAPL", "Apple"),
    ("ABBV", "AbbVie"),
    ("ABT", "Abbott"),
    ("ACN", "Accenture"),
    ("ADBE", "Adobe"),
    ("AMAT", "Applied Materials"),
    ("AMD", "AMD"),
    ("AMZN", "Amazon"),
    ("ANET", "Arista"),
    ("APP", "AppLovin"),
    ("ARM", "Arm"),
    ("ASML", "ASML"),
    ("AVGO", "Broadcom"),
    ("AZN", "AstraZeneca"),
    ("BAC", "Bank of America"),
    ("BRK.B", "Berkshire Hathaway B"),
    ("CMCSA", "Comcast"),
    ("COIN", "Coinbase, the company"),
    ("CRCL", "Circle"),
    ("CRM", "Salesforce"),
    ("CRWD", "CrowdStrike"),
    ("CSCO", "Cisco"),
    ("CVX", "Chevron"),
    ("DAX", "DAX 40 fund"),
    ("DELL", "Dell"),
    ("DHR", "Danaher"),
    ("EWG", "Germany fund"),
    ("EWQ", "France fund"),
    ("EWU", "United Kingdom fund"),
    ("FEZ", "Euro Stoxx 50 fund"),
    ("GDX", "Gold miners fund"),
    ("GLD", "Gold fund"),
    ("GME", "GameStop"),
    ("GOOGL", "Alphabet (Google)"),
    ("GS", "Goldman Sachs"),
    ("HD", "Home Depot"),
    ("HON", "Honeywell"),
    ("HOOD", "Robinhood"),
    ("IBM", "IBM"),
    ("IEMG", "Emerging markets fund"),
    ("IJR", "Small companies fund"),
    ("INTC", "Intel"),
    ("IWM", "Russell 2000 fund"),
    ("JNJ", "Johnson & Johnson"),
    ("JPM", "JPMorgan Chase"),
    ("KO", "Coca-Cola"),
    ("LIN", "Linde"),
    ("LLY", "Eli Lilly"),
    ("MA", "Mastercard"),
    ("MCD", "McDonald's"),
    ("MDT", "Medtronic"),
    ("META", "Meta (Facebook)"),
    ("MRK", "Merck"),
    ("MRNA", "Moderna"),
    ("MRVL", "Marvell"),
    ("MSFT", "Microsoft"),
    ("MSTR", "Strategy (MicroStrategy)"),
    ("MU", "Micron"),
    ("NET", "Cloudflare"),
    ("NFLX", "Netflix"),
    ("NVDA", "NVIDIA"),
    ("NVO", "Novo Nordisk"),
    ("ORCL", "Oracle"),
    ("PANW", "Palo Alto Networks"),
    ("PEP", "PepsiCo"),
    ("PFE", "Pfizer"),
    ("PG", "Procter & Gamble"),
    ("PLTR", "Palantir"),
    ("PM", "Philip Morris"),
    ("PYPL", "PayPal"),
    ("QQQ", "Nasdaq 100 fund"),
    ("RBLX", "Roblox"),
    ("SLV", "Silver fund"),
    ("SMCI", "Super Micro"),
    ("SMH", "Chip makers fund"),
    ("SPY", "S&P 500 fund"),
    ("TMUS", "T-Mobile US"),
    ("TQQQ", "Nasdaq 100 fund, three times"),
    ("TSLA", "Tesla"),
    ("TSM", "TSMC"),
    ("UBER", "Uber"),
    ("UNH", "UnitedHealth"),
    ("V", "Visa"),
    ("VGK", "Europe fund"),
    ("VOO", "S&P 500 fund, Vanguard"),
    ("VT", "World fund"),
    ("VTI", "US total market fund"),
    ("WBD", "Warner Bros. Discovery"),
    ("WMT", "Walmart"),
    ("XLE", "Energy companies fund"),
    ("XOM", "ExxonMobil"),
];

/// Where a symbol's prices come from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// A pair traded on an exchange, with its name there. With both, Kraken is asked first, and Coinbase when it does
    /// not answer. `token`: Kraken's token of a share.
    Pair { kraken: Option<String>, coinbase: Option<String>, token: bool },
    /// Daily rates: the European Central Bank's, or what the central banks that publish one say on average.
    Rates { base: String, quote: String, ecb: bool },
    /// Tiingo, with the person's token.
    Stock,
}

/// A symbol with its source, and the steps its price moves in on Kraken and on Coinbase.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub symbol: Symbol,
    pub source: Source,
    pub ticks: (Option<f64>, Option<f64>),
}

/// The lists as one, and where each symbol is in it.
#[derive(Default)]
pub struct Catalogue {
    all: Vec<Entry>,
    places: HashMap<String, usize>,
}

/// What a search found.
#[derive(Clone, Debug, Default, Serialize, ToSchema)]
pub struct Found {
    pub symbols: Vec<Symbol>,
    /// How many there are, those not given included.
    pub total: usize,
    /// The kinds and the exchanges there are to search in.
    pub kinds: Vec<String>,
    pub exchanges: Vec<String>,
    /// Why something may be missing, in words: a list that did not come, Tiingo's limit.
    pub problem: Option<String>,
}

/// What to search for.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Wanted {
    pub words: String,
    pub kind: Option<String>,
    pub exchange: Option<String>,
    pub limit: Option<usize>,
}

/// A pair of an exchange's list: its name there, its step.
type Pair = (String, f64);

/// The share a token on Kraken is of: `AAPL` for `AAPLx`.
fn share(code: &str) -> Option<&str> {
    code.strip_suffix('x').filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_uppercase() || c == '.' || c.is_ascii_digit()))
}

fn coin(code: &str, names: &HashMap<String, String>) -> String {
    if let Some(share) = share(code) {
        return match SHARES.iter().find(|s| s.0 == share) {
            Some((_, name)) => (*name).into(),
            None => share.into(),
        };
    }
    names.get(code).cloned().unwrap_or_else(|| code.to_string())
}

/// A quote currency in words: "in euros".
fn quoted(code: &str) -> String {
    match code {
        "EUR" => "euros",
        "USD" => "dollars",
        "GBP" => "pounds",
        "CHF" => "Swiss francs",
        "JPY" => "yen",
        "CAD" => "Canadian dollars",
        "AUD" => "Australian dollars",
        "BTC" => "bitcoin",
        "ETH" => "ether",
        other => other,
    }
    .to_string()
}

fn pair(id: String, name: String, exchange: &str, from: &str, source: Source, ticks: (Option<f64>, Option<f64>)) -> Entry {
    let kind = if matches!(source, Source::Pair { token: true, .. }) { "token" } else { "crypto" };
    Entry { symbol: Symbol { id, name, kind: kind.into(), exchange: exchange.into(), from: from.into(), intervals: KRAKEN_INTERVALS.to_vec() }, source, ticks }
}

fn rates(base: &str, quote: &str, name: String, ecb: bool, kind: &str) -> Entry {
    let from = if ecb { "the European Central Bank's daily reference rates, through Frankfurter" } else { "the central banks' daily rates on average, through Frankfurter" };
    Entry {
        symbol: Symbol { id: format!("{base}/{quote}"), name, kind: kind.into(), exchange: if ecb { ECB } else { BANKS }.into(), from: from.into(), intervals: vec![1440] },
        source: Source::Rates { base: base.into(), quote: quote.into(), ecb },
        ticks: (None, None),
    }
}

/// What Demido knows with no list: it works, and is there, before any was asked for.
pub(super) fn own() -> Vec<Entry> {
    let mut out: Vec<Entry> = CRYPTO
        .iter()
        .map(|(id, name, coinbase)| {
            let ticks = TICKS.iter().find(|t| t.0 == *id).map_or((None, None), |t| (Some(t.1), Some(t.2)));
            let source = Source::Pair { kraken: Some((*id).into()), coinbase: Some((*coinbase).into()), token: false };
            pair((*id).into(), (*name).into(), KRAKEN, "Kraken (Coinbase when Kraken does not answer)", source, ticks)
        })
        .collect();
    out.extend(CURRENCIES.iter().map(|(id, name)| {
        let (base, quote) = id.split_once('/').expect("a pair is two codes");
        rates(base, quote, (*name).into(), true, "currency")
    }));
    out
}

impl Catalogue {
    /// The three lists as one, Demido's own first. A list that never came is empty.
    fn of(kraken: &Value, coinbase: &Value, banks: &Value) -> Self {
        let pairs = |v: &Value| -> Vec<Pair> { v["pairs"].as_array().into_iter().flatten().filter_map(|p| Some((p[0].as_str()?.to_string(), p[1].as_f64()?))).collect() };
        let mut names: HashMap<String, String> =
            banks["currencies"].as_array().into_iter().flatten().filter(|c| c[2] == "crypto").filter_map(|c| Some((c[0].as_str()?.to_string(), c[1].as_str()?.to_string()))).collect();
        names.extend(coinbase["names"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))));
        let theirs: HashMap<String, Pair> = pairs(coinbase).into_iter().map(|p| (p.0.replacen('-', "/", 1), p)).collect();
        let money: Vec<(&str, &str, &str)> = banks["currencies"].as_array().into_iter().flatten().filter_map(|c| Some((c[0].as_str()?, c[1].as_str()?, c[2].as_str()?))).collect();
        let is_money = |code: &str| ECB_NOW.contains(&code) || money.iter().any(|m| m.0 == code && m.2 != "crypto");
        let mut out = Self::default();
        for e in own() {
            out.put(e);
        }
        for (id, tick) in pairs(kraken) {
            let Some((base, quote)) = id.split_once('/') else { continue };
            let token = share(base).is_some();
            let name = format!("{} in {}{}", coin(base, &names), quoted(quote), if token { ", a token of the share" } else { "" });
            if is_money(base) && is_money(quote) {
                out.put(pair(format!("KRAKEN:{id}"), format!("{name}, traded on Kraken"), KRAKEN, KRAKEN, Source::Pair { kraken: Some(id.clone()), coinbase: None, token }, (Some(tick), None)));
                let at = out.all.len() - 1;
                out.all[at].symbol.kind = "currency".into();
                continue;
            }
            let theirs = theirs.get(&id);
            let from = if theirs.is_some() { "Kraken (Coinbase when Kraken does not answer)" } else { KRAKEN };
            let source = Source::Pair { kraken: Some(id.clone()), coinbase: theirs.map(|p| p.0.clone()), token };
            out.put(pair(id, name, KRAKEN, from, source, (Some(tick), theirs.map(|p| p.1))));
        }
        let mut coinbases: Vec<(&String, &Pair)> = theirs.iter().collect();
        coinbases.sort_by_key(|p| p.0);
        for (id, (product, tick)) in coinbases {
            let Some((base, quote)) = id.split_once('/') else { continue };
            let known = out.places.contains_key(id.as_str()) || is_money(base) && is_money(quote);
            let name = format!("{} in {}", coin(base, &names), quoted(quote));
            let id = if known { format!("COINBASE:{id}") } else { id.clone() };
            out.put(pair(id, name, COINBASE, COINBASE, Source::Pair { kraken: None, coinbase: Some(product.clone()), token: false }, (None, Some(*tick))));
        }
        // Every currency against every other: a daily rate is asked for as the pair it is.
        for (base, name, kind) in money.iter().filter(|m| m.2 != "crypto") {
            for (quote, theirs, _) in money.iter().filter(|m| m.2 == "currency" && m.0 != *base) {
                let ecb = ECB_NOW.contains(base) && ECB_NOW.contains(quote);
                // Two that nobody asks a bank about would be thousands of rows; one of them is always a big one.
                if !ecb && !["EUR", "USD", "GBP", "CHF"].contains(quote) && !["EUR", "USD"].contains(base) {
                    continue;
                }
                let kind = if *kind == "metal" { "metal" } else { "currency" };
                let name = if kind == "metal" { format!("{name} in {}", quoted(quote)) } else { format!("{name} in {theirs}") };
                out.put(rates(base, quote, name, ecb, kind));
            }
        }
        out
    }

    /// Adds a symbol, unless one of its name is there: Demido's own names stay, and learn the rest from the list.
    fn put(&mut self, e: Entry) {
        match self.places.get(&e.symbol.id) {
            Some(at) => {
                let mine = &mut self.all[*at];
                mine.source = e.source;
                mine.ticks = (e.ticks.0.or(mine.ticks.0), e.ticks.1.or(mine.ticks.1));
            }
            None => {
                self.places.insert(e.symbol.id.clone(), self.all.len());
                self.all.push(e);
            }
        }
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.places.get(id).map(|at| &self.all[*at])
    }

    /// The symbols that have all the words, the best known first.
    fn search(&self, wanted: &Wanted) -> (Vec<Symbol>, usize) {
        let words: Vec<String> = wanted.words.to_lowercase().split_whitespace().map(String::from).collect();
        let bare = |s: &str| s.to_lowercase().replace(['/', '-', ' '], "");
        let whole = bare(&wanted.words);
        let mut found: Vec<([usize; 4], &Entry)> = self
            .all
            .iter()
            .filter(|e| wanted.kind.as_ref().is_none_or(|k| *k == e.symbol.kind) && wanted.exchange.as_ref().is_none_or(|x| *x == e.symbol.exchange))
            .filter_map(|e| {
                let s = &e.symbol;
                let id = s.id.to_lowercase();
                let pair = id.rsplit(':').next().unwrap_or(&id).to_string();
                let (base, quote) = pair.split_once('/').unwrap_or((&pair, ""));
                let name = s.name.to_lowercase();
                let closest = if whole.is_empty() {
                    3
                } else if bare(&pair) == whole || bare(&id) == whole {
                    0
                } else if base == whole || base.strip_suffix('x') == Some(&whole) {
                    1
                } else if bare(&pair).starts_with(&whole)
                    || name.starts_with(&whole)
                    || words.iter().all(|w| name.split(|c: char| !c.is_alphanumeric()).any(|n| n.starts_with(w.as_str())) || base == w || quote == w)
                {
                    2
                } else {
                    let text = format!("{id} {name} {} {}", s.exchange.to_lowercase(), s.kind);
                    if !words.iter().all(|w| text.contains(w.as_str())) {
                        return None;
                    }
                    4
                };
                let place = |list: &[&str], code: &str| list.iter().position(|c| c.eq_ignore_ascii_case(code)).unwrap_or(list.len());
                Some(([closest, place(KNOWN_BEST, base), place(QUOTES_BEST, quote), s.id.contains(':') as usize], e))
            })
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.symbol.id.cmp(&b.1.symbol.id)));
        let total = found.len();
        (found.into_iter().take(wanted.limit.unwrap_or(MOST).min(500)).map(|(_, e)| e.symbol.clone()).collect(), total)
    }

    fn kinds_and_exchanges(&self) -> (Vec<String>, Vec<String>) {
        let has = |f: &dyn Fn(&Symbol) -> bool| self.all.iter().any(|e| f(&e.symbol));
        let kinds = ["crypto", "currency", "metal", "token"].iter().filter(|k| has(&|s| s.kind == **k)).map(|k| k.to_string()).collect();
        let exchanges = [KRAKEN, COINBASE, ECB, BANKS].iter().filter(|x| has(&|s| s.exchange == **x)).map(|x| x.to_string()).collect();
        (kinds, exchanges)
    }
}

/// Kraken's pairs and its tokens of shares, as they are kept.
fn krakens(pairs: &Value, tokens: &Value) -> Value {
    let rows = |v: &Value, tokens: bool| -> Vec<Value> {
        v["result"]
            .as_object()
            .into_iter()
            .flatten()
            // One that only lets orders be taken back is being closed. The "SPV" tokens are for companies.
            .filter(|(_, p)| p["status"] != "cancel_only" && !(tokens && !p["base"].as_str().is_some_and(|b| b.ends_with('x'))))
            .filter_map(|(id, p)| Some(json!([id, p["tick_size"].as_str()?.parse::<f64>().ok()?])))
            .collect()
    };
    json!({ "pairs": rows(pairs, false).into_iter().chain(rows(tokens, true)).collect::<Vec<_>>() })
}

/// Coinbase's products that are traded, and the names of their coins, as they are kept.
fn coinbases(products: &Value, currencies: &Value) -> Value {
    let pairs: Vec<Value> = products
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["status"] == "online" && p["trading_disabled"] != true)
        .filter_map(|p| Some(json!([p["id"].as_str()?, p["quote_increment"].as_str()?.parse::<f64>().ok()?])))
        .collect();
    let names: serde_json::Map<String, Value> = currencies.as_array().into_iter().flatten().filter_map(|c| Some((c["id"].as_str()?.to_string(), json!(c["name"].as_str()?.trim())))).collect();
    json!({ "pairs": pairs, "names": names })
}

/// The currencies and metals with a rate still published, as they are kept.
fn banks(said: &Value) -> Value {
    let newest = said.as_array().into_iter().flatten().filter_map(|c| c["end_date"].as_str()).max().unwrap_or_default().to_string();
    // Published in the last month or so: months are compared as text.
    let month = newest.get(..7).unwrap_or_default();
    let before =
        month.split_once('-').and_then(|(y, m)| Some((y.parse::<i32>().ok()?, m.parse::<u32>().ok()?))).map(|(y, m)| if m == 1 { format!("{}-12", y - 1) } else { format!("{y}-{:02}", m - 1) });
    let still = |c: &Value| c["end_date"].as_str().is_none_or(|d| d.starts_with(month) || before.as_ref().is_some_and(|b| d.starts_with(b.as_str())));
    let rows: Vec<Value> =
        said.as_array().into_iter().flatten().filter(|c| still(c)).filter_map(|c| Some(json!([c["iso_code"].as_str()?, c["name"].as_str()?, c["type"].as_str().unwrap_or("currency")]))).collect();
    json!({ "currencies": rows })
}

impl Markets {
    /// The lists as they are kept, read once; with none kept, Demido's own symbols.
    pub fn catalogue(&self) -> Arc<Catalogue> {
        let mut held = self.lists.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = held.as_ref() {
            return c.clone();
        }
        let kept = |source: &str| {
            self.db
                .with(|c| c.query_row("SELECT body FROM market_lists WHERE source = ?1", [source], |r| r.get::<_, String>(0)))
                .ok()
                .and_then(|b| serde_json::from_str(&b).ok())
                .unwrap_or(Value::Null)
        };
        let made = Arc::new(Catalogue::of(&kept("kraken"), &kept("coinbase"), &kept("frankfurter")));
        *held = Some(made.clone());
        made
    }

    /// The symbol of this name, when Demido knows where its prices are. A stock's is taken at its word: Tiingo says
    /// whether there is one.
    pub fn entry(&self, id: &str) -> Option<Entry> {
        let id = id.trim();
        if let Some(e) = self.catalogue().get(id) {
            return Some(e.clone());
        }
        is_stock(id).then(|| {
            let found = self.found.lock().unwrap_or_else(|e| e.into_inner());
            let name = found.values().flat_map(|f| f.1.iter()).find(|s| s.id.eq_ignore_ascii_case(id)).map(|s| s.name.clone()).unwrap_or_default();
            Entry { symbol: stock(id, &name), source: Source::Stock, ticks: (None, None) }
        })
    }

    /// The same, asking for the lists when the name is a pair Demido has not heard of.
    pub async fn entry_or_ask(&self, id: &str) -> Result<Entry> {
        if let Some(e) = self.entry(id) {
            return Ok(e);
        }
        if id.contains('/') && id.len() <= 40 {
            self.ask_for_lists().await;
            if let Some(e) = self.entry(id) {
                return Ok(e);
            }
        }
        Err(Error::NotFound(format!("Demido has no prices for \"{}\".", id.trim())))
    }

    /// Asks for the lists that were never asked for or are older than a week, one at a time. What does not come is said
    /// in words, and what is kept stays.
    pub async fn ask_for_lists(&self) -> Option<String> {
        let _turn = self.asking_lists.lock().await;
        let age = |source: &str| self.db.with(|c| c.query_row("SELECT asked_at FROM market_lists WHERE source = ?1", [source], |r| r.get::<_, i64>(0))).ok();
        let old = |source: &str| age(source).is_none_or(|at| crate::now_ms() - at > KEPT_FOR);
        let mut missing = Vec::new();
        let mut came = false;
        for source in ["kraken", "coinbase", "frankfurter"].into_iter().filter(|s| old(s)) {
            let tried = self.lists_tried.lock().unwrap_or_else(|e| e.into_inner()).get(source).cloned();
            let known = age(source).is_some();
            let got = match tried {
                Some((at, why)) if Instant::now().duration_since(at) < TRIED_AGAIN => Err(why),
                _ => self.list_of(source).await.map_err(|e| e.to_string()),
            };
            match got {
                Ok(body) => {
                    came = true;
                    self.lists_tried.lock().unwrap_or_else(|e| e.into_inner()).remove(source);
                    let kept = self.db.with(|c| {
                        c.execute(
                            "INSERT INTO market_lists (source, body, asked_at) VALUES (?1, ?2, ?3) ON CONFLICT (source) DO UPDATE SET body = ?2, asked_at = ?3",
                            rusqlite::params![source, body.to_string(), crate::now_ms()],
                        )
                    });
                    if let Err(e) = kept {
                        tracing::warn!("The list of {source}'s symbols could not be kept: {e}");
                    }
                }
                Err(why) => {
                    self.lists_tried.lock().unwrap_or_else(|e| e.into_inner()).entry(source).or_insert((Instant::now(), why.clone()));
                    // An old list is as good as a new one for a while.
                    if !known {
                        missing.push(why);
                    }
                }
            }
        }
        if came {
            *self.lists.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        (!missing.is_empty()).then(|| format!("Not every symbol is here: {}", missing.join(" ")))
    }

    async fn list_of(&self, source: &str) -> Result<Value> {
        let get = |who: &'static str, at: String| async move {
            let answer = self.http.get(at).send().await.map_err(net(who))?;
            let status = answer.status();
            if !status.is_success() {
                return Err(Error::Net(format!("{who} answered {status}.")));
            }
            answer.json::<Value>().await.map_err(net(who))
        };
        let body = match source {
            "kraken" => {
                let at = format!("{}/0/public/AssetPairs?assetVersion=1", self.feeds.kraken);
                let (pairs, tokens) = (get(KRAKEN, at.clone()).await?, get(KRAKEN, format!("{at}&aclass_base=tokenized_asset")).await.unwrap_or(Value::Null));
                krakens(&pairs, &tokens)
            }
            "coinbase" => {
                let at = &self.feeds.coinbase;
                coinbases(&get(COINBASE, format!("{at}/products")).await?, &get(COINBASE, format!("{at}/currencies")).await.unwrap_or(Value::Null))
            }
            _ => banks(&get("Frankfurter", format!("{}/v2/currencies", self.feeds.frankfurter)).await?),
        };
        if [&body["pairs"], &body["currencies"]].iter().all(|l| l.as_array().is_none_or(|l| l.is_empty())) {
            return Err(Error::Net(format!("{source} gave an empty list.")));
        }
        Ok(body)
    }

    /// Symbols by their name, letters, kind and exchange: the lists', and stocks and ETFs from Tiingo's search when the
    /// person gave a token (M22). A search of Tiingo is kept a day.
    pub async fn search(&self, wanted: &Wanted) -> Result<Found> {
        let problem = self.ask_for_lists().await;
        let catalogue = self.catalogue();
        let (symbols, total) = catalogue.search(wanted);
        let (kinds, exchanges) = catalogue.kinds_and_exchanges();
        let mut found = Found { symbols, total, kinds, exchanges, problem };
        let with_stocks = self.vault.as_ref().and_then(|v| v.facts(super::TIINGO_KEY)).is_some();
        if !with_stocks {
            return Ok(found);
        }
        found.kinds.push("stock".into());
        found.exchanges.push(TIINGO.into());
        let asked = wanted.kind.as_ref().is_none_or(|k| k == "stock") && wanted.exchange.as_ref().is_none_or(|x| x == TIINGO);
        if asked && wanted.words.trim().chars().count() >= 2 {
            match self.stocks_named(wanted.words.trim()).await {
                Ok(stocks) => {
                    found.total += stocks.len();
                    // A ticker typed whole comes first; the rest after what the lists have.
                    let (exact, rest): (Vec<Symbol>, Vec<Symbol>) = stocks.into_iter().partition(|s| s.id.eq_ignore_ascii_case(wanted.words.trim()));
                    found.symbols.splice(0..0, exact);
                    found.symbols.extend(rest);
                }
                // The lists' own answer is not lost with Tiingo's.
                Err(e) => found.problem = Some([found.problem.take(), Some(e.to_string())].into_iter().flatten().collect::<Vec<_>>().join(" ")),
            }
        }
        Ok(found)
    }

    /// The symbols of these names, for a window that keeps only their names. One that is not known is left out.
    pub async fn symbols_named(&self, ids: &[&str]) -> Vec<Symbol> {
        if ids.iter().any(|id| id.contains('/') && self.entry(id).is_none()) {
            self.ask_for_lists().await;
        }
        ids.iter().filter_map(|id| self.entry(id)).map(|e| e.symbol).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lists() -> Catalogue {
        let kraken = krakens(
            &json!({ "result": {
                "BTC/EUR": { "base": "BTC", "tick_size": "0.1", "status": "online" },
                "PEPE/EUR": { "base": "PEPE", "tick_size": "0.000000001", "status": "online" },
                "OLD/EUR": { "base": "OLD", "tick_size": "0.1", "status": "cancel_only" },
                "EUR/USD": { "base": "EUR", "tick_size": "0.00001", "status": "online" }
            } }),
            &json!({ "result": {
                "AAPLx/USD": { "base": "AAPLx", "tick_size": "0.01", "status": "online" },
                "AAPLSPV/USD": { "base": "AAPLSPV", "tick_size": "0.01", "status": "online" }
            } }),
        );
        let coinbase = coinbases(
            &json!([
                { "id": "BTC-EUR", "quote_increment": "0.01", "status": "online", "trading_disabled": false },
                { "id": "CGLD-USD", "quote_increment": "0.0001", "status": "online", "trading_disabled": false },
                { "id": "GONE-USD", "quote_increment": "0.01", "status": "delisted", "trading_disabled": true }
            ]),
            &json!([{ "id": "PEPE", "name": "Pepe" }, { "id": "CGLD", "name": "Celo" }]),
        );
        let banks = banks(&json!([
            { "iso_code": "EUR", "name": "Euro", "type": "currency", "end_date": "2026-12-29" },
            { "iso_code": "USD", "name": "US Dollar", "type": "currency", "end_date": "2026-12-29" },
            { "iso_code": "TRY", "name": "Turkish Lira", "type": "currency", "end_date": "2026-12-28" },
            { "iso_code": "UAH", "name": "Ukrainian Hryvnia", "type": "currency", "end_date": "2026-11-30" },
            { "iso_code": "DEM", "name": "Deutsche Mark", "type": "currency", "end_date": "2001-12-31" },
            { "iso_code": "XAU", "name": "Gold (Troy Ounce)", "type": "metal", "end_date": "2026-12-29" },
            { "iso_code": "BTC", "name": "Bitcoin", "type": "crypto", "end_date": "2026-12-28" }
        ]));
        Catalogue::of(&kraken, &coinbase, &banks)
    }

    fn ids(c: &Catalogue, words: &str, kind: Option<&str>, exchange: Option<&str>) -> Vec<String> {
        c.search(&Wanted { words: words.into(), kind: kind.map(Into::into), exchange: exchange.map(Into::into), limit: None }).0.into_iter().map(|s| s.id).collect()
    }

    #[test]
    fn the_lists_are_one_each_market_under_a_name_of_its_own() {
        let c = lists();
        let btc = c.get("BTC/EUR").unwrap();
        assert_eq!((btc.symbol.name.as_str(), btc.symbol.exchange.as_str(), btc.ticks), ("Bitcoin in euros", KRAKEN, (Some(0.1), Some(0.01))));
        assert_eq!(btc.source, Source::Pair { kraken: Some("BTC/EUR".into()), coinbase: Some("BTC-EUR".into()), token: false });
        // Coinbase's own market of a pair Kraken has too.
        assert_eq!(c.get("COINBASE:BTC/EUR").unwrap().source, Source::Pair { kraken: None, coinbase: Some("BTC-EUR".into()), token: false });
        assert_eq!(c.get("CGLD/USD").unwrap().symbol.name, "Celo in dollars");
        // The bank's rate and the traded one are two things.
        assert_eq!(c.get("EUR/USD").unwrap().symbol.exchange, ECB);
        let traded = &c.get("KRAKEN:EUR/USD").unwrap().symbol;
        assert_eq!((traded.kind.as_str(), traded.intervals.len()), ("currency", 8));
        // Not every bank's currency is the ECB's.
        assert_eq!(c.get("EUR/UAH").unwrap().symbol.exchange, BANKS);
        assert_eq!((c.get("XAU/EUR").unwrap().symbol.kind.as_str(), c.get("XAU/EUR").unwrap().symbol.name.as_str()), ("metal", "Gold (Troy Ounce) in euros"));
        assert_eq!((c.get("AAPLx/USD").unwrap().symbol.kind.as_str(), c.get("AAPLx/USD").unwrap().symbol.name.as_str()), ("token", "Apple in dollars, a token of the share"));
        for gone in ["OLD/EUR", "GONE/USD", "AAPLSPV/USD", "EUR/DEM", "BTC/USDT"] {
            assert!(c.get(gone).is_none(), "{gone}");
        }
    }

    #[test]
    fn a_search_reads_names_letters_kinds_and_exchanges_and_puts_the_best_known_first() {
        let c = lists();
        assert_eq!(ids(&c, "btceur", None, None)[..2], ["BTC/EUR", "COINBASE:BTC/EUR"]);
        assert_eq!(ids(&c, "bitcoin", None, None)[0], "BTC/EUR");
        assert_eq!(ids(&c, "bitcoin dollars", None, None), ["BTC/USD"]);
        assert_eq!(ids(&c, "apple", None, None), ["AAPLx/USD"]);
        assert_eq!(ids(&c, "aapl", None, None), ["AAPLx/USD"]);
        assert_eq!(ids(&c, "gold", None, None)[0], "XAU/EUR");
        assert_eq!(ids(&c, "", Some("token"), None), ["AAPLx/USD"]);
        assert!(ids(&c, "", None, Some(COINBASE)).contains(&"CGLD/USD".to_string()));
        assert_eq!(ids(&c, "turkish", None, Some(ECB))[0], "EUR/TRY");
        assert!(ids(&c, "zzz", None, None).is_empty());
    }
}
