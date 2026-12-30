//! The boxes a page puts up (`alert`, `confirm`, `prompt`, "leave this page?"), which stop it until somebody answers
//! (DECISIONS Z31). They go to the person, over the page they came from and with the name of the site they came from, and
//! wait there for as long as they do. What Demido never does is answer for them: a page a model is using is told what a
//! closed box tells it, and the model is told in words that nobody answered.
//!
//! A page cannot flood the person: it stands still while its box is open, so there is one at a time; from the second on
//! they can be refused, for as long as the tab is not sent elsewhere by the person themselves. The page going round
//! between two sites of its own does not lift that.

use serde::Serialize;
use serde_json::Value;
use url::Url;
use utoipa::ToSchema;

/// The most of a page's words that are shown, and given to a model.
const SHOWN_AT_MOST: usize = 2000;
const GIVEN_AT_MOST: usize = 400;
/// The boxes a model is told of at once.
const TOLD_AT_MOST: usize = 5;

/// A box a page put up, for the window to draw over it.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = PageBox)]
pub struct PageBox {
    /// Its number: an answer is for this one, and never for one that came in its place.
    pub id: u64,
    /// `alert`, `confirm`, `prompt` or `beforeunload`.
    pub kind: String,
    /// The site that asks, by its host; empty for a page that has none.
    pub site: String,
    /// It is another site's than the page's: something the page has in it asks.
    pub inside: bool,
    pub said: String,
    /// What a `prompt` has written in it already.
    pub written: String,
    /// It is not the first since the person came here: they may refuse the next.
    pub again: bool,
}

/// The boxes of one tab.
#[derive(Default, Debug)]
pub(super) struct Boxes {
    open: Option<PageBox>,
    /// How many there were since the person last sent the tab somewhere.
    since: u32,
    /// The person wants no more of them.
    refused: bool,
    /// What a model using the page is to be told.
    unanswered: Vec<String>,
}

/// A page's words, as they can be shown: nothing that is not drawn, and nothing that turns the direction of what stands
/// around them.
fn plain(words: &str, most: usize) -> String {
    let out: String = words.chars().filter(|c| *c == '\n' || !(c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))).take(most + 1).collect();
    if out.chars().count() > most { format!("{}…", out.chars().take(most).collect::<String>()) } else { out }
}

fn host_of(address: &str) -> Option<String> {
    Url::parse(address).ok()?.host_str().map(|h| h.trim_start_matches("www.").to_string())
}

impl Boxes {
    /// A page put one up. Whether it is for the person to answer; `false`: it is to be closed at once.
    pub(super) fn opens(&mut self, id: u64, p: &Value, page: &str) -> bool {
        let text = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or_default();
        let site = host_of(text("url")).unwrap_or_default();
        let one = PageBox {
            id,
            kind: text("type").to_string(),
            inside: host_of(page).is_some_and(|h| h != site),
            site,
            said: plain(text("message"), SHOWN_AT_MOST),
            written: plain(text("defaultPrompt"), SHOWN_AT_MOST),
            again: self.since > 0,
        };
        self.since += 1;
        self.open = Some(one);
        !self.refused
    }

    pub(super) fn open(&self) -> Option<&PageBox> {
        self.open.as_ref()
    }

    /// It is there no more: it was answered, or its page went.
    pub(super) fn gone(&mut self) {
        self.open = None;
    }

    /// Takes the box off to answer it, if it is still the one that was meant. `no_more`: the person wants none after it.
    pub(super) fn answer(&mut self, id: u64, no_more: bool) -> Option<PageBox> {
        self.open.as_ref().filter(|b| b.id == id)?;
        self.refused |= no_more;
        self.open.take()
    }

    /// Takes the box off with nobody to answer it, for a model to be told of.
    pub(super) fn left_unanswered(&mut self) -> Option<PageBox> {
        let one = self.open.take()?;
        let (said, by) = (plain(&one.said, GIVEN_AT_MOST), if one.inside && !one.site.is_empty() { format!("Something of {} on the page", one.site) } else { "The page".into() });
        self.unanswered.push(match one.kind.as_str() {
            "alert" => format!("{by} showed a box that says \"{said}\". It was closed."),
            "confirm" => format!("{by} asked in a box: \"{said}\" (OK or Cancel). Nobody answered for the person: the box was closed, which counts as Cancel."),
            "prompt" => format!("{by} asked in a box for words: \"{said}\". Nobody answered for the person: the box was closed with nothing written."),
            _ => LEAVING.to_string(),
        });
        if self.unanswered.len() > TOLD_AT_MOST {
            self.unanswered.remove(0);
        }
        Some(one)
    }

