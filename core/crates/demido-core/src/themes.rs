//! Themes (DECISIONS I7, research note 45): how the window looks and how its desktop is shaped. A theme is data, never
//! code: a JSON file (`demido-theme/1`) with its name, its tokens (Demido's own `--d-` names, a value each, for dark,
//! for light, or for both), its layout (the dock's side and size, the gap between islands, their radius, the title
//! bars, the shadow, the windows a fresh desktop opens with) and, only when the person says yes to it, CSS of its own.
//!
//! Every field is checked here before the theme is kept, and again in the window before it is used: a token's value
//! is a value and nothing more (no rule can be closed or opened in it, no address), each number is within its bounds,
//! each word one of a few. A theme's CSS cannot reach the network (the window's policy loads images and fonts only from
//! Demido and inline data), but it can change how anything looks, a question Demido asks before acting among them: so
//! it is kept as given and used only when the person has allowed it, for that theme.
//!
//! Demido's own themes come with the window; these are the ones the person adds, in `themes/` in Demido's folder.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value, json};
use utoipa::ToSchema;

use crate::{Error, Result};

pub mod audit;

/// The themes that come with the window: their names are not given to another.
pub const BUILT_IN: [&str; 4] = ["islands", "dock-below", "tiled", "roomy"];
/// What one theme may hold.
const MOST_TOKENS: usize = 400;
const LONGEST_VALUE: usize = 200;
const LARGEST_CSS: usize = 64 * 1024;
const MOST_WINDOWS: usize = 12;
const SNAPS: [&str; 7] = ["left", "right", "top-left", "top-right", "bottom-left", "bottom-right", "max"];

/// A theme as the list shows it.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct ThemeSummary {
    pub id: String,
    pub name: String,
    pub author: String,
    pub description: String,
    /// It carries CSS of its own.
    pub has_css: bool,
    /// The person allowed that CSS when they added it; until then the window leaves it out.
    pub css_allowed: bool,
}

pub struct Themes {
    dir: PathBuf,
}

fn text(v: &Value, key: &str, most: usize, needed: bool) -> Result<String> {
    match v.get(key) {
        None | Some(Value::Null) if !needed => Ok(String::new()),
        Some(Value::String(s)) if s.chars().count() <= most && !s.chars().any(char::is_control) && (!needed || !s.trim().is_empty()) => Ok(s.trim().to_string()),
        _ => Err(Error::Invalid(format!("A theme's \"{key}\" is {}text of at most {most} characters, on one line.", if needed { "" } else { "left out or " }))),
    }
}

fn number(v: &Value, key: &str, lo: f64, hi: f64) -> Result<Option<f64>> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(n) => match n.as_f64() {
            Some(n) if n.is_finite() && (lo..=hi).contains(&n) => Ok(Some(n)),
            _ => Err(Error::Invalid(format!("A theme's \"{key}\" is a number from {lo} to {hi}."))),
        },
    }
}

fn word<'a>(v: &Value, key: &str, words: &[&'a str]) -> Result<Option<&'a str>> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => words.iter().find(|w| **w == s).map(|w| Some(*w)).ok_or_else(|| Error::Invalid(format!("A theme's \"{key}\" is one of: {}.", words.join(", ")))),
        _ => Err(Error::Invalid(format!("A theme's \"{key}\" is one of: {}.", words.join(", ")))),
    }
}

/// A token's value is a value and nothing more: no rule closed or opened in it, no address, no at-rule, no comment.
pub fn token_value_ok(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    !value.is_empty()
        && value.len() <= LONGEST_VALUE
        && !value.chars().any(|c| c.is_control() || matches!(c, ';' | '{' | '}' | '<' | '>' | '\\' | '@'))
        && !lower.contains("url(")
        && !lower.contains("/*")
        && !lower.contains("expression")
        && !lower.contains("javascript:")
}

fn token_name_ok(name: &str) -> bool {
    name.len() <= 64 && name.strip_prefix("--d-").is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
}

