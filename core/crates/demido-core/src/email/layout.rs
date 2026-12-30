//! A mail with its own layout, HTML, shown without letting it do anything (DECISIONS Y29).
//!
//! Three walls, each enough on its own:
//!
//! 1. **What is not a layout is taken out here** (`clean`): of the elements and attributes a mail may use there is a
//!    list, and all else goes: scripts, forms, frames, plug-ins, drawings that can hold code, everything that loads. Links
//!    lead nowhere by themselves: the window is told which was pressed, and shows where it leads.
//! 2. **It is drawn in a page of no address** (`frame.html`) whose policy runs only Demido's own script in it, known by
//!    its fingerprint, and loads nothing at all from anywhere.
//! 3. **That page is in a frame that can reach nothing of Demido**: `sandbox`, no windows, no forms, no way out.
//!
//! **Pictures on the internet are not loaded** (X5c): fetching one tells its sender that the mail was opened, when, and
//! from where. When the person asks, for one mail or for a sender, the core fetches them, not the page: without cookies,
//! from public addresses only, once, and they are kept. Those that are there only to tell (one dot in size) never are.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::sync::OnceLock;
use std::time::Duration;

use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use dom_smoothie::dom_query::NodeRef;
use futures_util::StreamExt;
use serde::Serialize;
use utoipa::ToSchema;

use super::read::picture_kind;
use super::{In, Mail, addresses};
use crate::web::guard;
use crate::{Error, Result, now_ms};

/// The page a mail is drawn in. Its script is the only one that ever runs there.
const FRAME: &str = include_str!("frame.html");

/// How many pictures of one mail are fetched, how large one may be, and all of them; and how long all may take.
const MOST_PICTURES: usize = 150;
const LARGEST_PICTURE: usize = 8 * 1024 * 1024;
const PICTURES_TOGETHER: usize = 40 * 1024 * 1024;
const FETCHED_IN: Duration = Duration::from_secs(20);
/// How much is kept of the pictures fetched, and how long.
const KEPT_BYTES: i64 = 200 * 1024 * 1024;
const KEPT_FOR: i64 = 60 * 24 * 60 * 60 * 1000;

/// A mail's own layout, ready to be drawn in its frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
#[schema(as = EmailLayout)]
pub struct Layout {
    pub html: String,
    pub css: String,
    /// How many pictures on the internet are not loaded, and from which sites.
    pub away: usize,
    pub sites: Vec<String>,
    /// How many are there only to tell the sender that the mail was opened. They are never loaded.
    pub trackers: usize,
    /// The pictures on the internet were asked for: by the person for this mail, by what they said of the sender, or by
    /// the setting.
    pub loaded: bool,
    /// Pictures of this sender are always loaded.
    pub always: bool,
}

/// What a mail may be made of. The rest is taken out, or its words kept without it.
const KEPT: &[&str] = &[
    "a",
    "abbr",
    "acronym",
    "address",
    "area",
    "article",
    "aside",
    "b",
    "bdi",
    "bdo",
    "big",
    "blockquote",
    "body",
    "br",
    "caption",
    "center",
    "cite",
    "code",
    "col",
    "colgroup",
    "dd",
    "del",
    "details",
    "dfn",
    "dir",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "font",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "i",
    "img",
    "ins",
    "kbd",
    "li",
    "main",
    "map",
    "mark",
    "menu",
    "nav",
    "ol",
    "p",
    "pre",
    "q",
    "rp",
    "rt",
    "ruby",
    "s",
    "samp",
    "section",
    "small",
    "span",
    "strike",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "time",
    "tr",
    "tt",
    "u",
    "ul",
    "var",
    "wbr",
];
/// These go with everything in them.
const GONE: &[&str] = &[
    "script",
    "noscript",
    "iframe",
    "frame",
    "frameset",
    "noframes",
    "object",
    "embed",
    "applet",
    "param",
    "link",
    "meta",
    "base",
    "title",
    "template",
    "svg",
    "math",
    "audio",
    "video",
    "source",
    "track",
    "canvas",
    "input",
    "select",
    "option",
    "optgroup",
    "textarea",
    "datalist",
    "progress",
    "meter",
    "output",
    "xml",
    "style",
    "plaintext",
    "xmp",
    "marquee",
    "portal",
    "slot",
];
const ATTRIBUTES: &[&str] = &[
    "abbr",
    "align",
    "alt",
    "bgcolor",
    "border",
    "cellpadding",
    "cellspacing",
    "class",
    "clear",
    "color",
    "cols",
    "colspan",
    "coords",
    "datetime",
    "dir",
    "face",
    "frame",
    "headers",
    "height",
    "hspace",
    "id",
    "lang",
    "name",
    "noshade",
    "nowrap",
    "open",
    "reversed",
    "role",
    "rowspan",
    "rules",
    "scope",
    "shape",
    "size",
    "span",
    "start",
    "style",
    "summary",
    "title",
    "type",
    "usemap",
    "valign",
    "value",
    "vspace",
    "width",
];

