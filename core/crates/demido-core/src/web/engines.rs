//! Search engines' own result pages, read as a browser reads them (DECISIONS N24, the owner's direction of
//! 2026-12-11: Demido's own version of sharp-search's search, with no server). Bing, Yahoo and Brave are asked at
//! once, each under Safari's own handshake (`Through::Safari`), and their results are merged: a page more than one
//! of them found, or found high, comes first.
//!
//! Each page gives its results in its own way, read here by code:
//! - **Bing** links each result through its own click address (`/ck/a?…&u=a1…`), whose `u` holds the result's
//!   address in base64. It is read from there; nothing is asked of Bing for it.
//! - **Yahoo** links each result through `r.search.yahoo.com/…/RU=<address>/RK=…`: read from there.
//! - **Brave** gives each result's title, description, site and the path of the page as its breadcrumbs, and links
//!   it through `/go/v1/<token>`, an ordinary redirect to the result. A result Bing or Yahoo also found is known by
//!   its site and path; only one found by Brave alone, and kept in the list, has its link followed (one request
//!   each, as pressing it would).
//!
//! Measured on 2026-12-11 (research note 60): under Safari's handshake Bing, Yahoo and Brave answer with results
//! for the whole search; under a plain client Brave refuses (429). Google answers with a page that needs its
//! scripts, and DuckDuckGo with a puzzle for a person, which Demido does not try.

use dom_smoothie::dom_query::Document;
use url::Url;

/// One result as an engine's page gives it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Listed {
    pub title: String,
    /// Where it leads, when the page says it plainly (or in a form read by code).
    pub address: Option<String>,
    pub about: String,
    /// Brave's: the link that redirects to it, and the site and breadcrumbs it shows.
    pub go: Option<String>,
    pub site: String,
    pub crumbs: Vec<String>,
}

/// Text with its tags and the page's escapes taken out, on one line.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for c in text.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&#x27;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A snippet without the engine's own link at its end ("Read more", Bing's and Yahoo's): not what the page says.
fn without_read_more(about: String) -> String {
    match about.strip_suffix("Read more") {
        Some(rest) => format!("{}…", rest.trim_end().trim_end_matches('…').trim_end()),
        None => about,
    }
}

/// The address inside one of Bing's click addresses: `u=a1` then the address in base64 (URL-safe, unpadded).
pub(super) fn from_bing_link(link: &str) -> Option<String> {
    let url = Url::parse(link).or_else(|_| Url::parse("https://www.bing.com").and_then(|b| b.join(link))).ok()?;
    if !url.path().starts_with("/ck/") {
        return matches!(url.scheme(), "http" | "https").then(|| url.to_string()).filter(|_| !url.host_str().is_some_and(|h| h.ends_with("bing.com")));
    }
    let u = url.query_pairs().find(|(k, _)| k == "u").map(|(_, v)| v.into_owned())?;
    let coded = u.strip_prefix("a1")?;
    use base64::Engine;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(coded.trim_end_matches('=')).ok()?;
    let address = String::from_utf8(bytes).ok()?;
    address.starts_with("http").then_some(address)
}

/// The address inside one of Yahoo's: what follows `/RU=`, up to `/RK=`, written with `%` escapes.
pub(super) fn from_yahoo_link(link: &str) -> Option<String> {
    let Some((_, rest)) = link.split_once("/RU=") else {
        return (link.starts_with("http") && !link.contains("yahoo.com")).then(|| link.to_string());
    };
    let coded = rest.split("/RK=").next()?.split("/RS=").next()?;
    let address = percent_encoding::percent_decode_str(coded).decode_utf8().ok()?.into_owned();
    address.starts_with("http").then_some(address)
}

/// Bing's results: each `li.b_algo`, its title's link and the first line of text under it.
pub(super) fn bing(html: &str) -> Vec<Listed> {
    let doc = Document::from(html);
    let mut found = Vec::new();
    for item in doc.select("li.b_algo").iter() {
        let link = item.select("h2 a");
        let title = plain(&link.text());
        let Some(address) = link.attr("href").and_then(|h| from_bing_link(&h)) else { continue };
        let about = without_read_more(item.select(".b_caption p, p").iter().map(|p| plain(&p.text())).find(|t| !t.is_empty()).unwrap_or_default());
        if !title.is_empty() {
            found.push(Listed { title, address: Some(address), about, go: None, site: String::new(), crumbs: Vec::new() });
        }
    }
    found
}