fn tokens(v: &Value) -> Result<Value> {
    let Some(all) = v.get("tokens") else { return Ok(json!({})) };
    let all = all.as_object().ok_or_else(|| Error::Invalid("A theme's \"tokens\" is an object: \"any\", \"dark\" and \"light\", each of names and values.".into()))?;
    let mut out = Map::new();
    let mut count = 0;
    for (scheme, set) in all {
        if !matches!(scheme.as_str(), "any" | "dark" | "light") {
            return Err(Error::Invalid(format!("A theme's tokens are for \"any\", \"dark\" or \"light\", not \"{scheme}\".")));
        }
        let set = set.as_object().ok_or_else(|| Error::Invalid(format!("A theme's \"{scheme}\" tokens are an object of names and values.")))?;
        let mut kept = Map::new();
        for (name, value) in set {
            count += 1;
            if count > MOST_TOKENS {
                return Err(Error::Invalid(format!("A theme sets at most {MOST_TOKENS} tokens.")));
            }
            if !token_name_ok(name) {
                return Err(Error::Invalid(format!("\"{name}\" is not one of Demido's tokens: they begin with --d- and hold lowercase letters, digits and -.")));
            }
            match value.as_str() {
                Some(text) if token_value_ok(text.trim()) => {
                    kept.insert(name.clone(), json!(text.trim()));
                }
                _ => {
                    return Err(Error::Invalid(format!(
                        "The value of {name} is not one Demido takes: a colour, a length or a name, at most {LONGEST_VALUE} characters, with no ; {{ }} < > \\ @, address or comment."
                    )));
                }
            }
        }
        out.insert(scheme.clone(), Value::Object(kept));
    }
    Ok(Value::Object(out))
}

fn layout(v: &Value) -> Result<Value> {
    let Some(l) = v.get("layout") else { return Ok(json!({})) };
    if !l.is_object() {
        return Err(Error::Invalid("A theme's \"layout\" is an object.".into()));
    }
    let mut out = Map::new();
    if let Some(dock) = l.get("dock") {
        let side = word(dock, "side", &["left", "right", "bottom", "top"])?;
        let size = number(dock, "size", 40.0, 96.0)?;
        out.insert("dock".into(), json!({ "side": side, "size": size }));
    }
    if let Some(gap) = number(l, "gap", 0.0, 32.0)? {
        out.insert("gap".into(), json!(gap));
    }
    if let Some(radius) = number(l, "radius", 0.0, 28.0)? {
        out.insert("radius".into(), json!(radius));
    }
    if let Some(bar) = l.get("bar") {
        let height = number(bar, "height", 28.0, 56.0)?;
        let buttons = word(bar, "buttons", &["left", "right"])?;
        out.insert("bar".into(), json!({ "height": height, "buttons": buttons }));
    }
    if let Some(demido) = word(l, "demido", &["dock", "bar", "panel"])? {
        out.insert("demido".into(), json!(demido));
    }
    if let Some(shadow) = word(l, "shadow", &["none", "soft", "deep"])? {
        out.insert("shadow".into(), json!(shadow));
    }
    if let Some(windows) = l.get("arrangement") {
        let windows = windows.as_array().filter(|w| w.len() <= MOST_WINDOWS).ok_or_else(|| Error::Invalid(format!("A theme's \"arrangement\" is a list of at most {MOST_WINDOWS} windows.")))?;
        let mut kept = Vec::new();
        for w in windows {
            let path = text(w, "path", 200, true)?;
            if !path.starts_with('/') {
                return Err(Error::Invalid("A window of a theme's arrangement opens a screen by its address, as \"/schedules\".".into()));
            }
            let snap = word(w, "snap", &SNAPS)?;
            let share = match w.get("share") {
                None | Some(Value::Null) => None,
                Some(s) => {
                    let part = |k: &str| {
                        number(s, k, 0.0, 1.0).and_then(|n| n.ok_or_else(|| Error::Invalid(format!("A window's \"share\" has x, y, w and h, each from 0 to 1 of the desktop; {k} is missing."))))
                    };
                    Some(json!({ "x": part("x")?, "y": part("y")?, "w": part("w")?, "h": part("h")? }))
                }
            };
            kept.push(json!({ "path": path, "snap": snap, "share": share }));
        }
        out.insert("arrangement".into(), Value::Array(kept));
    }
    Ok(Value::Object(out))
}

