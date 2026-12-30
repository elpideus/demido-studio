//! Whether a tab loads, and what became of it (DECISIONS Z28), from what the browser itself says of it. No clock and no
//! guess: a page the person asked for, a link pressed inside a page and a page that sends itself elsewhere are told
//! alike.
//!
//! Only the page's own frame counts. A load begins when the browser starts to go somewhere else (a place within the same
//! page is none), and is over when its page is there and everything of it came, when it was stopped, when it turned out
//! to be a file, or when it failed. What failed is kept until the tab goes somewhere again.

use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

/// A page that did not open, for the window to say so in its place.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = TabFailed)]
pub struct Failed {
    /// Where the tab was going.
    pub address: String,
    /// Why, as the browser names it (`net::ERR_…`), or in Demido's own words.
    pub said: String,
}

/// Where a tab is on its way to a page.
#[derive(Default, Debug)]
pub(super) struct Loading {
    /// The page being asked for: the browser's number for it, and its address.
    going: Option<(String, String)>,
    /// Something of the page is still coming.
    coming: bool,
    failed: Option<Failed>,
    /// Where the person sent it. Where a page sends itself is not said until it is there: its address would stand over
    /// a page that is not of it.
    sent: Option<String>,
    /// What the browser said of a page that failed, before it put its own in its place.
    why: Option<String>,
}

/// What the browser says when nothing went wrong: the person stopped it, went elsewhere, or it is a file.
pub(super) fn is_given_up(error: &str) -> bool {
    error.contains("ERR_ABORTED")
}

impl Loading {
    /// Whether the tab loads now.
    pub(super) fn now(&self) -> bool {
        self.going.is_some() || self.coming
    }

    pub(super) fn failed(&self) -> Option<&Failed> {
        self.failed.as_ref()
    }

    /// Where the person sent it, while it is on its way.
    pub(super) fn to(&self) -> Option<&str> {
        self.sent.as_deref().filter(|_| self.now())
    }

    /// The person sends the tab to an address: it loads from now on.
    pub(super) fn sends(&mut self, address: &str) {
        self.going = Some((String::new(), address.to_string()));
        self.sent = Some(address.to_string());
        (self.failed, self.why) = (None, None);
    }

    /// Something happened in the frame `frame` of the tab whose own frame is `own`. Whether anything about the tab is
    /// other than before.
    pub(super) fn heard(&mut self, method: &str, p: &Value, own: &str) -> bool {
        let text = |at: &str| p.pointer(at).and_then(Value::as_str).unwrap_or_default();
        let stands = |l: &Self| (l.now(), l.failed.clone(), l.to().map(str::to_string));
        let before = stands(self);
        match method {
            "Page.frameStartedNavigating" if text("/frameId") == own => {
                if matches!(text("/navigationType"), "sameDocument" | "historySameDocument") {
                    self.not_begun(text("/url"));
                } else {
                    let (loader, to) = (text("/loaderId"), text("/url"));
                    // The page there went on by itself meanwhile: that is not where the person sent it.
                    if !self.going.as_ref().is_some_and(|(before, _)| before == loader || (before.is_empty() && self.sent.as_deref() == Some(to))) {
                        self.sent = None;
                    }
                    self.going = Some((loader.into(), to.into()));
                    (self.failed, self.why) = (None, None);
                }
            }
            "Page.frameStartedLoading" if text("/frameId") == own => self.coming = true,
            "Page.frameStoppedLoading" if text("/frameId") == own => self.coming = false,
            "Page.frameNavigated" if text("/frame/id") == own => {
                let was = self.going.take();
                self.sent = None;
                // The browser's own page about one that failed is not the page.
                self.failed = p
                    .pointer("/frame/unreachableUrl")
                    .and_then(Value::as_str)
                    .filter(|u| !u.is_empty())
                    .map(|address| Failed { address: was.map_or_else(|| address.to_string(), |(_, to)| to), said: self.why.take().unwrap_or_default() });
            }
            "Network.loadingFailed" if self.going.as_ref().is_some_and(|(loader, _)| loader == text("/requestId")) => {
                let error = text("/errorText");
                if is_given_up(error) || p.get("canceled").and_then(Value::as_bool) == Some(true) {
                    (self.going, self.sent) = (None, None);
                } else {
                    self.failed_with(error);
                }
            }
            // A file: no page comes of it, and the one before stays.
            "Browser.downloadWillBegin" => (self.going, self.sent) = (None, None),
            // The page's process ended: nothing more comes of it.
            "Target.targetCrashed" => {
                (self.going, self.sent, self.coming) = (None, None, false);
                self.failed = Some(Failed { address: String::new(), said: "the page stopped working".into() });
            }
            _ => return false,
        }
        before != stands(self)
    }