/// What a mail's own layout names of the internet, found while it is cleaned.
#[derive(Debug, Default)]
struct Found {
    remote: BTreeSet<String>,
    trackers: usize,
}

/// An address on the internet as a mail writes one: `https:`, `http:`, or neither said.
fn on_the_internet(address: &str) -> Option<String> {
    let address: String = address.trim().chars().filter(|c| !c.is_ascii_control()).collect();
    let low = address.get(..8).unwrap_or(&address).to_ascii_lowercase();
    if low.starts_with("https://") || low.starts_with("http://") { Some(address.replace(' ', "%20")) } else { address.strip_prefix("//").map(|rest| format!("https://{}", rest.replace(' ', "%20"))) }
}

/// Where the pictures of a mail come from: those sent with it, and those of the internet that were fetched.
struct Pictures<'a> {
    sent: &'a BTreeMap<String, String>,
    fetched: &'a HashMap<String, String>,
}

impl Pictures<'_> {
    /// A picture's address as the frame can show it: with the picture in it. `Err`: it is on the internet, and not here.
    fn at(&self, address: &str, found: &mut Found) -> std::result::Result<Option<String>, ()> {
        let address = address.trim();
        let low = address.get(..11).unwrap_or(address).to_ascii_lowercase();
        if low.starts_with("cid:") {
            let id = percent(&address[4..]);
            return Ok(self.sent.get(id.trim_matches(['<', '>']).to_lowercase().as_str()).cloned());
        }
        if low == "data:image/" {
            return Ok(Some(address.split_whitespace().collect()));
        }
        let Some(address) = on_the_internet(address) else { return Ok(None) };
        let here = self.fetched.get(&address).cloned();
        found.remote.insert(address);
        here.map(Some).ok_or(())
    }
}