/// Yahoo's results: each `div.algo`, its title's link and the text under it.
pub(super) fn yahoo(html: &str) -> Vec<Listed> {
    let doc = Document::from(html);
    let mut found = Vec::new();
    for item in doc.select("div.algo").iter() {
        let link = item.select(".compTitle a");
        let Some(address) = link.attr("href").and_then(|h| from_yahoo_link(&h)) else { continue };
        let heading = item.select(".compTitle h3");
        let title = plain(&if heading.length() > 0 { heading.text() } else { link.text() });
        let about = without_read_more(plain(&item.select(".compText").text()));
        if !title.is_empty() {
            found.push(Listed { title, address: Some(address), about, go: None, site: String::new(), crumbs: Vec::new() });
        }
    }
    found
}

/// A string in the page's own data, from its opening quote: its text with the data's escapes read, and where it
/// ends.
fn js_string(s: &str, from: usize) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    if bytes.get(from) != Some(&b'"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = s[from + 1..].char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, from + 1 + i + 1)),
            '\\' => match chars.next()?.1 {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'u' => {
                    let hex: String = (0..4).filter_map(|_| chars.next().map(|(_, c)| c)).collect();
                    out.push(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap_or('\u{fffd}'));
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

/// The value of `key:"…"` in a piece of the page's data.
fn field(record: &str, key: &str) -> Option<String> {
    let at = record.find(&format!("{key}:\""))?;
    js_string(record, at + key.len() + 1).map(|(text, _)| text)
}

/// Brave's results: the records of its page's data whose type is `search_result`, in order.
pub(super) fn brave(html: &str) -> Vec<Listed> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = html[from..].find("{title:\"").map(|i| from + i) {
        let Some((title, after_title)) = js_string(html, at + "{title:".len()) else { break };
        from = after_title;
        let rest = &html[after_title..];
        // Its own record ends where its type is said.
        let Some(type_at) = rest.find("type:\"") else { break };
        let record = &rest[..type_at];
        let kind = js_string(rest, type_at + "type:".len()).map(|(k, _)| k).unwrap_or_default();
        if kind != "search_result" || !rest.starts_with(",url:\"") {
            continue;
        }
        let Some(link) = field(rest, "url") else { continue };
        let description = field(record, "description").unwrap_or_default();
        let site = field(&rest[type_at..], "hostname").unwrap_or_default();
        let crumbs: Vec<String> = field(&rest[type_at..], "path").unwrap_or_default().split('›').map(str::trim).filter(|c| !c.is_empty()).map(str::to_string).collect();
        let (address, go) = if link.starts_with("http") { (Some(link), None) } else { (None, Some(link)) };
        found.push(Listed { title: plain(&title), address, about: plain(&description), go, site, crumbs });
    }
    found
}

/// Whether a result Brave gave by its site and breadcrumbs is the page at an address another engine gave.
pub(super) fn same_page(listed: &Listed, address: &str) -> bool {
    let Ok(url) = Url::parse(address) else { return false };
    let host = url.host_str().unwrap_or_default().trim_start_matches("www.");
    if listed.site.is_empty() || host != listed.site.trim_start_matches("www.") {
        return false;
    }
    let path: Vec<String> = url.path_segments().map(|s| s.filter(|p| !p.is_empty()).map(|p| percent_encoding::percent_decode_str(p).decode_utf8_lossy().to_lowercase()).collect()).unwrap_or_default();
    let crumbs: Vec<String> = listed.crumbs.iter().map(|c| c.to_lowercase()).collect();
    // Brave shortens a long path's breadcrumbs: what it shows must be the path's last parts, in order.
    !crumbs.is_empty() && path.len() >= crumbs.len() && path[path.len() - crumbs.len()..] == crumbs[..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bings_and_yahoos_links_lead_where_their_address_says() {
        // "https://example.org/herons/" in URL-safe base64, after Bing's "a1".
        let bing = "https://www.bing.com/ck/a?!&&p=abc&u=a1aHR0cHM6Ly9leGFtcGxlLm9yZy9oZXJvbnMv&ntb=1";
        assert_eq!(from_bing_link(bing).as_deref(), Some("https://example.org/herons/"));
        assert_eq!(from_bing_link("/ck/a?u=a1aHR0cHM6Ly9leGFtcGxlLm9yZy9oZXJvbnMv").as_deref(), Some("https://example.org/herons/"));
        assert_eq!(from_bing_link("https://www.bing.com/ck/a?u=zz"), None);
        assert_eq!(from_bing_link("https://example.org/plain").as_deref(), Some("https://example.org/plain"));
        let yahoo = "https://r.search.yahoo.com/_ylt=A2R;_ylu=Y29s/RV=2/RE=1798186935/RO=10/RU=https%3a%2f%2fiere.org%2fwhat-is-the-lifespan-of-herons%2f/RK=2/RS=TcHu-";
        assert_eq!(from_yahoo_link(yahoo).as_deref(), Some("https://iere.org/what-is-the-lifespan-of-herons/"));
        assert_eq!(from_yahoo_link("https://search.yahoo.com/more"), None);
    }

    #[test]
    fn each_engines_page_is_read_for_its_results() {
        let bing = r#"<ol id="b_results"><li class="b_algo"><h2><a href="https://www.bing.com/ck/a?!&amp;&amp;p=1&amp;u=a1aHR0cHM6Ly9leGFtcGxlLm9yZy9oZXJvbnMv&amp;ntb=1">Grey heron - <strong>Facts</strong></a></h2><div class="b_caption"><p class="b_lineclamp2">Grey herons live <strong>about five</strong> years …<a class="b_algoReadMore" href="x">Read more</a></p></div></li>
            <li class="b_ad"><h2><a href="https://ads.example/">An advert</a></h2></li></ol>"#;
        let found = super::bing(bing);
        assert_eq!(found.len(), 1, "an advert is not a result");
        assert_eq!((found[0].title.as_str(), found[0].address.as_deref(), found[0].about.as_str()), ("Grey heron - Facts", Some("https://example.org/herons/"), "Grey herons live about five years…"));

        let yahoo = r#"<li><div class="dd algo algo-sr"><div class="compTitle options-toggle"><a href="https://r.search.yahoo.com/_ylt=x/RV=2/RE=1/RO=10/RU=https%3a%2f%2fiere.org%2fherons%2f/RK=2/RS=y-"><span>iere.org</span><h3 class="title"><span>What is the lifespan of herons?</span></h3></a></div><div class="compText aAbs"><p><span class="fc-smoke">Dec 5, 2025 · </span> Can live <b>15-25</b> years …<a href="x">Read more</a></p></div></div></li>"#;
        let found = super::yahoo(yahoo);
        assert_eq!(
            (found[0].title.as_str(), found[0].address.as_deref(), found[0].about.as_str()),
            ("What is the lifespan of herons?", Some("https://iere.org/herons/"), "Dec 5, 2025 · Can live 15-25 years…")
        );

        let brave = r#"data:[{title:"Grey heron / Facts",url:"/go/v1/AbW3Y-token",is_source_local:false,description:"<strong>The lifespan</strong> is &amp; about five years.",page_age:void 0,profile:{name:"A-Z"},language:"en",type:"search_result",subtype:"generic",meta_url:{scheme:"https",netloc:"a-z-animals.com",hostname:"a-z-animals.com",favicon:"x",path:"› animals  › grey-heron"},thumbnail:void 0},{title:"A video",url:"https://www.youtube.com/watch?v=1",description:"x",type:"graph"}]"#;
        let found = super::brave(brave);
        assert_eq!(found.len(), 1, "only search results: {found:?}");
        assert_eq!(found[0].title, "Grey heron / Facts");
        assert_eq!((found[0].address.as_deref(), found[0].go.as_deref()), (None, Some("/go/v1/AbW3Y-token")));
        assert_eq!(found[0].about, "The lifespan is & about five years.");
        assert_eq!((found[0].site.as_str(), found[0].crumbs.clone()), ("a-z-animals.com", vec!["animals".to_string(), "grey-heron".to_string()]));
        assert!(same_page(&found[0], "https://a-z-animals.com/animals/grey-heron/"));
        assert!(same_page(&found[0], "https://www.a-z-animals.com/en/animals/grey-heron"));
        assert!(!same_page(&found[0], "https://a-z-animals.com/animals/egret/"));
        assert!(!same_page(&found[0], "https://other.example/animals/grey-heron/"));
    }
}
