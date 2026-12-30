//! Apps and the models (DECISIONS I14 to I16): an app a model makes or changes when the person asks (`make_app`,
//! `change_app`, `read_app`), looked at before it is used, and an app that asks one of the person's models a question.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::{Map, Value, json};

use super::Chat;
use crate::Result;
use crate::apps::{self, Apps, review};
use crate::themes::audit::{self, Audit};

/// What an app's page is, and what it may ask Demido for: said to a model that writes one.
macro_rules! page_is {
    () => {
        "one HTML document with its styles and scripts inside it, and nothing before or after it. It runs in a frame that loads nothing from elsewhere (no outside scripts, fonts or pictures) and has no cookies or IndexedDB; localStorage works, and is kept as the app's own data. It asks Demido for what it declared, each giving null when the person did not grant it: `const store = await demido.use('storage')` then `await store.get(key)`, `await store.set(key, value)` (any JSON), `store.remove(key)`, `store.keys()`; `demido.use('models')` then `(await models.ask(prompt, { system })).text`; `demido.use('sessions')` then `list()` ([{id, title}]), `open(id)`, `start(text)` (these two once for each press of the person's); `demido.use('notify')` then `show(text)`; `demido.use('network')` then `(await network.fetch(url, { method, headers, body })).body` for its named sites only. Use Demido's colours and font, given as CSS variables: var(--d-color-bg-canvas) for the background, var(--d-color-bg-surface) for cards, var(--d-color-text-primary), var(--d-color-text-secondary), var(--d-color-accent-base) with var(--d-color-accent-on) on it, var(--d-color-border-hairline), var(--d-radius-md), var(--d-font-family-sans). It fills the window it is in."
    };
}

/// How a model is told to write an app's page, after its decision (the page is too long for one).
pub(crate) const PAGE_WRITTEN: &str = concat!("Write the app's whole page now: ", page_is!());
/// The same, for a program that gives the page with the call itself (DECISIONS U40).
pub(crate) const PAGE_IS: &str = concat!("The app's whole page: ", page_is!());

/// Whom a question apart from any conversation goes to: a model, its account at a provider, and the session it is asked
/// for, if any (for what it costs).
#[derive(Clone, Copy)]
pub(crate) struct Apart<'a> {
    pub model: &'a str,
    pub account: Option<&'a str>,
    pub session: Option<&'a str>,
}

/// An app a model made or changed, ready: the app, what it needs, what of that is not granted yet, and the id of the one
/// it changes.
pub(crate) type MadeApp = (Value, Vec<String>, Vec<String>, Option<String>);

impl Chat {
    /// The same, keeping the person's apps, so that a model can make or change one when asked (DECISIONS I14).
    pub fn with_apps(mut self, apps: Arc<Apps>) -> Self {
        self.apps = Some(apps);
        self
    }

    pub(crate) fn apps(&self) -> Option<&Arc<Apps>> {
        self.apps.as_ref()
    }

    /// A question to a model, apart from any conversation: a judgment Demido asks for, or an app's question. `shape`:
    /// the JSON its answer must have, if any.
    pub(crate) async fn apart(&self, who: Apart<'_>, messages: Vec<Value>, most: u32, shape: Option<Value>, stop: &AtomicBool) -> Result<String> {
        let Apart { model, account, session } = who;
        let elsewhere = crate::providers::split(model).is_some();
        if elsewhere {
            self.providers()?.ready(model, account)?;
        } else {
            self.load_unless_stopped(model, stop).await?;
        }
        let mut body = json!({
            "model": model,
            "messages": messages,
            "stream": true,
            "stream_options": { "include_usage": true },
            "max_tokens": most,
            "chat_template_kwargs": { "enable_thinking": false },
            "reasoning_effort": "none",
        });
        if let Some(shape) = shape {
            // A judgment, the same each time it is asked.
            body["temperature"] = json!(0);
            body["response_format"] = json!({ "type": "json_schema", "schema": shape });
        }
        let answer = if elsewhere {
            let asking = crate::providers::For { session, message: None, account };
            self.providers()?.answer(model, body, stop, &mut |_| {}, asking).await?
        } else {
            self.engine.answer(model, body, stop, &mut |_| {}).await?
        };
        Ok(answer.content)
    }

    /// An app looked at by a model (I15): Demido's own reading of it, and what the model makes of the whole.
    pub async fn review_app(&self, model: &str, account: Option<&str>, session: Option<&str>, app: &Value, stop: &AtomicBool) -> Result<Audit> {
        let demido = review::looked_at(app);
        let reply = self.apart(Apart { model, account, session }, review::messages(app, &demido), audit::AT_MOST, Some(audit::shape()), stop).await?;
        Ok(audit::read(&reply, demido, model))
    }