/// A text with its `%41` read.
fn percent(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| text.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A mail's styles without what they load: imports, fonts, and pictures that are not here. What gets past this loads
/// nothing either: the frame's policy does not let it.
fn styles(text: &str, pictures: &Pictures<'_>, found: &mut Found) -> String {
    let low = text.to_ascii_lowercase();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'-' || c == b'_' || c >= 0x80;
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let rest = &low[i..];
        let begins = i == 0 || !word(low.as_bytes()[i - 1]);
        if rest.starts_with("/*") {
            i += rest.find("*/").map_or(rest.len(), |n| n + 2);
        } else if rest.starts_with("<!--") {
            i += 4;
        } else if rest.starts_with("-->") {
            i += 3;
        } else if rest.starts_with("@import") || rest.starts_with("@charset") || rest.starts_with("@namespace") {
            // To its end, which may be behind an address with a `;` in it.
            let mut open = None;
            let end = rest.char_indices().find(|(_, c)| match (open, c) {
                (None, '"' | '\'') => {
                    open = Some(*c);
                    false
                }
                (None, '(') => {
                    open = Some(')');
                    false
                }
                (Some(o), c) if o == *c => {
                    open = None;
                    false
                }
                (None, ';') => true,
                _ => false,
            });
            i += end.map_or(rest.len(), |(n, _)| n + 1);
        } else if rest.starts_with("@font-face") {
            i += rest.find('}').map_or(rest.len(), |n| n + 1);
        } else if begins && rest.starts_with("url(") {
            let inner = &text[i + 4..];
            let lead = inner.len() - inner.trim_start().len();
            let (address, used) = match inner.trim_start().chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let from = lead + 1;
                    let to = inner[from..].find(q).map_or(inner.len(), |n| from + n);
                    (&inner[from..to], inner[to..].find(')').map_or(inner.len(), |n| to + n + 1))
                }
                _ => {
                    let to = inner.find(')').unwrap_or(inner.len());
                    (inner[..to].trim(), (to + 1).min(inner.len()))
                }
            };
            match pictures.at(address, found) {
                Ok(Some(data)) => _ = write!(out, "url(\"{}\")", data.replace(['"', '\\', '\n'], "")),
                _ => out.push_str("none"),
            }
            i += 4 + used;
        } else if let Some(unit) = ["dvh", "svh", "lvh", "vh", "vmin", "vmax"]
            .iter()
            .find(|u| rest.starts_with(**u) && i > 0 && low.as_bytes()[i - 1].is_ascii_digit() && !rest.as_bytes().get(u.len()).is_some_and(|c| word(*c)))
        {
            // The frame is as tall as the mail, so a height in parts of the frame's would have no end: its width stands in.
            out.push_str("cqi");
            i += unit.len();
        } else {
            let c = text[i..].chars().next().unwrap_or(' ');
            if matches!(c, '"' | '\'') {
                // A text in quotes is copied as it is.
                let mut skip = false;
                let end = text[i + 1..].char_indices().find(|(_, x)| {
                    let was = skip;
                    skip = *x == '\\' && !was;
                    (*x == c && !was) || *x == '\n'
                });
                let to = end.map_or(text.len(), |(n, x)| i + 1 + n + x.len_utf8());
                out.push_str(&text[i..to]);
                i = to;
            } else {
                out.push(c);
                i += c.len_utf8();
            }
        }
    }
    out
}

/// Whether a picture is only there to be fetched: a dot, or hidden.
fn tells_only(node: &NodeRef<'_>) -> bool {
    let tiny = |v: &str| v.trim().trim_end_matches("px").parse::<f32>().is_ok_and(|n| n <= 2.0);
    if ["width", "height"].iter().any(|a| node.attr(a).is_some_and(|v| tiny(&v))) {
        return true;
    }
    let style = node.attr("style").map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    style.split(';').filter_map(|d| d.split_once(':')).any(|(name, value)| match name.trim() {
        "width" | "height" | "max-height" | "max-width" => tiny(value.trim_end_matches("!important").trim()),
        "display" => value.trim().starts_with("none"),
        _ => false,
    })
}

