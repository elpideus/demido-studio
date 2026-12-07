//! Themes and the models (DECISIONS I7): a theme looked at by a model, from the warning about its CSS or when a model
//! installs it, and a theme a model was asked to install, found where it said.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::{Map, Value, json};

use super::Chat;
use crate::Result;
use crate::sessions::Session;
use crate::themes::audit::{self, Audit};

/// The largest theme file read: a theme with all the CSS it may hold, and room to spare.
const LARGEST_FILE: u64 = 256 * 1024;

impl Chat {
    /// The same, keeping the themes the person adds, so that a model can add one (DECISIONS I7).
    pub fn with_themes(mut self, themes: Arc<crate::themes::Themes>) -> Self {
        self.themes = Some(themes);
        self
    }

    pub(crate) fn themes(&self) -> Option<&Arc<crate::themes::Themes>> {
        self.themes.as_ref()
    }

    /// The same, keeping the pictures the person adds as wallpapers, so that a model can set one (DECISIONS I12).
    pub fn with_wallpapers(mut self, wallpapers: Arc<crate::wallpaper::Pictures>) -> Self {
        self.wallpapers = Some(wallpapers);
        self
    }

    /// The wallpaper a model asked for (`set_wallpaper`), made ready: one of Demido's own, a gradient, a colour, the
    /// system's, or a picture, fetched from an address the person gave or a page showed, or copied from the session's
    /// folder, and kept among the person's pictures. The setting's value, and how to say it.
    pub(crate) async fn wallpaper_for(&self, session: &Session, written: &str, given_addresses: &[String]) -> std::result::Result<(String, String), String> {
        use crate::wallpaper::Asked;
        let pictures = self.wallpapers.as_ref().ok_or("wallpapers cannot be set from here")?;
        match crate::wallpaper::asked(written)? {
            Asked::Set(value, said) => Ok((value, said)),
            Asked::Address(address) => {
                // An address can carry text away: only one the person gave, or a page showed, is read.
                let url = crate::web::guard::address(&address)?;
                if !given_addresses.contains(&crate::web::guard::same_as(&url)) {
                    return Err("that address is not one the person gave or a page showed. Ask the person for the picture's address".into());
                }
                if !self.internet() {
                    return Err("reading the internet is turned off in Settings, so a picture cannot be fetched".into());
                }
                let bytes = self.web().fetch_bytes(&address, crate::wallpaper::LARGEST_PICTURE).await?;
                let name = url.path_segments().and_then(|mut s| s.next_back().map(str::to_string)).filter(|n| !n.is_empty()).unwrap_or_else(|| url.host_str().unwrap_or("a site").to_string());
                let kept = pictures.add(&bytes, &name, &format!("{address}, set by a model in \"{}\"", session.title)).map_err(|e| e.to_string())?;
                self.events.tell("wallpaper.pictures", None, json!({ "added": kept.id }));
                Ok((format!("picture:{}", kept.id), format!("the picture from {}", url.host_str().unwrap_or("that address"))))
            }
            Asked::File(path) => {
                let folder = session.folder.as_deref().ok_or("this session has no folder, so there is no picture to take")?;
                let file = crate::tools::files::inside(std::path::Path::new(folder), &path)?;
                let size = std::fs::metadata(&file).map_err(|_| format!("there is no file \"{path}\""))?.len();
                if size > crate::wallpaper::LARGEST_PICTURE as u64 {
                    return Err(format!("\"{path}\" is larger than a wallpaper may be"));
                }
                let bytes = std::fs::read(&file).map_err(|_| format!("\"{path}\" could not be read"))?;
                let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let kept = pictures.add(&bytes, &name, &format!("{path} in the folder of \"{}\"", session.title)).map_err(|e| e.to_string())?;
                self.events.tell("wallpaper.pictures", None, json!({ "added": kept.id }));
                Ok((format!("picture:{}", kept.id), format!("the picture {name}")))
            }
        }
    }

