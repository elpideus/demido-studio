//! A page taken along (DECISIONS Z32): as a PDF, to keep or to print, and as a picture of all of it.
//!
//! Both are made by the browser itself. Nothing in what comes of it runs: a PDF the browser wrote has no script of the
//! page's in it, and it is handed over as a file, never as a page of Demido's.

use base64::Engine as _;
use serde_json::{Value, json};
use url::Url;

use super::{Browser, Page, icons};

/// The largest PDF that is made.
const PDF_AT_MOST: usize = 256 * 1024 * 1024;
/// The most of a page that is in its picture, in the picture's own pixels: more is more than the browser draws at once,
/// or a computer holds.
const HIGH_AT_MOST: f64 = 16_000.0;
const DOTS_AT_MOST: f64 = 64_000_000.0;

/// A page as a file.
#[derive(Debug)]
pub struct Paper {
    pub name: String,
    pub bytes: Vec<u8>,
    /// The page goes on below what is in the picture.
    pub cut: bool,
}

/// A name for a file of a page: its title, or its site when it has none, without what a name may not have on any system,
/// and nothing that makes it look like another kind of file than it is.
fn file_name(title: &str, address: &str, ending: &str) -> String {
    let tidy = |s: &str| {
        let plain: String =
            s.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') { ' ' } else { c }).collect();
        let short: String = plain.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
        short.trim_matches(['.', ' ']).to_string()
    };
    let host = || Url::parse(address).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string())).unwrap_or_default();
    let name = [tidy(title), tidy(&host()), "Page".into()].into_iter().find(|n| !n.is_empty()).unwrap_or_default();
    // Names Windows keeps for itself.
    let reserved = ["con", "prn", "aux", "nul"].contains(&name.to_lowercase().as_str()) || (name.len() == 4 && ["com", "lpt"].iter().any(|r| name.to_lowercase().starts_with(r)));
    format!("{}{name}.{ending}", if reserved { "Page " } else { "" })
}

impl Browser {
    /// The page in front of a place, to be taken along; and its name as a file.
    async fn to_take(&self, owner: &str, ending: &str) -> Result<(Page, String, f64), String> {
        let page = self.page_of(owner).await.map_err(|_| "no page is open there")?;
        if page.record.with(&page.id, |j| j.boxes.open().is_some()) {
            return Err("the page asks something first: answer it".into());
        }
        let mut all = self.running.lock().await;
        let tab = Self::tab_with(&mut all, owner, &page.id).ok_or("no page is open there")?;
        if super::blank_address(&tab.address) {
            return Err("there is no page in this tab yet".into());
        }
        let (name, zoom) = (file_name(&tab.title, &tab.address, ending), tab.zoom);
        Ok((page, name, zoom))
    }

    /// The page in front of a place as a PDF, as it prints itself. `letter`: on North America's paper, not on A4.
    pub async fn pdf(&self, owner: &str, letter: bool, landscape: bool) -> Result<Paper, String> {
        let (page, name, _) = self.to_take(owner, "pdf").await?;
        // In inches.
        let (across, high) = if letter { (8.5, 11.0) } else { (8.27, 11.69) };
        let asked = json!({ "landscape": landscape, "paperWidth": across, "paperHeight": high, "printBackground": false, "preferCSSPageSize": true, "transferMode": "ReturnAsStream" });
        let made = page.cdp.call("Page.printToPDF", asked, Some(&page.id)).await.map_err(|why| format!("the page could not be put on paper ({why})"))?;
        let handle = made.get("stream").and_then(Value::as_str).ok_or("the page could not be put on paper")?;
        let bytes = icons::read_stream(&page.cdp, &page.id, handle, PDF_AT_MOST).await.ok_or("the page is too long to put on paper")?;
        Ok(Paper { name, bytes, cut: false })
    }

    /// A picture of the whole page in front of a place, not only of what is seen of it.
    pub async fn whole_picture(&self, owner: &str) -> Result<Paper, String> {
        let (page, name, zoom) = self.to_take(owner, "png").await?;
        let laid_out = page.cdp.call("Page.getLayoutMetrics", json!({}), Some(&page.id)).await.map_err(|why| format!("no picture could be taken ({why})"))?;
        let size = |k: &str| laid_out.pointer(&format!("/cssContentSize/{k}")).and_then(Value::as_f64).unwrap_or(0.0);
        let (across, all) = (size("width").clamp(1.0, 8_000.0), size("height").max(1.0));
        let high = all.min(HIGH_AT_MOST / zoom).min(DOTS_AT_MOST / (across * zoom * zoom)).floor().max(1.0);
        let asked = json!({ "format": "png", "captureBeyondViewport": true, "clip": { "x": 0, "y": 0, "width": across, "height": high, "scale": 1 } });
        let taken = page.cdp.call("Page.captureScreenshot", asked, Some(&page.id)).await.map_err(|why| format!("no picture could be taken ({why})"))?;
        let bytes =
            base64::engine::general_purpose::STANDARD.decode(taken.get("data").and_then(Value::as_str).unwrap_or_default()).ok().filter(|b| !b.is_empty()).ok_or("no picture could be taken")?;
        Ok(Paper { name, bytes, cut: high < all.floor() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_makes_a_name_that_is_only_a_name() {
        for (title, address, name) in [
            ("Herons: a guide", "https://example.org/", "Herons a guide.pdf"),
            ("../../.bashrc", "https://example.org/", "bashrc.pdf"),
            ("C:\\Windows\\win.ini", "https://example.org/", "C Windows win.ini.pdf"),
            ("invoice\u{202e}fdp.exe", "https://example.org/", "invoice fdp.exe.pdf"),
            (" \n\u{200b} ", "https://www.example.org/x", "example.org.pdf"),
            ("", "nothing", "Page.pdf"),
            ("NUL", "https://example.org/", "Page NUL.pdf"),
            ("日本の鳥", "https://example.org/", "日本の鳥.pdf"),
        ] {
            assert_eq!(file_name(title, address, "pdf"), name);
        }
        assert_eq!(file_name(&"a".repeat(500), "", "png").len(), 84);
    }
}