/// A mail's HTML with only a layout left of it, and its styles.
fn clean(html: &str, pictures: &Pictures<'_>, found: &mut Found) -> (String, String) {
    let doc = crate::web::page::taken_apart(html);
    let mut css = String::new();
    for node in doc.root().descendants() {
        if node.is_comment() || node.is_doctype() {
            node.remove_from_parent();
            continue;
        }
        if !node.is_element() {
            continue;
        }
        let Some(name) = node.node_name().map(|n| n.to_ascii_lowercase()) else { continue };
        if matches!(name.as_str(), "html" | "head") {
            continue;
        }
        if name == "style" {
            let own = styles(&node.text(), pictures, found);
            // A `}` too many would end what is wrapped around it: then its styles are for every width.
            match node.attr("media").map(|m| m.trim().to_string()).filter(|m| !m.is_empty() && !m.contains(['{', '}', ';', '<'])) {
                Some(media) if own.matches('{').count() == own.matches('}').count() => _ = writeln!(css, "@media {media} {{ {own} }}"),
                _ => _ = writeln!(css, "{own}"),
            }
        }
        if GONE.contains(&name.as_str()) {
            node.remove_from_parent();
            continue;
        }
        let picture = (name == "img").then(|| node.attr("src").unwrap_or_default().to_string());
        let link = matches!(name.as_str(), "a" | "area").then(|| node.attr("href").unwrap_or_default().to_string());
        let mut style = node.attr("style").map(|s| styles(&s, pictures, found)).unwrap_or_default();
        if let Some(behind) = node.attr("background")
            && let Ok(Some(data)) = pictures.at(&behind, found)
        {
            style = format!("background-image: url(\"{data}\"); {style}");
        }
        if name == "body" {
            // It becomes a part of the frame's page: what only a body can say is said as a style.
            for (attribute, property) in [("bgcolor", "background-color"), ("text", "color")] {
                if let Some(colour) = node.attr(attribute).filter(|c| c.chars().all(|c| c.is_ascii_alphanumeric() || c == '#')) {
                    style = format!("{property}: {colour}; {style}");
                }
            }
        }
        node.retain_attrs(ATTRIBUTES);
        if name == "img" {
            // By its name a picture would stand for what the frame's own script asks its page for (`document.body`).
            node.remove_attr("name");
        }
        if style.trim().is_empty() {
            node.remove_attr("style");
        } else {
            node.set_attr("style", &style);
        }
        if let Some(src) = picture {
            if on_the_internet(&src).is_some() && tells_only(&node) {
                found.trackers += 1;
                node.remove_from_parent();
                continue;
            }
            match pictures.at(&src, found) {
                Ok(Some(data)) => node.set_attr("src", &data),
                Ok(None) => {}
                Err(()) => node.set_attr("data-away", ""),
            }
        }
        if let Some(to) = link.map(|to| to.trim().to_string()).filter(|to| !to.is_empty()) {
            let low = to.to_ascii_lowercase();
            if low.starts_with('#') || low.starts_with("mailto:") || low.starts_with("tel:") {
                node.set_attr("data-to", &to);
                node.set_attr("href", "#");
            } else if let Some(address) = on_the_internet(&to) {
                node.set_attr("data-to", &address);
                node.set_attr("href", "#");
            }
        }
        if !KEPT.contains(&name.as_str()) {
            node.rename(if matches!(name.as_str(), "form" | "fieldset" | "legend" | "dialog" | "search" | "hgroup") { "div" } else { "span" });
        }
    }
    let html = match doc.body() {
        Some(body) => {
            body.rename("div");
            body.html().to_string()
        }
        None => String::new(),
    };
    (html, css)
}

/// An element that stands in a line of words, and ends none.
fn is_in_a_line(name: &str) -> bool {
    matches!(name, "a" | "b" | "i" | "u" | "em" | "strong" | "span" | "font" | "small" | "big" | "sub" | "sup" | "code" | "mark" | "s")
}

/// The words of a mail's layout, for the line a list shows. Also of a beginning that ends in the middle of it. Words that
/// are hidden count: senders write the line they want shown so.
pub(super) fn words(html: &str) -> String {
    // A beginning can end inside its styles, or inside an element.
    let whole = match (html.rfind('<'), html.rfind('>')) {
        (Some(open), close) if close.is_none_or(|c| c < open) => &html[..open],
        _ => html,
    };
    let doc = crate::web::page::taken_apart(whole);
    let mut out = String::new();
    let mut skip: Vec<_> = Vec::new();
    // Words in two different blocks (a paragraph, a cell) are not one word, also where the first block has just ended.
    let mut block = None;
    for node in doc.root().descendants() {
        if node.is_element() {
            let name = node.node_name().map(|n| n.to_ascii_lowercase()).unwrap_or_default();
            if GONE.contains(&name.as_str()) || name == "head" {
                skip.push(node.id);
            } else if !is_in_a_line(&name) {
                out.push('\n');
            }
        } else if node.is_text() {
            let above = node.ancestors(None);
            if above.iter().any(|a| skip.contains(&a.id)) {
                continue;
            }
            let of = above.iter().find(|a| !a.node_name().is_some_and(|n| is_in_a_line(&n.to_ascii_lowercase()))).map(|a| a.id);
            if of != block {
                out.push('\n');
                block = of;
            }
            out.push_str(&node.text());
        }
    }
    out
}

