//! When a schedule runs (DECISIONS J1, J9), and reading that from the person's sentence.
//!
//! The rule is kept in code and read by code, not by a model: "every morning at 7" is a fact about time that
//! must come out the same every time, and a small model's reading of it can be taken in by the rest of the
//! sentence. What the code does not understand it says so, and the window lets the person set it by hand.
//! Times are this computer's own, in its time zone: "at 7" is 7 o'clock here, summer time or not.

use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::news::Source;

/// Not more often than this (J9): a schedule that runs more often than every 15 minutes is a program, not a
/// schedule, and it would ask the sites it reads too often.
pub const LEAST_MINUTES: u32 = 15;
/// A monitor that was not told how often: often enough for a price, rarely enough for the shop.
pub const MONITOR_MINUTES: u32 = 6 * 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum When {
    /// Every so many minutes, from the last run: at least 15.
    Every { minutes: u32 },
    /// Every day, at a time of day: `07:00`.
    Daily { at: String },
    /// On some days of the week, at a time of day. 1 is Monday, 7 Sunday.
    Weekly { days: Vec<u8>, at: String },
    /// Several times a day, on some days of the week, or on all of them when none is named.
    Times {
        at: Vec<String>,
        #[serde(default)]
        days: Vec<u8>,
    },
    /// Once a month, at a time of day.
    Monthly { on: MonthDay, at: String },
    /// Once, at a moment (milliseconds since 1970).
    Once { at_ms: i64 },
}

/// The day of a month.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MonthDay {
    /// By its number, 1 to 31. In a month that is shorter, its last day: a run is never left out for February.
    Day { day: u8 },
    /// The month's last day.
    Last,
    /// "The first Monday": the 1st to the 4th of a day of the week (1 is Monday), or -1 for the last one.
    Weekday { nth: i8, weekday: u8 },
}

impl MonthDay {
    /// This day in the month a date is in.
    fn in_month(self, date: Date) -> Option<Date> {
        match self {
            Self::Day { day } => date.with().day((day as i8).min(date.days_in_month())).build().ok(),
            Self::Last => Some(date.last_of_month()),
            Self::Weekday { nth, weekday } => date.nth_weekday_of_month(nth, Weekday::from_monday_one_offset(weekday as i8).ok()?).ok(),
        }
    }

    /// "The 1st", "the last day", "the first Monday".
    fn said(self) -> String {
        match self {
            Self::Day { day } => {
                let ending = match day {
                    11..=13 => "th",
                    d if d % 10 == 1 => "st",
                    d if d % 10 == 2 => "nd",
                    d if d % 10 == 3 => "rd",
                    _ => "th",
                };
                format!("the {day}{ending}")
            }
            Self::Last => "the last day".into(),
            Self::Weekday { nth, weekday } => {
                let nth = match nth {
                    1 => "first",
                    2 => "second",
                    3 => "third",
                    4 => "fourth",
                    _ => "last",
                };
                format!("the {nth} {}", DAYS.get(usize::from(weekday.saturating_sub(1))).copied().unwrap_or_default())
            }
        }
    }
}

/// The most times a day a schedule names: more than this is "every hour".
const MOST_TIMES: usize = 12;

/// Every day at eight: what a rule is when nothing else is said of it.
impl Default for When {
    fn default() -> Self {
        Self::Daily { at: "08:00".into() }
    }
}

/// `07:30` as hours and minutes.
fn time_of(at: &str) -> Option<(i8, i8)> {
    let (h, m) = at.split_once(':')?;
    let (h, m) = (h.parse::<i8>().ok()?, m.parse::<i8>().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m) && at.len() == 5).then_some((h, m))
}

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// "a", "a and b", "a, b and c".
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Days of the week in words: "On weekdays", "Every Monday and Friday".
fn on_days(days: &[u8]) -> String {
    let mut days = days.to_vec();
    days.sort_unstable();
    days.dedup();
    match days.as_slice() {
        [1, 2, 3, 4, 5] => "On weekdays".into(),
        [6, 7] => "At weekends".into(),
        [1, 2, 3, 4, 5, 6, 7] => "Every day".into(),
        _ => format!("Every {}", listed(&days.iter().filter_map(|d| DAYS.get(usize::from(d.saturating_sub(1)))).copied().collect::<Vec<_>>())),
    }
}

impl When {
    /// Whether the rule can be kept: a real time of day, real days, not more often than every 15 minutes.
    pub fn check(&self) -> Result<(), String> {
        match self {
            Self::Every { minutes } if *minutes < LEAST_MINUTES => Err(format!("A schedule runs at most every {LEAST_MINUTES} minutes.")),
            Self::Every { minutes } if *minutes > 31 * 24 * 60 => Err("Every so many minutes is for up to a month; for longer, choose a day of the month.".into()),
            Self::Daily { at } | Self::Weekly { at, .. } if time_of(at).is_none() => Err(format!("\"{at}\" is not a time of day: write it as 07:30.")),
            Self::Weekly { days, .. } if days.is_empty() || days.iter().any(|d| !(1..=7).contains(d)) => Err("Choose at least one day of the week.".into()),
            Self::Times { at, days } => {
                if at.is_empty() || at.len() > MOST_TIMES {
                    return Err(format!("Choose from one to {MOST_TIMES} times of the day."));
                }
                if days.iter().any(|d| !(1..=7).contains(d)) {
                    return Err("Choose at least one day of the week.".into());
                }
                let mut minutes = Vec::new();
                for at in at {
                    let (h, m) = time_of(at).ok_or_else(|| format!("\"{at}\" is not a time of day: write it as 07:30."))?;
                    minutes.push(i32::from(h) * 60 + i32::from(m));
                }
                minutes.sort_unstable();
                // Midnight stands between the last of a day and the first of the next.
                let round = minutes.first().zip(minutes.last()).map(|(first, last)| first + 24 * 60 - last).filter(|_| minutes.len() > 1);
                if minutes.windows(2).map(|w| w[1] - w[0]).chain(round).any(|between| between < LEAST_MINUTES as i32) {
                    return Err(format!("A schedule runs at most every {LEAST_MINUTES} minutes: two of its times are closer than that."));
                }
                Ok(())
            }
            Self::Monthly { at, .. } if time_of(at).is_none() => Err(format!("\"{at}\" is not a time of day: write it as 07:30.")),
            Self::Monthly { on: MonthDay::Day { day }, .. } if !(1..=31).contains(day) => Err("A day of the month is from 1 to 31.".into()),
            Self::Monthly { on: MonthDay::Weekday { nth, weekday }, .. } if !matches!(*nth, -1 | 1..=4) || !(1..=7).contains(weekday) => {
                Err("Choose the first, second, third, fourth or last of a day of the week.".into())
            }
            _ => Ok(()),
        }
    }

    /// Whether it goes by the clock on the wall (a time of day), which moves with the time zone and summer time.
    pub fn by_the_clock(&self) -> bool {
        !matches!(self, Self::Every { .. } | Self::Once { .. })
    }