/// A theme as given, checked, and kept only in what Demido reads of it.
pub fn check(v: &Value) -> Result<Value> {
    if v.get("format").and_then(Value::as_str) != Some("demido-theme/1") {
        return Err(Error::Invalid("That is not a Demido theme: its \"format\" is \"demido-theme/1\".".into()));
    }
    let id = text(v, "id", 40, true)?;
    if !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        return Err(Error::Invalid("A theme's \"id\" holds lowercase letters, digits and -.".into()));
    }
    let css = match v.get("css") {
        None | Some(Value::Null) => None,
        Some(Value::String(css)) if css.len() <= LARGEST_CSS => {
            let lower = css.to_ascii_lowercase();
            if lower.contains("@import")
                || lower.contains("</style")
                || lower.matches("url(").count() != lower.matches("url(data:").count() + lower.matches("url(\"data:").count() + lower.matches("url('data:").count()
            {
                return Err(Error::Invalid("A theme's CSS brings nothing in from elsewhere: no @import, and url() only for inline data.".into()));
            }
            Some(css.clone())
        }
        Some(_) => return Err(Error::Invalid(format!("A theme's \"css\" is text of at most {} kB.", LARGEST_CSS / 1024))),
    };
    Ok(json!({
        "format": "demido-theme/1",
        "id": id,
        "name": text(v, "name", 60, true)?,
        "author": text(v, "author", 60, false)?,
        "description": text(v, "description", 300, false)?,
        "tokens": tokens(v)?,
        "layout": layout(v)?,
        "css": css,
        "wallpaper": crate::wallpaper::for_theme(v.get("wallpaper"))?,
    }))
}

fn summary(theme: &Value) -> ThemeSummary {
    let s = |k: &str| theme[k].as_str().unwrap_or_default().to_string();
    ThemeSummary { id: s("id"), name: s("name"), author: s("author"), description: s("description"), has_css: theme["css"].is_string(), css_allowed: theme["css_allowed"] == true }
}

impl Themes {
    pub fn new(home: &Path) -> Self {
        Self { dir: home.join("themes") }
    }