/// The frame a mail's own layout is drawn in (`/mail-frame`), with its own policy. Open: it holds nothing, and the window
/// that frames it is the one that is signed in.
pub fn frame() -> Response {
    let mut res = ([(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")], FRAME).into_response();
    let headers = res.headers_mut();
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(policy()));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    res
}

/// What that page may do, at the most. `allow-modals` is for the frame that prints, which asks as a window of the system does;
/// the one that is read in has it taken away by the window, and no script of the mail runs in either.
fn policy() -> &'static str {
    static POLICY: OnceLock<String> = OnceLock::new();
    POLICY.get_or_init(|| {
        use sha2::Digest;
        let script = FRAME.split_once("<script>").and_then(|(_, rest)| rest.split_once("</script>")).map_or("", |(script, _)| script);
        let mark = STANDARD.encode(sha2::Sha256::digest(script.as_bytes()));
        format!(
            "sandbox allow-scripts allow-modals; default-src 'none'; script-src 'sha256-{mark}'; style-src 'unsafe-inline'; img-src data:; form-action 'none'; base-uri 'none'; frame-ancestors 'self'"
        )
    })
}

impl Mail {
    /// A mail's own layout. `pictures`: the person asks for those on the internet, for this mail, now.
    pub async fn layout(&self, account_id: &str, at: impl Into<In<'_>>, uid: u32, pictures: bool) -> Result<Layout> {
        let at = at.into();
        let mail = self.open_message(account_id, at, uid).await?;
        let s = &mail.summary;
        let (html, sent): (String, String) = self
            .one(
                "SELECT html, pictures FROM email_layouts WHERE account = ?1 AND folder = ?2 AND uid_validity = ?3 AND uid = ?4 AND html != ''",
                rusqlite::params![s.account, s.folder, s.validity, s.uid as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?
            .ok_or_else(|| Error::NotFound("This message has no layout of its own: it is only text.".into()))?;
        let sender = addresses(&s.from).into_iter().next().unwrap_or_default().to_lowercase();
        let always = self.one("SELECT pictures FROM email_people WHERE address = ?1", [&sender], |r| r.get::<_, bool>(0))?.unwrap_or(false);
        let junk = self.one("SELECT 1 FROM email_folders WHERE account = ?1 AND name = ?2 AND role = 'junk'", [&s.account, &s.folder], |_| Ok(()))?.is_some();
        let loaded = pictures || (!junk && (always || self.setting::<bool>("email.pictures", false)));
        let sent: BTreeMap<String, String> = serde_json::from_str(&sent).unwrap_or_default();
        let first = {
            let (html, sent) = (html.clone(), sent.clone());
            tokio::task::spawn_blocking(move || cleaned(&html, &sent, &HashMap::new())).await.map_err(|e| Error::Other(e.to_string()))?
        };
        let (mut layout, found) = first;
        if loaded && !found.is_empty() {
            let fetched = self.pictures(found.iter().cloned().collect()).await?;
            (layout, _) = tokio::task::spawn_blocking(move || cleaned(&html, &sent, &fetched)).await.map_err(|e| Error::Other(e.to_string()))?;
        }
        layout.loaded = loaded;
        layout.always = always;
        Ok(layout)
    }

    /// Pictures of the internet, as `data:`: those kept from before, and the others fetched.
    async fn pictures(&self, wanted: Vec<String>) -> Result<HashMap<String, String>> {
        let mut out = HashMap::new();
        let mut missing = Vec::new();
        let mut room = PICTURES_TOGETHER;
        for address in wanted.into_iter().take(MOST_PICTURES) {
            match self.one("SELECT kind, bytes FROM email_pictures WHERE address = ?1", [&address], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)))? {
                Some((kind, bytes)) => {
                    room = room.saturating_sub(bytes.len());
                    out.insert(address, format!("data:{kind};base64,{}", STANDARD.encode(bytes)));
                }
                None => missing.push(address),
            }
        }
        let until = tokio::time::Instant::now() + FETCHED_IN;
        let mut coming = futures_util::stream::iter(missing.into_iter().map(|address| async {
            let came = self.picture(&address).await;
            (address, came)
        }))
        .buffer_unordered(6);
        while let Ok(Some((address, came))) = tokio::time::timeout_at(until, coming.next()).await {
            let (kind, bytes) = match came {
                Ok(came) => came,
                Err(e) => {
                    tracing::debug!("A picture of a mail could not be fetched: {e}");
                    continue;
                }
            };
            if bytes.len() > room {
                break;
            }
            room -= bytes.len();
            self.db.with(|c| c.execute("INSERT OR REPLACE INTO email_pictures (address, kind, bytes, kept_at) VALUES (?1, ?2, ?3, ?4)", rusqlite::params![address, kind, bytes, now_ms()]))?;
            out.insert(address, format!("data:{kind};base64,{}", STANDARD.encode(bytes)));
        }
        drop(coming);
        self.forget_old_pictures()?;
        Ok(out)
    }

    fn forget_old_pictures(&self) -> Result<()> {
        self.db.with(|c| {
            c.execute("DELETE FROM email_pictures WHERE kept_at < ?1", [now_ms() - KEPT_FOR])?;
            c.execute(
                "DELETE FROM email_pictures WHERE address IN (SELECT address FROM (SELECT address, sum(length(bytes)) OVER (ORDER BY kept_at DESC, address) AS so_far FROM email_pictures) WHERE so_far > ?1)",
                [KEPT_BYTES],
            )
        })?;
        Ok(())
    }

    /// Fetches one picture: from a public address only, at every redirect, with nothing said of the person.
    async fn picture(&self, address: &str) -> std::result::Result<(&'static str, Vec<u8>), String> {
        let url = outside(address)?;
        let mut res = http().get(url).header(header::ACCEPT, "image/*").send().await.map_err(|e| e.to_string())?;
        if !res.status().is_success() {
            return Err(format!("it answered {}", res.status()));
        }
        let mut bytes = Vec::new();
        while let Some(some) = res.chunk().await.map_err(|e| e.to_string())? {
            bytes.extend_from_slice(&some);
            if bytes.len() > LARGEST_PICTURE {
                return Err("it is too large".into());
            }
        }
        let kind = picture_kind(&bytes).ok_or("it is not a picture")?;
        Ok((kind, bytes))
    }
}

/// An address a mail names, when it is on the public internet.
pub(super) fn outside(address: &str) -> std::result::Result<url::Url, String> {
    let url = guard::address(address)?;
    // A test's own server is on this computer.
    if guard::is_local(&url) && !(cfg!(test) && url.host_str() == Some("127.0.0.1")) {
        return Err(format!("{} {}", url.host_str().unwrap_or_default(), guard::NOT_PUBLIC));
    }
    Ok(url)
}

/// What Demido asks an address in a mail with: no cookies, no word of where it was found, and public addresses only, after
/// each redirect too.
pub(super) fn http() -> &'static reqwest::Client {
    static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
    HTTP.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(crate::web::name())
            .connect_timeout(Duration::from_secs(8))
            .timeout(FETCHED_IN)
            .referer(false)
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                let next = attempt.url();
                let fine = attempt.previous().len() < 5 && matches!(next.scheme(), "http" | "https") && next.username().is_empty() && next.password().is_none() && !guard::is_local(next);
                if fine { attempt.follow() } else { attempt.error("a redirect was not followed") }
            }))
            .dns_resolver(std::sync::Arc::new(guard::PublicOnly))
            .build()
            .expect("a client can be made")
    })
}