    /// A theme looked at by a model: Demido's own reading of it, and what the model makes of the whole. The model is
    /// any of the person's, on this computer or at a provider (through `account`, or the provider's default); it is
    /// given the theme alone (`audit::messages`). `session`: the session whose model it is, when a model installs the
    /// theme, so that a provider's cost is counted there.
    pub async fn audit_theme(&self, model: &str, account: Option<&str>, session: Option<&str>, theme: &Value, stop: &AtomicBool) -> Result<Audit> {
        let demido = audit::looked_at(theme);
        let elsewhere = crate::providers::split(model).is_some();
        if elsewhere {
            self.providers()?.ready(model, account)?;
        } else {
            self.engine.load(model).await?;
        }
        let body = json!({
            "model": model,
            "messages": audit::messages(theme, &demido),
            "stream": true,
            "stream_options": { "include_usage": true },
            "max_tokens": audit::AT_MOST,
            // A judgment, the same each time it is asked; thinking stays off, as for Demido's other quiet questions.
            "temperature": 0,
            "response_format": { "type": "json_schema", "schema": audit::shape() },
            "chat_template_kwargs": { "enable_thinking": false },
            "reasoning_effort": "none",
        });
        let answer = if elsewhere {
            let asking = crate::providers::For { session, message: None, account };
            self.providers()?.answer(model, body, stop, &mut |_| {}, asking).await?
        } else {
            self.engine.answer(model, body, stop, &mut |_| {}).await?
        };
        Ok(audit::read(&answer.content, demido, model))
    }

    /// The theme a model asked to install, from where it said: a file in the session's folder, a web address the
    /// person gave or a page showed, the person's own message, or the text the model wrote (`theme`). Checked as the
    /// window's own are; what is wrong goes back to the model in plain words.
    pub(crate) async fn theme_for(&self, session: &Session, args: &Map<String, Value>, given_addresses: &[String], stop: &AtomicBool) -> std::result::Result<Value, String> {
        let from = args.get("from").and_then(Value::as_str).unwrap_or_default().trim().trim_matches(['"', '\'', '`']).to_string();
        let found = match from.to_lowercase().as_str() {
            "" => return Err("say where the theme is in from: a file's path, a web address, message, or write".into()),
            "message" => self
                .sessions
                .messages(&session.id)
                .map_err(|e| e.to_string())?
                .iter()
                .rev()
                .filter(|m| m.role == "user")
                .find_map(|m| audit::theme_in(&m.content))
                .ok_or("there is no theme in the person's messages: a theme is a JSON object with \"format\": \"demido-theme/1\"")?,
            "write" => {
                let text = args.get("theme").and_then(Value::as_str).unwrap_or_default();
                audit::theme_in(text).ok_or("what was written is not a theme: one JSON object with \"format\": \"demido-theme/1\"")?
            }
            _ if from.starts_with("http://") || from.starts_with("https://") => {
                // An address can carry text away: only one the person gave, or a page showed, is read.
                let url = crate::web::guard::address(&from)?;
                if !given_addresses.contains(&crate::web::guard::same_as(&url)) {
                    return Err("that address is not one the person gave or a page showed. Ask the person for the theme's address".into());
                }
                if !self.internet() {
                    return Err("reading the internet is turned off in Settings, so a theme cannot be read from an address".into());
                }
                let may_be_local = self.settings.value::<bool>("web.local").unwrap_or(false);
                let (_, text) = self.web().whole(&from, may_be_local, stop).await?;
                audit::theme_in(&text).ok_or("the page at that address is not a theme file")?
            }
            path => {
                let folder = session.folder.as_deref().ok_or("this session has no folder, so there is no file to read the theme from")?;
                let file = crate::tools::files::inside(std::path::Path::new(folder), path)?;
                let size = std::fs::metadata(&file).map_err(|_| format!("there is no file \"{path}\""))?.len();
                if size > LARGEST_FILE {
                    return Err(format!("\"{path}\" is larger than a theme can be"));
                }
                let text = std::fs::read_to_string(&file).map_err(|_| format!("\"{path}\" is not a text file"))?;
                audit::theme_in(&text).ok_or_else(|| format!("\"{path}\" is not a theme: a theme is a JSON object with \"format\": \"demido-theme/1\""))?
            }
        };
        let id = found.get("id").and_then(Value::as_str).unwrap_or_default();
        if crate::themes::BUILT_IN.contains(&id) {
            return Err(format!("\"{id}\" is one of Demido's own themes: the person can choose it in Settings. A theme that is added needs another id"));
        }
        crate::themes::check(&found).map_err(|e| e.to_string())
    }
}