    /// A change to the window looked at by a model (I23), as an app is.
    pub async fn review_change(&self, model: &str, account: Option<&str>, diff: &str, demido: &[crate::themes::audit::Found], stop: &AtomicBool) -> Result<Audit> {
        let reply = self.apart(Apart { model, account, session: None }, crate::adapt::review::messages(diff, demido), audit::AT_MOST, Some(audit::shape()), stop).await?;
        Ok(audit::read(&reply, demido.to_vec(), model))
    }

    /// An app's question to one of the person's models (`models`): its prompt, and its own instruction if it gives one.
    /// The answer is the model's words. At most 2,000 tokens, so that an app cannot spend without end in one ask.
    pub async fn ask_for_app(&self, model: &str, prompt: &str, system: Option<&str>, stop: &AtomicBool) -> Result<String> {
        let mut messages = Vec::new();
        if let Some(system) = system.filter(|s| !s.trim().is_empty()) {
            messages.push(json!({ "role": "system", "content": system }));
        }
        messages.push(json!({ "role": "user", "content": prompt }));
        self.apart(Apart { model, account: None, session: None }, messages, 2_000, None, stop).await
    }

    /// The app a model made or changed, from what it gave: checked, with what it needs and what of that is not granted
    /// yet. For `change_app`, the app it changes, by its name or id, with what was not said kept as it was.
    pub(crate) fn app_from(&self, tool: &str, args: &Map<String, Value>) -> std::result::Result<MadeApp, String> {
        let store = self.apps().ok_or("apps cannot be made here")?;
        let list = |k: &str| -> Option<Value> {
            match args.get(k) {
                Some(Value::Array(a)) => Some(Value::Array(a.clone())),
                Some(Value::String(s)) if !s.trim().is_empty() => Some(json!(s.split([',', '\n']).map(|x| x.trim()).filter(|x| !x.is_empty()).collect::<Vec<_>>())),
                _ => None,
            }
        };
        let text = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let (mut app, id) = if tool == crate::tools::CHANGE_APP {
            let named = text("app").unwrap_or_default().to_lowercase();
            let all = store.list();
            let found = all.iter().find(|a| a.id == named || a.name.to_lowercase() == named).ok_or_else(|| {
                format!(
                    "there is no app named \"{named}\"; the person's apps are: {}",
                    if all.is_empty() { "none".to_string() } else { all.iter().map(|a| format!("\"{}\"", a.name)).collect::<Vec<_>>().join(", ") }
                )
            })?;
            (store.get(&found.id).map_err(|e| e.to_string())?, Some(found.id.clone()))
        } else {
            (json!({ "format": apps::FORMAT }), None)
        };
        for k in ["name", "description", "icon", "page"] {
            if let Some(v) = text(k) {
                app[k] = json!(v);
            }
        }
        for k in ["asks", "sites"] {
            if let Some(v) = list(k) {
                app[k] = v;
            }
        }
        if let Some(page) = args.get("page").and_then(Value::as_str) {
            app["page"] = json!(crate::tools::unfenced(page.trim()));
        }
        let app = apps::check(&app).map_err(|e| e.to_string())?;
        let needs = apps::needs(&app);
        let granted = id.as_deref().and_then(|i| store.summary(i).ok()).map(|s| s.granted).unwrap_or_default();
        let new: Vec<String> = needs.iter().filter(|n| !granted.contains(n)).cloned().collect();
        Ok((app, needs, new, id))
    }

    /// What `read_app` gives a model: the app's name, what it asks for, and its page.
    pub(crate) fn app_read(&self, named: &str) -> std::result::Result<String, String> {
        let store = self.apps().ok_or("there are no apps here")?;
        let named = named.trim().trim_matches(['"', '\'']).to_lowercase();
        let all = store.list();
        let found = all
            .iter()
            .find(|a| a.id == named || a.name.to_lowercase() == named)
            .ok_or_else(|| format!("there is no app named \"{named}\"; the person's apps are: {}", all.iter().map(|a| format!("\"{}\"", a.name)).collect::<Vec<_>>().join(", ")))?;
        let app = store.get(&found.id).map_err(|e| e.to_string())?;
        Ok(format!(
            "The app \"{}\" (version {} of {}), icon {}, asks for: {}{}.\nIts page:\n{}",
            found.name,
            found.version,
            found.versions,
            app["icon"].as_str().unwrap_or_default(),
            if found.needs.is_empty() { "nothing".to_string() } else { found.needs.join(", ") },
            if found.description.is_empty() { String::new() } else { format!(". It says of itself: {}", found.description.trim_end_matches('.')) },
            app["page"].as_str().unwrap_or_default()
        ))
    }
}