/// A mail's layout, and what it names of the internet.
fn cleaned(html: &str, sent: &BTreeMap<String, String>, fetched: &HashMap<String, String>) -> (Layout, BTreeSet<String>) {
    let mut found = Found::default();
    let (html, css) = clean(html, &Pictures { sent, fetched }, &mut found);
    let away: Vec<&String> = found.remote.iter().filter(|a| !fetched.contains_key(*a)).collect();
    let mut sites: Vec<String> = away.iter().filter_map(|a| url::Url::parse(a).ok()?.host_str().map(str::to_string)).collect();
    sites.sort();
    sites.dedup();
    let layout = Layout { html, css, away: away.len(), sites, trackers: found.trackers, loaded: false, always: false };
    (layout, found.remote)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(html: &str) -> Layout {
        let sent = BTreeMap::from([("logo@x".to_string(), "data:image/png;base64,AAAA".to_string())]);
        cleaned(html, &sent, &HashMap::new()).0
    }

    /// Safety: nothing that runs, loads or sends is left of a mail.
    #[test]
    fn a_mail_is_left_with_nothing_but_its_layout() {
        let mail = shown(
            "<html><head><meta http-equiv=refresh content='0;url=http://e.example'><base href='http://e.example/'><link rel=stylesheet href='http://e.example/a.css'><title>t</title>
             <style>@import url('http://e.example/i.css;x'); @font-face { font-family: x; src: url(http://e.example/f.woff) } p { color: red; background: #fff URL( 'http://e.example/b.png' ) no-repeat } .full { min-height: 100vh }</style></head>
             <body bgcolor='#eeeeee' onload='run()' background='http://e.example/bg.png'>
             <p onclick='run()' class=big style='color:blue;background:url(http://e.example/c.png)' data-x=1>Hello <b>you</b></p>
             <script>run()</script><noscript><p>x</p></noscript><iframe srcdoc='<script>run()</script>'></iframe><object data=x></object><embed src=x><svg onload='run()'><a xlink:href='javascript:run()'>s</a></svg><math><mtext></mtext></math>
             <form action='http://e.example/take'><input name=password><button formaction='javascript:run()'>Send</button></form><video src=x poster=http://e.example/p.png></video>
             <a href='javascript:run()'>bad</a> <a href=' https://ok.example/a b?q=1 ' target=_top ping=http://e.example>good</a> <a href='mailto:a@b.c'>write</a> <a href='#part'>down</a> <a href='file:///etc/passwd'>file</a>
             <img src='http://e.example/o.gif' width=1 height=1><img src='cid:Logo@X' srcset='http://e.example/2x.png 2x' onerror='run()' alt=Logo><img src='//cdn.example/pic.png' width=300 alt='A picture'><img src='data:text/html,x'><o:p>word</o:p>
             <template><img src=http://e.example/t.png></template><!-- [if mso]><p>office</p><![endif]--></body></html>",
        );
        let all = format!("{}{}", mail.html, mail.css).to_lowercase();
        for bad in [
            "run()",
            "<script",
            "<iframe",
            "<object",
            "<embed",
            "<svg",
            "<math",
            "<form",
            "<input",
            "<button",
            "<video",
            "<meta",
            "<base",
            "<link",
            "<template",
            "<noscript",
            "javascript:",
            "file:",
            "onload",
            "onclick",
            "onerror",
            "e.example",
            "srcset",
            "ping",
            "target",
            "@import",
            "@font-face",
            "office",
            "data-x",
            "text/html",
        ] {
            assert!(!all.contains(bad), "{bad} is still in it: {all}");
        }
        for good in [
            "hello <b>you</b>",
            "class=\"big\"",
            "color:blue",
            "background-color: #eeeeee",
            "data-to=\"https://ok.example/a%20b?q=1\"",
            "data-to=\"mailto:a@b.c\"",
            "data-to=\"#part\"",
            "src=\"data:image/png;base64,aaaa\"",
            "alt=\"a picture\"",
            "data-away",
            "<span>word</span>",
            ">send</span>",
            "color: red",
            "min-height: 100cqi",
        ] {
            assert!(all.contains(good), "{good} is not in it: {all}");
        }
        assert_eq!((mail.away, mail.trackers), (4, 1), "{:?}", mail.sites);
        assert_eq!(mail.sites, ["cdn.example", "e.example"]);
    }

    /// A page has its named pictures among its own properties, before those it is born with: `<img name="body">` is
    /// `document.body` from then on. A place in the mail that is only named stays one.
    #[test]
    fn no_picture_stands_for_a_part_of_the_frame() {
        let said = shown("<a name=top>Top</a><img name=body src='data:image/png;base64,AA=='><IMG NAME='createElement'><p>Hello");
        assert!(!said.html.contains("body") && !said.html.contains("createElement"), "{}", said.html);
        assert!(said.html.contains("name=\"top\""), "{}", said.html);
    }

    #[test]
    fn styles_keep_their_words_and_lose_what_they_load() {
        let (sent, fetched) = (BTreeMap::new(), HashMap::from([("https://x.example/a.png".to_string(), "data:image/png;base64,BBBB".to_string())]));
        let mut found = Found::default();
        let mut of = |text: &str| styles(text, &Pictures { sent: &sent, fetched: &fetched }, &mut found);
        assert_eq!(of("a{content:'url(x) /* no */ \\' }'}"), "a{content:'url(x) /* no */ \\' }'}");
        assert_eq!(of("b{background:url(\"https://x.example/a.png\") red}"), "b{background:url(\"data:image/png;base64,BBBB\") red}");
        assert_eq!(of("c{background:url(https://x.example/other.png"), "c{background:none", "an end that never comes");
        assert_eq!(of("<!-- d{height:50vh;width:10vw}/* x */ -->"), " d{height:50cqi;width:10vw} ");
        assert_eq!(of("e{font-family:\"Größe\"}"), "e{font-family:\"Größe\"}");
        assert_eq!(found.remote.len(), 2);
    }

    #[test]
    fn a_mail_s_styles_for_a_width_stay_for_that_width() {
        let mail = shown("<style media='screen and (max-width: 600px)'>p{color:red}</style><style media='x'>p{}} body{display:none}</style><p>Hi</p>");
        assert!(mail.css.contains("@media screen and (max-width: 600px) { p{color:red} }"), "{}", mail.css);
        assert!(!mail.css.contains("@media x"), "one that does not close what it opened is not wrapped: {}", mail.css);
    }

    #[test]
    fn the_words_of_a_layout_are_read_without_its_styles() {
        assert_eq!(
            words("<style>p{color:red}</style><div style='display:none'>In short</div><p>Hello <b>you</b></p><td>there<a hre").split_whitespace().collect::<Vec<_>>(),
            ["In", "short", "Hello", "you", "there"]
        );
        assert_eq!(words("<html><head><style>p{color:").trim(), "");
    }

    /// Safety: the frame runs one script, its own, and loads nothing.
    #[test]
    fn the_frame_runs_its_own_script_and_loads_nothing() {
        let p = policy();
        let of = |name: &str| p.split(';').map(str::trim).find(|d| d.starts_with(name)).unwrap_or_default().to_string();
        assert!(of("script-src").starts_with("script-src 'sha256-") && !p.contains("unsafe-eval") && !of("script-src").contains("unsafe-inline"), "{p}");
        assert_eq!(
            (of("sandbox").as_str(), of("default-src").as_str(), of("img-src").as_str(), of("frame-ancestors").as_str()),
            ("sandbox allow-scripts allow-modals", "default-src 'none'", "img-src data:", "frame-ancestors 'self'")
        );
        assert!(!p.contains("http") && !p.contains('*') && !p.contains("connect-src") && !p.contains("allow-same-origin"), "{p}");
        assert_eq!(FRAME.matches("<script").count(), 1);
        let res = frame();
        assert_eq!(res.headers()[header::CONTENT_SECURITY_POLICY], p);
    }
}