    fn failed_with(&mut self, said: &str) {
        self.why = Some(said.to_string());
        self.sent = None;
        if let Some((_, address)) = self.going.take() {
            self.failed = Some(Failed { address, said: said.to_string() });
        }
    }

    /// The browser answered the person's address, and no page is asked for: a part of the same page, or nothing at all.
    /// The answer to one they gave before does not end the way to the one they gave since.
    pub(super) fn not_begun(&mut self, address: &str) {
        if self.going.as_ref().is_some_and(|(loader, to)| loader.is_empty() && to == address) {
            (self.going, self.sent) = (None, None);
        }
    }

    /// Demido sent the tab to an address and was told why it did not get there.
    pub(super) fn did_not_go(&mut self, address: &str, said: &str) {
        if self.going.as_ref().is_some_and(|(loader, to)| loader.is_empty() && to != address) {
            return;
        }
        (self.going, self.sent) = (None, None);
        self.failed = Some(Failed { address: address.into(), said: said.into() });
    }

    /// It was stopped, or what was heard of it cannot be relied on: `complete` is what the page says of itself.
    pub(super) fn is_as(&mut self, complete: bool) {
        (self.going, self.sent, self.coming) = (None, None, !complete);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const OWN: &str = "F1";

    fn goes(l: &mut Loading, kind: &str, loader: &str, to: &str) -> bool {
        l.heard("Page.frameStartedNavigating", &json!({ "frameId": OWN, "url": to, "loaderId": loader, "navigationType": kind }), OWN)
    }

    fn there(l: &mut Loading, at: &str) -> bool {
        l.heard("Page.frameNavigated", &json!({ "frame": { "id": OWN, "url": at } }), OWN)
    }

    #[test]
    fn a_page_loads_from_when_it_is_asked_for_until_all_of_it_came() {
        let mut l = Loading::default();
        assert!(!l.now());
        assert!(goes(&mut l, "differentDocument", "L1", "https://example.org/"), "the window is told");
        assert!(l.now());
        assert!(!l.heard("Page.frameStartedLoading", &json!({ "frameId": OWN }), OWN), "nothing new for the window");
        there(&mut l, "https://example.org/");
        assert!(l.now(), "its pictures still come");
        assert!(l.heard("Page.frameStoppedLoading", &json!({ "frameId": OWN }), OWN));
        assert!(!l.now() && l.failed().is_none());
    }

    #[test]
    fn a_part_of_the_page_and_a_frame_in_it_are_not_the_page() {
        let mut l = Loading::default();
        assert!(!goes(&mut l, "sameDocument", "L1", "https://example.org/#two") && !goes(&mut l, "historySameDocument", "L1", "https://example.org/"));
        for method in ["Page.frameStartedLoading", "Page.frameStartedNavigating"] {
            assert!(!l.heard(method, &json!({ "frameId": "an advertisement", "url": "https://ads.example/", "loaderId": "L2", "navigationType": "differentDocument" }), OWN));
        }
        assert!(!l.now());
    }

    #[test]
    fn one_that_fails_says_where_it_was_going_and_why_until_the_tab_goes_on() {
        let mut l = Loading::default();
        goes(&mut l, "historyDifferentDocument", "L1", "https://gone.example/a");
        // A picture on the page before fails: that is not it.
        assert!(!l.heard("Network.loadingFailed", &json!({ "requestId": "7.1", "errorText": "net::ERR_FAILED" }), OWN));
        assert!(l.heard("Network.loadingFailed", &json!({ "requestId": "L1", "errorText": "net::ERR_CONNECTION_REFUSED" }), OWN));
        let failed = Failed { address: "https://gone.example/a".into(), said: "net::ERR_CONNECTION_REFUSED".into() };
        assert_eq!((l.now(), l.failed()), (false, Some(&failed)));
        // The browser puts a page of its own there: still the same failure.
        l.heard("Page.frameNavigated", &json!({ "frame": { "id": OWN, "url": "chrome-error://chromewebdata/", "unreachableUrl": "https://gone.example/a" } }), OWN);
        assert_eq!(l.failed(), Some(&failed));
        goes(&mut l, "reload", "L2", "https://gone.example/a");
        assert!(l.now() && l.failed().is_none(), "tried again");
        there(&mut l, "https://gone.example/a");
        assert!(l.failed().is_none());
    }

    #[test]
    fn what_was_stopped_replaced_or_is_a_file_failed_at_nothing() {
        for (method, said) in [
            ("Network.loadingFailed", json!({ "requestId": "L1", "errorText": "net::ERR_ABORTED" })),
            ("Network.loadingFailed", json!({ "requestId": "L1", "errorText": "", "canceled": true })),
            ("Browser.downloadWillBegin", json!({ "frameId": OWN, "guid": "g" })),
        ] {
            let mut l = Loading::default();
            goes(&mut l, "differentDocument", "L1", "https://example.org/herons.zip");
            assert!(l.heard(method, &said, OWN), "{method}");
            assert!(!l.now() && l.failed().is_none(), "{method}");
        }
        // The page went on to another before the first came: the first one's end is not the second's.
        let mut l = Loading::default();
        goes(&mut l, "differentDocument", "L1", "https://example.org/a");
        goes(&mut l, "differentDocument", "L2", "https://example.org/b");
        l.heard("Network.loadingFailed", &json!({ "requestId": "L1", "errorText": "net::ERR_ABORTED", "canceled": true }), OWN);
        assert!(l.now());
    }

    #[test]
    fn where_the_person_sent_it_is_said_at_once_and_where_a_page_goes_only_when_it_is_there() {
        let mut l = Loading::default();
        l.sends("https://example.org/");
        assert!(l.now());
        assert_eq!(l.to(), Some("https://example.org/"));
        goes(&mut l, "differentDocument", "L1", "https://example.org/");
        there(&mut l, "https://example.org/");
        goes(&mut l, "differentDocument", "L2", "https://bank.example/");
        assert!(l.now() && l.to().is_none(), "a page on its way elsewhere is not known by where it says it goes");
        // The page that is there goes on by itself first: the address of the person's bank is not put over it.
        l.sends("https://bank.example/");
        assert!(goes(&mut l, "differentDocument", "L3", "https://evil.example/2"), "the window is told");
        assert!(l.now() && l.to().is_none());
        // A part of the page it is on: nothing is asked for.
        there(&mut l, "https://bank.example/");
        l.sends("https://bank.example/#two");
        goes(&mut l, "sameDocument", "L2", "https://bank.example/#two");
        assert!(!l.now() && l.to().is_none());
        // Sent elsewhere before the first address answered: what comes of the first says nothing of the second.
        l.sends("https://first.example/");
        l.sends("https://second.example/");
        l.not_begun("https://first.example/");
        l.did_not_go("https://first.example/", "the site did not answer");
        goes(&mut l, "sameDocument", "L2", "https://bank.example/#three");
        assert!(l.now() && l.to() == Some("https://second.example/") && l.failed().is_none());
        l.did_not_go("https://second.example/", "the site did not answer");
        assert!(!l.now() && l.failed().is_some_and(|f| f.address == "https://second.example/"));
        // Stopped before it came.
        l.sends("https://slow.example/");
        l.is_as(true);
        assert!(!l.now() && l.to().is_none() && l.failed().is_none());
    }

    #[test]
    fn a_page_whose_process_ended_says_so() {
        let mut l = Loading::default();
        goes(&mut l, "differentDocument", "L1", "https://example.org/");
        assert!(l.heard("Target.targetCrashed", &json!({}), OWN));
        assert!(!l.now() && l.failed().is_some_and(|f| f.said == "the page stopped working"));
    }
}