    /// What a model is told of the boxes nobody answered, once.
    pub(super) fn told(&mut self) -> Vec<String> {
        std::mem::take(&mut self.unanswered)
    }

    /// The person sent the tab somewhere themselves: what comes up there is new to them.
    pub(super) fn person_went(&mut self) {
        (self.since, self.refused) = (0, false);
    }
}

/// What a model is told of a page that asks before it is left.
pub(super) const LEAVING: &str = "The page asks before it is left: what was written on it may not be kept. Nobody answered for the person, so the tab stays where it is. Tell them, if it is to be left: they can leave it themselves, in this session's browser.";

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn up(b: &mut Boxes, id: u64, kind: &str, said: &str) -> bool {
        b.opens(id, &json!({ "type": kind, "message": said, "url": "https://www.evil.example/a", "defaultPrompt": "" }), "https://evil.example/")
    }

    #[test]
    fn a_box_says_which_site_asks_and_shows_none_of_its_tricks() {
        let mut b = Boxes::default();
        assert!(b.opens(1, &json!({ "type": "prompt", "message": "Your \u{202e}drowssap\u{0007}\nplease", "url": "https://ads.example/x", "defaultPrompt": "me" }), "https://bank.example/"));
        let one = b.open().unwrap();
        assert_eq!((one.site.as_str(), one.inside, one.said.as_str(), one.written.as_str(), one.again), ("ads.example", true, "Your drowssap\nplease", "me", false));
        assert!(b.opens(2, &json!({ "type": "alert", "message": "a".repeat(9000), "url": "about:srcdoc" }), "https://bank.example/"));
        let one = b.open().unwrap();
        assert_eq!((one.site.as_str(), one.said.chars().count()), ("", SHOWN_AT_MOST + 1));
    }

    #[test]
    fn a_page_that_keeps_asking_is_refused_until_the_person_goes_elsewhere() {
        let mut b = Boxes::default();
        assert!(up(&mut b, 1, "alert", "one") && !b.open().unwrap().again);
        assert!(b.answer(1, false).is_some());
        assert!(up(&mut b, 2, "alert", "two") && b.open().unwrap().again, "from the second on it can be refused");
        assert!(b.answer(2, true).is_some());
        // Its page goes round and asks again: nothing of that lifts it.
        b.gone();
        assert!(!up(&mut b, 3, "confirm", "three") && !up(&mut b, 4, "beforeunload", ""));
        b.person_went();
        assert!(up(&mut b, 5, "alert", "five") && !b.open().unwrap().again);
    }

    #[test]
    fn an_answer_is_only_for_the_box_it_was_given_to() {
        let mut b = Boxes::default();
        up(&mut b, 1, "confirm", "Delete nothing?");
        // The page closed it and put another in its place, just as the person pressed.
        b.gone();
        up(&mut b, 2, "confirm", "Delete everything?");
        assert!(b.answer(1, false).is_none());
        assert_eq!(b.open().unwrap().id, 2);
    }

    #[test]
    fn a_model_is_told_that_nobody_answered() {
        let mut b = Boxes::default();
        up(&mut b, 1, "confirm", "Send the money?");
        assert_eq!(b.left_unanswered().unwrap().id, 1);
        up(&mut b, 2, "beforeunload", "");
        b.left_unanswered();
        let told = b.told();
        assert!(told[0].contains("\"Send the money?\"") && told[0].contains("Nobody answered for the person"), "{told:?}");
        assert_eq!(told[1], LEAVING);
        assert!(b.told().is_empty(), "once");
        for n in 0..20 {
            up(&mut b, n, "alert", "again");
            b.left_unanswered();
        }
        assert_eq!(b.told().len(), TOLD_AT_MOST);
    }
}