    /// The first moment after `after_ms` when it is due, in this time zone. `None`: it is not due again.
    pub fn next_after(&self, after_ms: i64, tz: &TimeZone) -> Option<i64> {
        let on = |date: Date, at: &str| -> Option<i64> {
            let (h, m) = time_of(at)?;
            // A time that does not exist on the day summer time starts is taken as the moment after the gap.
            Some(date.at(h, m, 0, 0).to_zoned_datetime(tz.clone()).ok()?.timestamp().as_millisecond())
        };
        let today = Timestamp::from_millisecond(after_ms).ok()?.to_zoned_datetime(tz.clone()).date();
        let days_from_today = |n: i64| today.checked_add(n.days()).ok();
        match self {
            Self::Every { minutes } => Some(after_ms + i64::from(*minutes) * 60_000),
            Self::Daily { at } => (0..=2).filter_map(days_from_today).filter_map(|d| on(d, at)).find(|&t| t > after_ms),
            Self::Weekly { days, at } => (0..=8).filter_map(days_from_today).filter(|d| days.contains(&(d.weekday().to_monday_one_offset() as u8))).filter_map(|d| on(d, at)).find(|&t| t > after_ms),
            // The soonest of the day's: two times can change places, or become one, on the day summer time starts.
            Self::Times { at, days } => (0..=8)
                .filter_map(days_from_today)
                .filter(|d| days.is_empty() || days.contains(&(d.weekday().to_monday_one_offset() as u8)))
                .find_map(|d| at.iter().filter_map(|at| on(d, at)).filter(|&t| t > after_ms).min()),
            Self::Monthly { on: day, at } => {
                (0..=2i64).filter_map(|n| today.first_of_month().checked_add(n.months()).ok()).filter_map(|month| day.in_month(month)).filter_map(|d| on(d, at)).find(|&t| t > after_ms)
            }
            Self::Once { at_ms } => (*at_ms > after_ms).then_some(*at_ms),
        }
    }

    /// The rule in words: "Every day at 07:00", "On weekdays at 08:30", "Every 2 hours".
    pub fn said(&self, tz: &TimeZone) -> String {
        match self {
            Self::Every { minutes } if minutes % 60 == 0 && *minutes == 60 => "Every hour".into(),
            Self::Every { minutes } if minutes % 60 == 0 => format!("Every {} hours", minutes / 60),
            Self::Every { minutes } => format!("Every {minutes} minutes"),
            Self::Daily { at } => format!("Every day at {at}"),
            Self::Weekly { days, at } => format!("{} at {at}", on_days(days)),
            Self::Times { at, days } => {
                let mut at = at.clone();
                at.sort_unstable();
                at.dedup();
                format!("{} at {}", if days.is_empty() { "Every day".into() } else { on_days(days) }, listed(&at.iter().map(String::as_str).collect::<Vec<_>>()))
            }
            Self::Monthly { on: on @ MonthDay::Day { day: 29.. }, at } => format!("On {} of each month (in a shorter one, its last day) at {at}", on.said()),
            Self::Monthly { on, at } => format!("On {} of each month at {at}", on.said()),
            Self::Once { at_ms } => match Timestamp::from_millisecond(*at_ms) {
                Ok(t) => format!("Once, on {}", t.to_zoned_datetime(tz.clone()).strftime("%A %-d %B %Y at %H:%M")),
                Err(_) => "Once".into(),
            },
        }
    }
}

/// What a monitor watches for, on the page the person gave (J5). The price is the shop's own, read by code
/// from the product data it publishes for search engines; the comparison is code, never a model's yes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Watch {
    /// The page, as the person gave it.
    pub url: String,
    pub price: Price,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Price {
    /// Under a number the person gave.
    Below { below: f64 },
    /// Over a number the person gave.
    Above { above: f64 },
    /// Lower than it was when the monitor first read it: "when it goes on sale".
    Drops,
}

impl Price {
    /// Whether a price now is what the monitor watches for. `first`: the price at its first reading.
    pub fn holds(&self, now: f64, first: Option<f64>) -> bool {
        match self {
            Self::Below { below } => now < *below,
            Self::Above { above } => now > *above,
            Self::Drops => first.is_some_and(|first| now < first),
        }
    }
}

impl Watch {
    /// In words: "the price at shop.example is under 70".
    pub fn said(&self) -> String {
        let site = url::Url::parse(&self.url).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string())).unwrap_or_else(|| self.url.clone());
        match &self.price {
            Price::Below { below } => format!("The price at {site} is under {}", number(*below)),
            Price::Above { above } => format!("The price at {site} is over {}", number(*above)),
            Price::Drops => format!("The price at {site} drops below its first reading"),
        }
    }
}

/// A number as a person writes it: `70`, `69.99`.
pub fn number(n: f64) -> String {
    if n.fract() == 0.0 { format!("{n:.0}") } else { format!("{n:.2}") }
}

/// What a sentence was read as, for the person to see before it is kept ("Understood as …", J1).
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Understood {
    /// What to do, in the person's words, without the part that said when.
    pub what: String,
    /// When; `null` when the sentence did not say, and the person chooses.
    pub when: Option<When>,
    /// The same, in words.
    pub when_said: Option<String>,
    /// For a monitor: what it watches for.
    pub watch: Option<Watch>,
    pub watch_said: Option<String>,
    /// The last moment it may run: "until 31 January".
    pub ends_at: Option<i64>,
    /// What each run is to be given that is new since the last, as the sentence seems to ask (J18).
    pub gives: Vec<Source>,
    /// What the code could not read, or changed, said plainly.
    pub notes: Vec<String>,
}

/// A word of the sentence, with where it stands.
#[derive(Clone, Debug)]
struct Word {
    text: String,
    start: usize,
    end: usize,
}

fn words_of(sentence: &str) -> Vec<Word> {
    let mut words = Vec::new();
    let mut start = None;
    // Letters, digits, and what a time, a price or an address holds stay in one word.
    let keeps = |c: char| c.is_alphanumeric() || matches!(c, ':' | '.' | ',' | '\'' | '€' | '$' | '£' | '/' | '-' | '_' | '?' | '=' | '&' | '%' | '#' | '+' | '~');
    for (i, c) in sentence.char_indices().chain(std::iter::once((sentence.len(), ' '))) {
        match (keeps(c), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                let raw = &sentence[s..i];
                // A word ends without the full stop or comma that ends the clause.
                let trimmed = raw.trim_end_matches(['.', ',', '?']);
                words.push(Word { text: trimmed.to_lowercase(), start: s, end: s + trimmed.len() });
                start = None;
            }
            _ => {}
        }
    }
    words
}