    fn path_of(&self, id: &str) -> Result<PathBuf> {
        if id.is_empty() || id.len() > 40 || !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            return Err(Error::NotFound("There is no theme by that name.".into()));
        }
        Ok(self.dir.join(format!("{id}.json")))
    }

    /// The themes the person added, by name.
    pub fn list(&self) -> Result<Vec<ThemeSummary>> {
        let mut all = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return Ok(all) };
        for entry in entries.flatten() {
            if entry.path().extension().is_some_and(|e| e == "json")
                && let Ok(text) = std::fs::read_to_string(entry.path())
                && let Ok(theme) = serde_json::from_str::<Value>(&text)
                // Kept by Demido, and checked again: a file changed by hand is taken only if it is still a theme.
                && check(&theme).is_ok()
            {
                all.push(summary(&theme));
            }
        }
        all.sort_by_key(|a| a.name.to_lowercase());
        Ok(all)
    }

    /// One theme the person added, whole, as the window uses it; its CSS only if they allowed it.
    pub fn get(&self, id: &str) -> Result<Value> {
        let text = std::fs::read_to_string(self.path_of(id)?).map_err(|_| Error::NotFound("There is no theme by that name.".into()))?;
        let kept: Value = serde_json::from_str(&text)?;
        let mut theme = check(&kept)?;
        let allowed = kept["css_allowed"] == true;
        theme["css_allowed"] = json!(allowed);
        if !allowed {
            theme["css"] = Value::Null;
            theme["has_css"] = json!(kept["css"].is_string());
        }
        Ok(theme)
    }

    /// Adds a theme, or replaces one the person added before under the same name. Its CSS is used only with
    /// `allow_css`: the person was told what it can do, and said yes.
    pub fn add(&self, given: &Value, allow_css: bool) -> Result<ThemeSummary> {
        let mut theme = check(given)?;
        let id = theme["id"].as_str().unwrap_or_default().to_string();
        if BUILT_IN.contains(&id.as_str()) {
            return Err(Error::Invalid(format!("\"{id}\" is one of Demido's own themes. Give yours another id.")));
        }
        theme["css_allowed"] = json!(allow_css && theme["css"].is_string());
        std::fs::create_dir_all(&self.dir)?;
        let path = self.path_of(&id)?;
        let partial = path.with_extension("json.partial");
        std::fs::write(&partial, serde_json::to_vec_pretty(&theme)?)?;
        std::fs::rename(&partial, &path)?;
        Ok(summary(&theme))
    }

    /// Removes a theme the person added.
    pub fn remove(&self, id: &str) -> Result<()> {
        std::fs::remove_file(self.path_of(id)?).map_err(|_| Error::NotFound("There is no theme by that name.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme() -> Value {
        json!({
            "format": "demido-theme/1", "id": "harbour", "name": "Harbour", "author": "Ada",
            "tokens": { "any": { "--d-radius-lg": "1rem" }, "dark": { "--d-color-bg-canvas": "oklch(0.2 0.02 240)" }, "light": { "--d-color-bg-canvas": "#f4f6f8" } },
            "layout": { "demido": "bar", "dock": { "side": "bottom", "size": 64 }, "gap": 12, "radius": 16, "bar": { "height": 40, "buttons": "left" }, "shadow": "deep",
                "arrangement": [{ "path": "/sessions", "snap": "left" }, { "path": "/schedules", "share": { "x": 0.5, "y": 0, "w": 0.5, "h": 1 } }] },
            "extra": "left out",
        })
    }

    #[test]
    fn a_theme_is_checked_and_kept_in_what_demido_reads() {
        let kept = check(&theme()).unwrap();
        assert_eq!(kept["layout"]["dock"], json!({ "side": "bottom", "size": 64.0 }));
        assert_eq!(kept["layout"]["demido"], "bar");
        assert_eq!(kept["layout"]["arrangement"][1]["share"]["w"], 0.5);
        assert_eq!(kept["tokens"]["dark"]["--d-color-bg-canvas"], "oklch(0.2 0.02 240)");
        assert!(kept.get("extra").is_none(), "what Demido does not read is not kept");
        let refused = |change: fn(&mut Value)| {
            let mut t = theme();
            change(&mut t);
            check(&t).is_err()
        };
        assert!(refused(|t| t["format"] = json!("other")));
        assert!(refused(|t| t["id"] = json!("Bad Name")));
        assert!(refused(|t| t["tokens"]["any"] = json!({ "color": "red" })), "only Demido's own tokens");
        for bad in ["red; } body { display: none", "url(https://example.org/x.png)", "red /* hi */", "@media", "expression(alert(1))", "</style>"] {
            let mut t = theme();
            t["tokens"]["any"]["--d-color-text-primary"] = json!(bad);
            assert!(check(&t).is_err(), "{bad}");
        }
        assert!(refused(|t| t["layout"]["gap"] = json!(400)));
        assert!(refused(|t| t["layout"]["dock"]["side"] = json!("middle")));
        assert!(refused(|t| t["layout"]["demido"] = json!("ceiling")));
        assert!(refused(|t| t["layout"]["arrangement"] = json!([{ "path": "sessions" }])));
        assert!(refused(|t| t["css"] = json!("@import url(https://example.org/a.css);")));
        assert!(refused(|t| t["css"] = json!(".x { background: url(https://example.org/a.png) }")));
        let mut inline = theme();
        inline["css"] = json!(".win { background-image: url(data:image/png;base64,AAAA) }");
        assert!(check(&inline).is_ok(), "inline data is fine");
    }

    #[test]
    fn a_themes_css_is_used_only_when_allowed_and_demidos_own_names_are_kept() {
        let home = crate::testing::TempDir::new("demido-themes");
        let themes = Themes::new(&home);
        assert!(themes.list().unwrap().is_empty());
        let mut with_css = theme();
        with_css["css"] = json!(".win { outline: 1px solid red }");
        let added = themes.add(&with_css, false).unwrap();
        assert_eq!((added.has_css, added.css_allowed), (true, false));
        assert!(themes.get("harbour").unwrap()["css"].is_null(), "not allowed, so not given to the window");
        themes.add(&with_css, true).unwrap();
        assert_eq!(themes.get("harbour").unwrap()["css"], ".win { outline: 1px solid red }");
        assert_eq!(themes.list().unwrap().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["harbour"]);
        let mut own = theme();
        own["id"] = json!("islands");
        assert!(themes.add(&own, false).is_err(), "Demido's own names are not given to another");
        assert!(themes.get("../../etc/passwd").is_err());
        themes.remove("harbour").unwrap();
        assert!(themes.get("harbour").is_err() && themes.remove("harbour").is_err());
    }
}
