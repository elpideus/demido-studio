//! What a site has kept in the set of sign-ins a tab is in, and clearing it (DECISIONS Z32); and what the tab in front did,
//! for the person.

use serde::Serialize;
use serde_json::{Value, json};
use url::Url;
use utoipa::ToSchema;

use super::journal::PageLog;
use super::{Browser, Page, kept};

/// What is known of the site in front.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = SiteInformation)]
pub struct Site {
    /// Its host.
    pub site: String,
    /// It is reached so that nobody on the way can read or change what is sent.
    pub private: bool,
    /// The cookies it has here, its sign-in among them.
    pub cookies: usize,
    /// What it stored here besides, in bytes.
    pub stored: u64,
    /// How many of its pages the person was on, in all their sets of sign-ins.
    pub visited: i64,
}

impl Browser {
    /// The page in front of a place, and its address, of the web.
    async fn site_in_front(&self, owner: &str) -> Result<(Page, Url), String> {
        let page = self.page_of(owner).await.map_err(|_| "no page is open there")?;
        let mut all = self.running.lock().await;
        let address = Self::tab_with(&mut all, owner, &page.id).map(|t| t.address.clone()).unwrap_or_default();
        Ok((page, kept::page_of(&address).ok_or("there is no page of a site in this tab")?))
    }

    /// The site's cookies, those it shares with the sites beside it (`.example.org`) too.
    async fn cookies_of(page: &Page, url: &Url) -> Vec<Value> {
        let got = page.cdp.call("Network.getCookies", json!({ "urls": [url.as_str(), format!("{}/", url.origin().ascii_serialization())] }), Some(&page.id)).await;
        got.ok().and_then(|mut v| v.get_mut("cookies").map(Value::take)).and_then(|v| if let Value::Array(all) = v { Some(all) } else { None }).unwrap_or_default()
    }

    /// What the site in front of a place has kept.
    pub async fn site(&self, owner: &str) -> Result<Site, String> {
        let (page, url) = self.site_in_front(owner).await?;
        let cookies = Self::cookies_of(&page, &url).await.len();
        let used = page.cdp.call("Storage.getUsageAndQuota", json!({ "origin": url.origin().ascii_serialization() }), Some(&page.id)).await;
        let site = kept::site_of(&url);
        let visited = self.kept.as_ref().and_then(|k| k.visits_of(&site).ok()).unwrap_or(0);
        Ok(Site { private: url.scheme() == "https", cookies, stored: used.ok().and_then(|v| v.get("usage").and_then(Value::as_f64)).unwrap_or(0.0) as u64, visited, site })
    }

    /// Clears what the site in front of a place has kept: its cookies and all it stored. That signs the person out of it,
    /// and every session that uses the same sign-ins. The page is loaded again.
    pub async fn clear_site(&self, owner: &str) -> Result<Site, String> {
        let (page, url) = self.site_in_front(owner).await?;
        for c in Self::cookies_of(&page, &url).await {
            let mut which = json!({ "name": c.get("name"), "domain": c.get("domain"), "path": c.get("path") });
            if let Some(key) = c.get("partitionKey").filter(|k| !k.is_null()) {
                which["partitionKey"] = key.clone();
            }
            let _ = page.cdp.call("Network.deleteCookies", which, Some(&page.id)).await;
        }
        page.cdp
            .call("Storage.clearDataForOrigin", json!({ "origin": url.origin().ascii_serialization(), "storageTypes": "all" }), Some(&page.id))
            .await
            .map_err(|why| format!("the site could not be cleared ({why})"))?;
        let left = self.site(owner).await?;
        if !super::follow::is_private(owner) {
            let _ = self.events.append("browser.site_cleared", None, json!({ "site": left.site, "profile": self.profile_of(owner) }));
        }
        // What it still holds in the page would be written again by it.
        let _ = tokio::time::timeout(std::time::Duration::from_secs(1), page.cdp.call("Page.reload", json!({}), Some(&page.id))).await;
        Ok(left)
    }

    /// What the tab in front did. `console`: its console too, from now on (some sites' scripts can tell when it is heard).
    pub async fn log_for_the_person(&self, owner: &str, console: bool) -> Result<PageLog, String> {
        let page = self.page_of(owner).await.map_err(|_| "no page is open there")?;
        if console {
            Self::hear_console(&page).await;
        }
        Ok(page.record.log_of(&page.id))
    }

    /// Hears a tab's console from now on. Whether it was not heard before.
    pub(super) async fn hear_console(page: &Page) -> bool {
        let first = page.record.with(&page.id, |j| !std::mem::replace(&mut j.console, true));
        if first {
            let _ = page.cdp.call("Runtime.enable", json!({}), Some(&page.id)).await;
            // What the console kept before is said again as it is turned on.
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        }
        first
    }
}