/// A time of day as written: `7`, `7:30`, `19:00`, `7am`, `7.30pm`, with `am` or `pm` as the next word.
/// The second value: whether it said am or pm.
fn time_word(word: &str, next: Option<&str>) -> Option<((i8, i8), bool, bool)> {
    let (body, half, joined) = match ["am", "pm", "a.m", "p.m"].iter().find(|s| word.ends_with(*s) && word.len() > s.len()) {
        Some(s) => (&word[..word.len() - s.len()], Some(s.starts_with('p')), true),
        None => match next {
            Some("am" | "a.m" | "a.m.") => (word, Some(false), false),
            Some("pm" | "p.m" | "p.m.") => (word, Some(true), false),
            _ => (word, None, false),
        },
    };
    let (h, m) = match body.split_once([':', '.']) {
        Some((h, m)) => (h.parse::<i8>().ok()?, m.parse::<i8>().ok().filter(|_| m.len() == 2)?),
        None => (body.parse::<i8>().ok()?, 0),
    };
    if !(0..60).contains(&m) {
        return None;
    }
    let h = match half {
        Some(pm) if (1..=12).contains(&h) => (h % 12) + if pm { 12 } else { 0 },
        Some(_) => return None,
        None if (0..24).contains(&h) => h,
        None => return None,
    };
    Some(((h, m), half.is_some(), half.is_some() && !joined))
}

fn day_of(word: &str) -> Option<u8> {
    let w = word.trim_end_matches('s');
    DAYS.iter()
        .position(|d| {
            let d = d.to_lowercase();
            w == d || (w.len() >= 3 && d.starts_with(w) && w.len() <= 4)
        })
        .map(|i| i as u8 + 1)
}

/// A price as written: `70`, `69.99`, `69,99`, `€70`, `70€`, `$69.99`.
fn price_word(word: &str) -> Option<f64> {
    let body = word.trim_matches(|c: char| matches!(c, '€' | '$' | '£'));
    let body = if body.matches(',').count() == 1 && !body.contains('.') && body.rsplit(',').next().is_some_and(|d| d.len() == 2) { body.replace(',', ".") } else { body.replace(',', "") };
    body.parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0)
}

/// Which of a month's days, as written: `1st`, `15th`, `first`, `last` (-1).
fn ordinal(word: &str) -> Option<i8> {
    match word {
        "first" => Some(1),
        "second" => Some(2),
        "third" => Some(3),
        "fourth" => Some(4),
        "last" => Some(-1),
        _ => ["st", "nd", "rd", "th"].iter().find_map(|e| word.strip_suffix(e)).and_then(|n| n.parse::<i8>().ok()).filter(|n| (1..=31).contains(n)),
    }
}

/// The month a word names: `January`, `jan`.
fn month_of(word: &str) -> Option<i8> {
    MONTHS
        .iter()
        .position(|m| {
            let m = m.to_lowercase();
            word == m || (word.len() == 3 && m.starts_with(word)) || (word == "sept" && m == "september")
        })
        .map(|i| i as i8 + 1)
}

/// A number as written, with or without its ending: `5`, `5th`.
fn day_number(word: &str) -> Option<i8> {
    word.parse::<i8>().ok().or_else(|| ordinal(word)).filter(|n| (1..=31).contains(n))
}

/// What a sentence asks to be told the news of (J18): the person's mail, their chats, a page. A guess from its words,
/// which the person sees before it is kept. "Email me the weather" sends mail and does not read it.
fn news_in(words: &[Word], address: Option<&str>) -> Vec<Source> {
    let w = |i: usize| words.get(i).map(|w| w.text.as_str());
    let sent = |i: usize| matches!(w(i + 1), Some("me" | "us" | "it" | "him" | "her" | "them" | "to")) || matches!(w(i.wrapping_sub(1)), Some("a" | "an" | "by" | "via" | "send" | "write"));
    let mail = words.iter().enumerate().any(|(i, word)| matches!(word.text.as_str(), "email" | "emails" | "e-mail" | "e-mails" | "mail" | "mails" | "inbox") && !sent(i));
    let chats = words.iter().enumerate().any(|(i, word)| match word.text.as_str() {
        "chats" | "whatsapp" | "telegram" | "discord" => !sent(i) && !matches!(w(i.wrapping_sub(1)), Some("on" | "in")),
        "messages" => !mail && matches!(w(i.wrapping_sub(1)), Some("my" | "new" | "unread")),
        _ => false,
    });
    let mut all = Vec::new();
    if mail {
        all.push(Source::Mail { account: None });
    }
    if chats {
        all.push(Source::Chats { chat: None });
    }
    if let Some(url) = address
        && words.iter().any(|w| matches!(w.text.as_str(), "new" | "news" | "change" | "changes" | "changed" | "update" | "updates" | "updated"))
    {
        all.push(Source::Page { url: url.to_string() });
    }
    all
}

/// Reads when, and for a monitor what to watch for, from the person's sentence (J1). `now_ms` is when it is
/// read, for "tomorrow" and "in an hour".
pub fn understand(sentence: &str, now_ms: i64, tz: &TimeZone) -> Understood {
    let words = words_of(sentence);
    let w = |i: usize| words.get(i).map(|w| w.text.as_str());
    let mut used = vec![false; words.len()];
    let mut notes = Vec::new();
    let mut every_minutes: Option<u32> = None;
    let mut days: Vec<u8> = Vec::new();
    let mut daily = false;
    let mut time: Option<(i8, i8)> = None;
    let mut part_of_day: Option<i8> = None; // the hour it means when no time is said: morning 8, evening 19
    let mut once_day: Option<i64> = None; // days from today: 0 today, 1 tomorrow
    let mut once_in: Option<i64> = None; // minutes from now
    let mut more_times: Vec<(i8, i8)> = Vec::new(); // "at 8, 13 and 18": those after the first
    let mut times_a_day: Option<u32> = None; // "twice a day"
    let mut monthly = false;
    let mut month_day: Option<MonthDay> = None;
    let mut ends_at: Option<i64> = None;
    let today = Timestamp::from_millisecond(now_ms).map(|t| t.to_zoned_datetime(tz.clone()).date()).unwrap_or_default();
    // "The last day" and "the first Monday" are days of a month only where a month is spoken of.
    let of_a_month = words.iter().any(|w| matches!(w.text.as_str(), "month" | "monthly" | "month's"));
    // A word that ends its clause: a time in a list is not the number of something ("at 7, 3 files").
    let ends_clause = |k: usize| words.get(k).is_some_and(|word| sentence[word.end..].trim_start_matches(' ').chars().next().is_none_or(|c| matches!(c, ',' | '.' | ';')));

    fn take(from: usize, to: usize, used: &mut [bool]) {
        (from..=to.min(used.len() - 1)).for_each(|k| used[k] = true);
    }
    let mut i = 0;
    while i < words.len() {
        let word = words[i].text.as_str();
        match word {
            "every" | "each" => {
                let n = w(i + 1).and_then(|n| {
                    n.parse::<u32>().ok().or(match n {
                        "a" | "an" | "one" => Some(1),
                        "two" => Some(2),
                        "three" => Some(3),
                        "six" => Some(6),
                        "twelve" => Some(12),
                        _ => None,
                    })
                });
                let unit_at = if n.is_some() { i + 2 } else { i + 1 };
                let n = n.unwrap_or(1);
                match w(unit_at) {
                    Some("minute" | "minutes" | "min" | "mins") => {
                        every_minutes = Some(n);
                        take(i, unit_at, &mut used);
                    }
                    Some("hour" | "hours" | "hr" | "hrs") => {
                        every_minutes = Some(n * 60);
                        take(i, unit_at, &mut used);
                    }
                    Some("half") if matches!(w(unit_at + 1), Some("hour")) || (w(unit_at + 1) == Some("an") && w(unit_at + 2) == Some("hour")) => {
                        every_minutes = Some(30);
                        take(i, if w(unit_at + 1) == Some("an") { unit_at + 2 } else { unit_at + 1 }, &mut used);
                    }
                    Some("day" | "days") if n == 1 => {
                        daily = true;
                        take(i, unit_at, &mut used);
                    }
                    Some("morning" | "evening" | "night" | "afternoon") => {
                        daily = true;
                        part_of_day = Some(match w(unit_at) {
                            Some("morning") => 8,
                            Some("afternoon") => 15,
                            Some("evening") => 19,
                            _ => 21,
                        });
                        take(i, unit_at, &mut used);
                    }
                    Some("month") if n == 1 => {
                        monthly = true;
                        take(i - usize::from(i > 0 && w(i - 1) == Some("of")), unit_at, &mut used);
                    }
                    Some("weekday" | "weekdays") => {
                        days = vec![1, 2, 3, 4, 5];
                        take(i, unit_at, &mut used);
                    }
                    Some("weekend" | "weekends") => {
                        days = vec![6, 7];
                        take(i, unit_at, &mut used);
                    }
                    Some("week") => {
                        if days.is_empty() {
                            days = vec![Timestamp::from_millisecond(now_ms).map(|t| t.to_zoned_datetime(tz.clone()).weekday()).unwrap_or(Weekday::Monday).to_monday_one_offset() as u8];
                        }
                        take(i, unit_at, &mut used);
                    }
                    Some(d) if day_of(d).is_some() => {
                        take(i, i, &mut used);
                    }
                    _ => {}
                }
            }
            "daily" => {
                daily = true;
                take(i, i, &mut used);
            }
            "monthly" => {
                monthly = true;
                take(i, i, &mut used);
            }
            "twice" if w(i + 1) == Some("a") && w(i + 2) == Some("day") => {
                times_a_day = Some(2);
                take(i, i + 2, &mut used);
            }
            "times" if i > 0 && w(i + 1) == Some("a") && w(i + 2) == Some("day") => {
                times_a_day = match w(i - 1) {
                    Some("two" | "2") => Some(2),
                    Some("three" | "3") => Some(3),
                    Some("four" | "4") => Some(4),
                    _ => None,
                };
                if times_a_day.is_some() {
                    take(i - 1, i + 2, &mut used);
                }
            }
            "until" | "till" => {
                // "until 31 January", "until January 31st 2027", "until the 31st of January".
                let from = i + 1 + usize::from(w(i + 1) == Some("the"));
                let date = match (w(from), w(from + 1), w(from + 2)) {
                    (Some(d), Some("of"), Some(m)) => day_number(d).zip(month_of(m)).map(|found| (found, from + 2)),
                    (Some(a), Some(b), _) => day_number(a).zip(month_of(b)).or_else(|| day_number(b).zip(month_of(a))).map(|found| (found, from + 1)),
                    _ => None,
                };
                if let Some(((day, month), at)) = date {
                    let year = w(at + 1).filter(|y| y.len() == 4).and_then(|y| y.parse::<i16>().ok());
                    let found = Date::new(year.unwrap_or(today.year()), month, day).ok();
                    // Said without a year, a day that has passed is next year's.
                    let found = found.filter(|d| year.is_some() || *d >= today).or_else(|| Date::new(today.year() + 1, month, day).ok().filter(|_| year.is_none()));
                    ends_at = found.and_then(|d| d.at(23, 59, 59, 0).to_zoned_datetime(tz.clone()).ok()).map(|z| z.timestamp().as_millisecond());
                    if ends_at.is_some() {
                        take(i, at + usize::from(year.is_some()), &mut used);
                    }
                }
            }
            // "on the 1st of every month", "the last day of the month", "every first Monday", "on the last Friday of the month".
            n if ordinal(n).is_some() && (of_a_month || (i > 0 && matches!(w(i - 1), Some("every" | "each")))) => {
                let nth = ordinal(n).unwrap_or(1);
                let weekday = w(i + 1).filter(|d| d.len() >= 6).and_then(day_of);
                let to = i + usize::from(w(i + 1) == Some("day"));
                // "The first of the month" and "on the 1st, …" are days; "the 1st invoice" and "the first of my notes" are not.
                let of_month = w(to + 1) == Some("of") && (w(to + 2) == Some("month") || (matches!(w(to + 2), Some("the" | "every" | "each" | "a")) && w(to + 3) == Some("month")));
                let alone = ends_clause(to) || matches!(w(to + 1), Some("every" | "each" | "at" | "monthly"));
                let named = n.starts_with(|c: char| c.is_ascii_digit()) || to > i;
                let found = match (nth, weekday) {
                    (-1 | 1..=4, Some(weekday)) => Some((MonthDay::Weekday { nth, weekday }, i + 1)),
                    (-1, None) if to > i && (of_month || alone) => Some((MonthDay::Last, to)),
                    (1.., None) if of_a_month && (of_month || (named && alone)) => Some((MonthDay::Day { day: nth as u8 }, to)),
                    _ => None,
                };
                if let Some((day, mut to)) = found {
                    month_day = Some(day);
                    let mut from = i;
                    for before in ["every", "each", "the", "on"] {
                        if from > 0 && w(from - 1) == Some(before) {
                            from -= 1;
                        }
                    }
                    if w(to + 1) == Some("of") {
                        let month = to + 2 + usize::from(matches!(w(to + 2), Some("the" | "every" | "each" | "a")));
                        if matches!(w(month), Some("month")) {
                            to = month;
                        }
                    }
                    take(from, to, &mut used);
                    i = to;
                }
            }
            "hourly" => {
                every_minutes = Some(60);
                take(i, i, &mut used);
            }
            "weekdays" => {
                days = vec![1, 2, 3, 4, 5];
                take(i.saturating_sub(usize::from(matches!(w(i.wrapping_sub(1)), Some("on")))), i, &mut used);
            }
            "weekends" => {
                days = vec![6, 7];
                take(i.saturating_sub(usize::from(matches!(w(i.wrapping_sub(1)), Some("on" | "at")))), i, &mut used);
            }
            "mornings" | "evenings" => {
                daily = true;
                part_of_day = Some(if word == "mornings" { 8 } else { 19 });
                take(i, i, &mut used);
            }
            "today" | "tonight" | "tomorrow" => {
                once_day = Some(if word == "tomorrow" { 1 } else { 0 });
                if word == "tonight" {
                    part_of_day = Some(21);
                }
                take(i, i, &mut used);
                if matches!(w(i + 1), Some("morning" | "evening" | "afternoon" | "night")) {
                    part_of_day = Some(match w(i + 1) {
                        Some("morning") => 8,
                        Some("afternoon") => 15,
                        Some("evening") => 19,
                        _ => 21,
                    });
                    take(i + 1, i + 1, &mut used);
                }
            }
            "in" if matches!(w(i + 2), Some("minute" | "minutes" | "min" | "mins" | "hour" | "hours")) || (matches!(w(i + 1), Some("an" | "a")) && w(i + 2) == Some("hour")) => {
                let n = match w(i + 1) {
                    Some("an" | "a") => Some(1),
                    Some(n) => n.parse::<i64>().ok(),
                    None => None,
                };
                if let Some(n) = n {
                    once_in = Some(if matches!(w(i + 2), Some("hour" | "hours")) { n * 60 } else { n });
                    take(i, i + 2, &mut used);
                }
            }
            "at" | "around" if w(i + 1).is_some_and(|t| t == "noon" || t == "midnight" || time_word(t, w(i + 2)).is_some()) => {
                let t = w(i + 1).unwrap_or_default();
                let found = match t {
                    "noon" => Some(((12, 0), true, false)),
                    "midnight" => Some(((0, 0), true, false)),
                    _ => time_word(t, w(i + 2)),
                };
                if let Some((hm, said_half, separate)) = found {
                    time = Some(hm);
                    if !said_half {
                        part_of_day.get_or_insert(-1);
                    }
                    let mut to = i + 1 + usize::from(separate);
                    if matches!(w(to + 1), Some("o'clock" | "oclock")) {
                        to += 1;
                    }
                    take(i, to, &mut used);
                    // "at 8, 13 and 18", "at 9am and 5pm": each that is a time and not the number of something.
                    loop {
                        let and = w(to + 1) == Some("and");
                        if !and && !ends_clause(to) {
                            break;
                        }
                        let next = to + 1 + usize::from(and);
                        let Some((hm, said_half, separate)) = w(next).and_then(|t| time_word(t, w(next + 1))) else { break };
                        let end = next + usize::from(separate);
                        let plain = !said_half && !w(next).is_some_and(|t| t.contains(':'));
                        let a_time = !plain || ends_clause(end) || matches!(w(end + 1), Some("and" | "every" | "each" | "daily" | "on" | "o'clock"));
                        if !a_time {
                            break;
                        }
                        more_times.push(hm);
                        take(to + 1, end, &mut used);
                        to = end;
                    }
                    // "at 7 in the morning"
                    if w(to + 1) == Some("in") && w(to + 2) == Some("the") && matches!(w(to + 3), Some("morning" | "evening" | "afternoon")) {
                        part_of_day = Some(if w(to + 3) == Some("morning") { 8 } else { 19 });
                        take(to + 1, to + 3, &mut used);
                    }
                }
            }
            d if day_of(d).is_some() && (d.len() >= 6 || matches!(w(i.wrapping_sub(1)), Some("on" | "every" | "each" | "and" | ","))) => {
                let day = day_of(d).unwrap_or(1);
                if !days.contains(&day) {
                    days.push(day);
                }
                let from = if matches!(w(i.wrapping_sub(1)), Some("on" | "and")) { i - 1 } else { i };
                take(from, i, &mut used);
            }
            _ => {}
        }
        i += 1;
    }

    // "at 7" in the evening is 19:00; written with am or pm, or as 19:00, it is what it says.
    if let (Some((h, m)), Some(part)) = (time, part_of_day)
        && part >= 15
        && h < 12
    {
        time = Some((h + 12, m));
        for (h, _) in more_times.iter_mut().filter(|(h, _)| *h < 12) {
            *h += 12;
        }
    }
    if let (Some(n), None) = (times_a_day, time) {
        let hours: &[i8] = match n {
            2 => &[8, 20],
            3 => &[8, 13, 19],
            _ => &[8, 12, 16, 20],
        };
        time = Some((hours[0], 0));
        more_times = hours[1..].iter().map(|h| (*h, 0)).collect();
    } else if times_a_day.is_some() && more_times.is_empty() {
        notes.push("More than once a day was said, but one time: say each time (\"at 8 and 18\"), or choose them here.".into());
    }
    let at = |hm: (i8, i8)| format!("{:02}:{:02}", hm.0, hm.1);
    let default_time = part_of_day.filter(|p| *p >= 0).map(|p| (p, 0));

    // What a monitor watches for: an address, and a price under, over, or lower than it was.
    let address = crate::web::guard::urls_in(sentence, true).into_iter().next().map(|u| u.to_string());
    let lower = sentence.to_lowercase();
    let watching = words.iter().any(|w| matches!(w.text.as_str(), "monitor" | "watch" | "price" | "sale" | "notify" | "alert")) || lower.contains("tell me when") || lower.contains("let me know when");
    let mut price: Option<Price> = None;
    for (k, word) in words.iter().enumerate().filter(|_| watching) {
        let currency = |j: usize| {
            words.get(j + 1).is_some_and(|w| matches!(w.text.as_str(), "euro" | "euros" | "eur" | "€" | "dollar" | "dollars" | "usd" | "$" | "pound" | "pounds" | "gbp" | "£" | "francs" | "chf"))
        };
        let after = |n: usize| (k + n..(k + n + 2).min(words.len())).find_map(|j| price_word(&words[j].text).map(|p| (if currency(j) { j + 1 } else { j }, p)));
        match word.text.as_str() {
            "under" | "below" | "beneath" | "cheaper" | "less" | "lower" => {
                let skip = usize::from(matches!(w(k + 1), Some("than")));
                if let Some((j, p)) = after(1 + skip) {
                    price = Some(Price::Below { below: p });
                    (k..=j).for_each(|x| used[x] = true);
                } else if word.text == "cheaper" && price.is_none() {
                    price = Some(Price::Drops);
                }
            }
            "over" | "above" | "more" | "higher" => {
                let skip = usize::from(matches!(w(k + 1), Some("than")));
                if let Some((j, p)) = after(1 + skip) {
                    price = Some(Price::Above { above: p });
                    (k..=j).for_each(|x| used[x] = true);
                }
            }
            "sale" if price.is_none() => price = Some(Price::Drops),
            "drops" if price.is_none() && after(1).is_none() => price = Some(Price::Drops),
            _ => {}
        }
    }
    let watch = match (watching && price.is_some(), &address) {
        (true, Some(url)) => price.clone().map(|price| Watch { url: url.clone(), price }),
        (true, None) => {
            notes.push("A monitor reads the price from the shop's own page: give its address in the sentence.".into());
            None
        }
        _ => None,
    };

    let gives = if watching && price.is_some() { Vec::new() } else { news_in(&words, address.as_deref()) };
    let mut when = if let Some(minutes) = every_minutes {
        Some(When::Every { minutes })
    } else if let Some(minutes) = once_in {
        Some(When::Once { at_ms: now_ms + minutes * 60_000 })
    } else if let Some(day) = once_day {
        let hm = time.or(default_time).unwrap_or((9, 0));
        let date = Timestamp::from_millisecond(now_ms).ok().map(|t| t.to_zoned_datetime(tz.clone()).date()).and_then(|d| d.checked_add(day.days()).ok());
        date.and_then(|d| d.at(hm.0, hm.1, 0, 0).to_zoned_datetime(tz.clone()).ok()).map(|z| When::Once { at_ms: z.timestamp().as_millisecond() })
    } else if monthly || month_day.is_some() {
        // "Every month": on the day it was made, as "every week" is.
        let on = month_day.unwrap_or(MonthDay::Day { day: today.day() as u8 });
        Some(When::Monthly { on, at: at(time.or(default_time).unwrap_or((8, 0))) })
    } else if !more_times.is_empty() {
        days.sort_unstable();
        let mut all: Vec<String> = time.into_iter().chain(more_times.iter().copied()).map(at).collect();
        all.sort_unstable();
        all.dedup();
        Some(When::Times { at: all, days })
    } else if !days.is_empty() {
        days.sort_unstable();
        Some(When::Weekly { days, at: at(time.or(default_time).unwrap_or((8, 0))) })
    } else if daily || time.is_some() {
        Some(When::Daily { at: at(time.or(default_time).unwrap_or((8, 0))) })
    } else if watch.is_some() {
        notes.push(format!("No time was said, so the monitor looks every {} hours.", MONITOR_MINUTES / 60));
        Some(When::Every { minutes: MONITOR_MINUTES })
    } else {
        notes.push("The sentence does not say when. Say it (\"every morning at 7\"), or choose it here.".into());
        None
    };
    if let Some(When::Every { minutes }) = &when
        && *minutes < LEAST_MINUTES
    {
        notes.push(format!("Not more often than every {LEAST_MINUTES} minutes: set to every {LEAST_MINUTES}."));
        when = Some(When::Every { minutes: LEAST_MINUTES });
    }
    if let Some(rule @ When::Times { .. }) = &when
        && let Err(problem) = rule.check()
    {
        notes.push(problem);
        when = None;
    }
    if let Some(When::Once { at_ms }) = &when
        && *at_ms <= now_ms
    {
        notes.push("That time has passed today: it is set for the same time tomorrow.".into());
        when = Some(When::Once { at_ms: at_ms + 86_400_000 });
    }

    // What is left is what to do: the words that said when taken out, and the "and" or "at" they leave.
    let mut what = String::new();
    let mut last_end = 0;
    for (k, word) in words.iter().enumerate() {
        if used[k] {
            what.push_str(&sentence[last_end..word.start]);
            last_end = word.end;
        }
    }
    what.push_str(&sentence[last_end..]);
    let mut what = what.split_whitespace().collect::<Vec<_>>().join(" ");
    loop {
        let trimmed = what.trim_end_matches([' ', ',', '.', ';']).to_string();
        let lower = trimmed.to_lowercase();
        let cut = ["and", "at", "on", "from", "starting", "every", "each", "please"].iter().find(|tail| lower.ends_with(&format!(" {tail}")));
        what = match cut {
            Some(tail) => trimmed[..trimmed.len() - tail.len() - 1].to_string(),
            None => trimmed,
        };
        if cut.is_none() {
            break;
        }
    }
    let what = what.trim_start_matches(|c: char| c == ',' || c.is_whitespace()).to_string();
    let what = what.strip_prefix("Please ").or_else(|| what.strip_prefix("please ")).unwrap_or(&what).to_string();
    let mut chars = what.chars();
    let what = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    };
    Understood { when_said: when.as_ref().map(|w| w.said(tz)), watch_said: watch.as_ref().map(Watch::said), what, when, watch, ends_at, gives, notes }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rome() -> TimeZone {
        TimeZone::get("Europe/Rome").unwrap()
    }
    /// A moment in Rome's time, as milliseconds.
    fn at(text: &str) -> i64 {
        text.parse::<jiff::civil::DateTime>().unwrap().to_zoned_datetime(rome()).unwrap().timestamp().as_millisecond()
    }
    fn local(ms: i64) -> String {
        Timestamp::from_millisecond(ms).unwrap().to_zoned_datetime(rome()).strftime("%a %Y-%m-%d %H:%M").to_string()
    }

    #[test]
    fn the_next_run_is_the_first_moment_after_and_follows_the_clock_here() {
        let tz = rome();
        // Sunday 22 November 2026, 10:00.
        let now = at("2026-11-22T10:00");
        let daily = When::Daily { at: "07:00".into() };
        assert_eq!(local(daily.next_after(now, &tz).unwrap()), "Mon 2026-11-23 07:00");
        assert_eq!(local(daily.next_after(at("2026-11-22T06:59"), &tz).unwrap()), "Sun 2026-11-22 07:00");
        let weekdays = When::Weekly { days: vec![1, 2, 3, 4, 5], at: "08:30".into() };
        assert_eq!(local(weekdays.next_after(now, &tz).unwrap()), "Mon 2026-11-23 08:30", "the weekend is skipped");
        assert_eq!(local(When::Weekly { days: vec![7], at: "09:00".into() }.next_after(now, &tz).unwrap()), "Sun 2026-11-29 09:00", "today's 09:00 has passed: next Sunday");
        assert_eq!(When::Every { minutes: 30 }.next_after(now, &tz), Some(now + 30 * 60_000));
        assert_eq!(When::Once { at_ms: now + 5 }.next_after(now, &tz), Some(now + 5));
        assert_eq!(When::Once { at_ms: now }.next_after(now, &tz), None, "once, and it is past: not again");
        // Summer time: on 29 March 2026 Rome's clocks go from 02:00 to 03:00, and back on 25 October.
        let night = When::Daily { at: "02:30".into() };
        assert_eq!(local(night.next_after(at("2026-03-28T12:00"), &tz).unwrap()), "Sun 2026-03-29 03:30", "a time that does not exist that night is the moment after the gap");
        let seven = When::Daily { at: "07:00".into() };
        let before = seven.next_after(at("2026-10-24T12:00"), &tz).unwrap();
        assert_eq!(local(before), "Sun 2026-10-25 07:00");
        assert_eq!(seven.next_after(before, &tz).unwrap() - before, 24 * 3_600_000, "07:00 is 07:00 on either side of the change");
    }

    #[test]
    fn a_rule_says_itself_in_words_and_is_checked() {
        let tz = rome();
        assert_eq!(When::Every { minutes: 60 }.said(&tz), "Every hour");
        assert_eq!(When::Every { minutes: 120 }.said(&tz), "Every 2 hours");
        assert_eq!(When::Every { minutes: 45 }.said(&tz), "Every 45 minutes");
        assert_eq!(When::Daily { at: "07:00".into() }.said(&tz), "Every day at 07:00");
        assert_eq!(When::Weekly { days: vec![5, 1, 3], at: "09:00".into() }.said(&tz), "Every Monday, Wednesday and Friday at 09:00");
        assert_eq!(When::Weekly { days: vec![1, 2, 3, 4, 5], at: "08:30".into() }.said(&tz), "On weekdays at 08:30");
        assert_eq!(When::Once { at_ms: at("2026-11-23T15:00") }.said(&tz), "Once, on Monday 23 November 2026 at 15:00");
        assert!(When::Every { minutes: 14 }.check().is_err() && When::Every { minutes: 15 }.check().is_ok());
        assert!(When::Daily { at: "25:00".into() }.check().is_err() && When::Daily { at: "7:00".into() }.check().is_err());
        assert!(When::Weekly { days: vec![], at: "07:00".into() }.check().is_err() && When::Weekly { days: vec![8], at: "07:00".into() }.check().is_err());
    }

    #[test]
    fn a_sentence_is_read_for_when_and_the_rest_is_what_to_do() {
        let tz = rome();
        let now = at("2026-11-22T10:00");
        let read = |s: &str| understand(s, now, &tz);
        let u = read("Give me my email report every morning at 7");
        assert_eq!((u.what.as_str(), u.when_said.as_deref()), ("Give me my email report", Some("Every day at 07:00")));
        assert_eq!(read("Every evening at 7, summarise the news").when_said.as_deref(), Some("Every day at 19:00"));
        assert_eq!(read("Every evening at 7, summarise the news").what, "Summarise the news");
        assert_eq!(read("Check the build every 30 minutes").when, Some(When::Every { minutes: 30 }));
        assert_eq!(read("Check the build every 30 minutes").what, "Check the build");
        assert_eq!(read("Check the build every 5 minutes").when, Some(When::Every { minutes: 15 }), "never more often than every 15 minutes");
        assert!(read("Check the build every 5 minutes").notes[0].starts_with("Not more often"));
        assert_eq!(read("Check the build every hour").when_said.as_deref(), Some("Every hour"));
        assert_eq!(read("Remind me to stretch hourly").what, "Remind me to stretch");
        assert_eq!(read("Plan my week on weekdays at 8:30am").when_said.as_deref(), Some("On weekdays at 08:30"));
        assert_eq!(read("Every Monday and Friday at 9 send me the open tasks").when_said.as_deref(), Some("Every Monday and Friday at 09:00"));
        assert_eq!(read("Every Monday and Friday at 9 send me the open tasks").what, "Send me the open tasks");
        assert_eq!(read("Water the plants reminder every day at 6pm").when_said.as_deref(), Some("Every day at 18:00"));
        assert_eq!(read("Tell me the weather at 7:30 every day").when_said.as_deref(), Some("Every day at 07:30"));
        assert_eq!(read("Look at the backups tomorrow at 9").when, Some(When::Once { at_ms: at("2026-11-23T09:00") }));
        assert_eq!(read("Look at the backups tomorrow at 9").what, "Look at the backups");
        assert_eq!(read("Remind me in 2 hours to call Mira").when, Some(When::Once { at_ms: now + 120 * 60_000 }));
        assert_eq!(read("Remind me in 2 hours to call Mira").what, "Remind me to call Mira");
        assert_eq!(read("Send me a summary every week").when_said.as_deref(), Some("Every Sunday at 08:00"), "every week: on the day it was made");
        let none = read("Summarise my notes");
        assert_eq!((none.when, none.what.as_str()), (None, "Summarise my notes"));
        assert!(none.notes[0].contains("does not say when"));
        // The time of day is a time of day, not a number in the task.
        assert_eq!(read("Count the 3 files at noon every day").when_said.as_deref(), Some("Every day at 12:00"));
        assert_eq!(read("Count the 3 files at noon every day").what, "Count the 3 files");
        assert_eq!(read("List the tasks under 5 minutes every day at 8").what, "List the tasks under 5 minutes", "a number in a task is not a price");
    }

    #[test]
    fn a_month_has_its_days_by_number_by_week_and_its_last() {
        let tz = rome();
        let now = at("2026-11-22T10:00");
        let next = |on: MonthDay, after: i64| When::Monthly { on, at: "07:00".into() }.next_after(after, &tz).map(local).unwrap();
        assert_eq!(next(MonthDay::Day { day: 15 }, now), "Tue 2026-12-15 07:00");
        assert_eq!(next(MonthDay::Day { day: 22 }, at("2026-11-22T06:59")), "Sun 2026-11-22 07:00", "still to come today");
        assert_eq!(next(MonthDay::Last, now), "Mon 2026-11-30 07:00");
        assert_eq!(next(MonthDay::Weekday { nth: 1, weekday: 1 }, now), "Mon 2026-12-07 07:00");
        assert_eq!(next(MonthDay::Weekday { nth: -1, weekday: 5 }, now), "Fri 2026-11-27 07:00");
        // The 31st is never left out: in a shorter month it is its last day.
        let last = When::Monthly { on: MonthDay::Day { day: 31 }, at: "07:00".into() };
        let mut days = Vec::new();
        let mut from = at("2027-01-01T00:00");
        for _ in 0..4 {
            from = last.next_after(from, &tz).unwrap();
            days.push(local(from));
        }
        assert_eq!(days, ["Sun 2027-01-31 07:00", "Sun 2027-02-28 07:00", "Wed 2027-03-31 07:00", "Fri 2027-04-30 07:00"]);
        assert!(When::Monthly { on: MonthDay::Day { day: 0 }, at: "07:00".into() }.check().is_err());
        assert!(When::Monthly { on: MonthDay::Weekday { nth: 5, weekday: 1 }, at: "07:00".into() }.check().is_err());
        assert!(When::Monthly { on: MonthDay::Last, at: "7".into() }.check().is_err());
        assert_eq!(When::Monthly { on: MonthDay::Day { day: 1 }, at: "07:00".into() }.said(&tz), "On the 1st of each month at 07:00");
        assert_eq!(last.said(&tz), "On the 31st of each month (in a shorter one, its last day) at 07:00");
        assert_eq!(When::Monthly { on: MonthDay::Weekday { nth: -1, weekday: 5 }, at: "17:00".into() }.said(&tz), "On the last Friday of each month at 17:00");
    }

    #[test]
    fn several_times_a_day_are_one_rule() {
        let tz = rome();
        let times = When::Times { at: vec!["18:00".into(), "08:00".into(), "13:00".into()], days: vec![] };
        let mut from = at("2026-11-22T10:00");
        let mut runs = Vec::new();
        for _ in 0..4 {
            from = times.next_after(from, &tz).unwrap();
            runs.push(local(from));
        }
        assert_eq!(runs, ["Sun 2026-11-22 13:00", "Sun 2026-11-22 18:00", "Mon 2026-11-23 08:00", "Mon 2026-11-23 13:00"]);
        assert_eq!(times.said(&tz), "Every day at 08:00, 13:00 and 18:00");
        let weekdays = When::Times { at: vec!["09:00".into(), "17:00".into()], days: vec![1, 2, 3, 4, 5] };
        assert_eq!(local(weekdays.next_after(at("2026-11-20T17:00"), &tz).unwrap()), "Mon 2026-11-23 09:00");
        assert_eq!(weekdays.said(&tz), "On weekdays at 09:00 and 17:00");
        // Not closer than any schedule may run, over midnight too.
        for wrong in [vec!["08:00", "08:10"], vec!["23:55", "00:05"], vec!["08:00", "8"], vec![]] {
            assert!(When::Times { at: wrong.iter().map(|t| t.to_string()).collect(), days: vec![] }.check().is_err(), "{wrong:?}");
        }
        assert!(times.check().is_ok() && When::Times { at: vec!["08:00".into()], days: vec![9] }.check().is_err());
    }

    #[test]
    fn summer_time_leaves_no_run_out_and_doubles_none() {
        let tz = rome();
        // Every rule that goes by the clock, over the two nights the clocks change: one run a day, never two at once,
        // never a day without.
        for (from, days) in [("2026-03-27T12:00", 4), ("2026-10-23T12:00", 4)] {
            let mut after = at(from);
            let night = When::Daily { at: "02:30".into() };
            let mut dates = Vec::new();
            for _ in 0..days {
                let next = night.next_after(after, &tz).unwrap();
                assert!(next > after);
                // Looked at again while the hour is repeated, it is still the next day's.
                assert_eq!(night.next_after(next + 45 * 60_000, &tz), night.next_after(next, &tz));
                dates.push(local(next)[4..14].to_string());
                after = next;
            }
            let mut once = dates.clone();
            once.dedup();
            assert_eq!(once.len(), days, "{dates:?}");
        }
        // Two times of which one is in the hour that is not there: on that day they are one moment, and one run.
        let two = When::Times { at: vec!["02:30".into(), "03:30".into()], days: vec![] };
        let first = two.next_after(at("2026-03-28T12:00"), &tz).unwrap();
        assert_eq!(local(first), "Sun 2026-03-29 03:30");
        assert_eq!(local(two.next_after(first, &tz).unwrap()), "Mon 2026-03-30 02:30");
        // And where the hour that is not there comes after the other, the sooner still goes first.
        let changed = When::Times { at: vec!["02:45".into(), "03:15".into()], days: vec![] };
        let first = changed.next_after(at("2026-03-28T12:00"), &tz).unwrap();
        assert_eq!(local(first), "Sun 2026-03-29 03:15");
        assert_eq!(local(changed.next_after(first, &tz).unwrap()), "Sun 2026-03-29 03:45");
    }

    #[test]
    fn a_sentence_is_read_for_months_several_times_and_an_end() {
        let tz = rome();
        let now = at("2026-11-22T10:00");
        let read = |s: &str| understand(s, now, &tz);
        for (sentence, when, what) in [
            ("Remind me to pay the rent on the 1st of every month at 9", "On the 1st of each month at 09:00", "Remind me to pay the rent"),
            ("On the last day of the month at 18:00, list what I spent", "On the last day of each month at 18:00", "List what I spent"),
            ("Every first Monday at 10 plan the month", "On the first Monday of each month at 10:00", "Plan the month"),
            ("Tidy the notes on the last Friday of the month", "On the last Friday of each month at 08:00", "Tidy the notes"),
            ("Back up my list monthly", "On the 22nd of each month at 08:00", "Back up my list"),
            ("Tell me the news at 8, 13 and 18", "Every day at 08:00, 13:00 and 18:00", "Tell me the news"),
            ("Look at the build at 9am and 5pm on weekdays", "On weekdays at 09:00 and 17:00", "Look at the build"),
            ("Remind me to drink water three times a day", "Every day at 08:00, 13:00 and 19:00", "Remind me to drink water"),
            ("Every day at 7 and 3 files more", "Every day at 07:00", "And 3 files more"),
            ("Send me the 1st invoice of last month every day at 8", "Every day at 08:00", "Send me the 1st invoice of last month"),
        ] {
            let u = read(sentence);
            assert_eq!((u.when_said.as_deref(), u.what.as_str()), (Some(when), what), "{sentence}");
        }
        let until = read("Tell me the weather every morning at 7 until 31 January");
        assert_eq!((until.ends_at, until.what.as_str()), (Some(at("2027-01-31T23:59:59")), "Tell me the weather"), "said without a year: the next one");
        assert_eq!(read("Tell me the weather every day until December 5th 2026").ends_at, Some(at("2026-12-05T23:59:59")));
        assert_eq!(read("Keep going until it works, every day").ends_at, None);
        assert!(read("Look twice a day at 8").notes[0].contains("one time"));
    }

    #[test]
    fn a_sentence_about_mail_or_chats_asks_for_what_is_new_in_them() {
        let tz = rome();
        let gives = |s: &str| understand(s, at("2026-11-22T10:00"), &tz).gives;
        assert_eq!(gives("Give me my email report every morning at 7"), [Source::Mail { account: None }]);
        assert_eq!(gives("Every evening sum up my inbox and my WhatsApp chats"), [Source::Mail { account: None }, Source::Chats { chat: None }]);
        assert_eq!(gives("Read https://news.example.com/ every day at 8 and give me the main news"), [Source::Page { url: "https://news.example.com/".into() }]);
        // It sends mail, and reads none.
        assert!(gives("Email me the weather every morning").is_empty() && gives("Every day at 8 send the weather by email").is_empty());
        // A monitor reads its page itself.
        assert!(gives("Watch https://shop.example.com/x for changes and tell me when it is under 70").is_empty());
    }

    #[test]
    fn a_monitor_is_an_address_and_a_price_read_by_code() {
        let tz = rome();
        let now = at("2026-11-22T10:00");
        let u = understand("Monitor the price of this sweater https://shop.example.com/p/merino and tell me when it goes under €70", now, &tz);
        assert_eq!(u.watch, Some(Watch { url: "https://shop.example.com/p/merino".into(), price: Price::Below { below: 70.0 } }));
        assert_eq!(u.watch_said.as_deref(), Some("The price at shop.example.com is under 70"));
        assert_eq!(u.when, Some(When::Every { minutes: MONITOR_MINUTES }), "not told how often: every few hours");
        assert!(u.notes.iter().any(|n| n.starts_with("No time was said")));
        let sale = understand("Tell me when https://shop.example.com/p/merino goes on sale, check every day at 9", now, &tz);
        assert_eq!(sale.watch.as_ref().map(|w| &w.price), Some(&Price::Drops));
        assert_eq!(sale.when_said.as_deref(), Some("Every day at 09:00"));
        assert_eq!(understand("Let me know when the price at https://shop.example.com/x is below 69,99", now, &tz).watch.unwrap().price, Price::Below { below: 69.99 });
        assert_eq!(understand("Watch https://shop.example.com/x and alert me if it goes above $120", now, &tz).watch.unwrap().price, Price::Above { above: 120.0 });
        let worded = understand("Tell me when the sweater at https://shop.example.com/x goes under 70 euros", now, &tz);
        assert_eq!(
            (worded.watch.unwrap().price, worded.what.as_str()),
            (Price::Below { below: 70.0 }, "Tell me when the sweater at https://shop.example.com/x goes"),
            "the currency goes with its number"
        );
        let lost = understand("Tell me when the sweater goes on sale", now, &tz);
        assert!(lost.watch.is_none() && lost.notes.iter().any(|n| n.contains("give its address")));
        assert!(Price::Below { below: 70.0 }.holds(69.0, None) && !Price::Below { below: 70.0 }.holds(70.0, None));
        assert!(Price::Drops.holds(64.0, Some(79.0)) && !Price::Drops.holds(79.0, Some(79.0)) && !Price::Drops.holds(64.0, None));
    }
}
