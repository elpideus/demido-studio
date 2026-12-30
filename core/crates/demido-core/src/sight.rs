//! Sight for a model made without it (DECISIONS L37, research note 64).
//!
//! A model sees with two parts: the language model and a vision part (llama.cpp's `mmproj`). The runtime checks only
//! that the two are as wide as each other, so a vision part of the right width made for another model loads and sees
//! nothing. Two ways are given to a model that cannot see:
//!
//! 1. **A vision part lent by the model it was made from.** Many models are published without sight though they were
//!    made from one that has it (fine-tunes, merges, "abliterated" copies). Its file names the model it came from
//!    (`general.base_model.0.repo_url`), or Hugging Face does; that model's vision part is in its own repository or in
//!    a copy made by quantizing it. Demido offers it once, with its size, downloads it as a model's files are (H6, H7),
//!    and tries it on the trial's pictures: if the model does not see with it, it is taken away again.
//! 2. **A model that sees describes the picture** (`chat::sight`): in general, every text copied, kept with the
//!    message and given to the model that cannot see, marked as what another model saw.
//!
//! The trial: six drawn pictures whose facts are known (a receipt, a bar chart, an error, a street sign, a table, some
//! code), each described as a model is asked to describe a person's picture; a description is right when it holds the
//! facts. It measures what matters for both ways: what a model that cannot see would be told. Kept with the model's
//! facts (K24); a lent vision part passes with four of six and the receipt's total.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use crate::engine::Engine;
use crate::events::EventLog;
use crate::hub::{FoundPart, Hub, Machine};
use crate::stopping::unless_stopped;
use crate::{Error, Result, now_ms};

/// What a model that sees is asked of a picture (note 64): in general, for someone who cannot see it, every text
/// copied. Told the person's question first, the seeing model answered it itself or left facts out.
pub const DESCRIBE: &str = "Describe this picture in detail for someone who cannot see it. Copy any text in it exactly, word for word, with its numbers.";

/// A trial picture: its name, its PNG, and the words a right description holds (every group met by one of its words).
pub type TrialPicture = (&'static str, &'static [u8], &'static [&'static [&'static str]]);

/// The trial's pictures (drawn by `core/dev/sight-pictures.py`, as note 64's trial drew them), each with the words a
/// right description holds: every group must be met, by one of its words.
pub const PICTURES: [TrialPicture; 6] = [
    ("receipt", include_bytes!("sight/receipt.png"), &[&["5,70", "5.70"]]),
    ("bars", include_bytes!("sight/bars.png"), &[&["q2"], &["18"]]),
    ("error", include_bytes!("sight/error.png"), &[&["disk full", "disk is full", "no space", "0 bytes"]]),
    ("sign", include_bytes!("sight/sign.png"), &[&["garibaldi"]]),
    ("table", include_bytes!("sight/table.png"), &[&["marco"], &["27"]]),
    ("code", include_bytes!("sight/code.png"), &[&["python", "math.pi"]]),
];

/// A lent vision part sees when this many of the six are right, the receipt among them.
const LENT_PASSES: u32 = 4;
/// What was found of a model's base and its vision part is kept this long before Hugging Face is asked again (P).
const OFFER_IS_FRESH_MS: i64 = 7 * 24 * 3600 * 1000;

/// Whether a description holds a picture's facts.
pub fn right(name: &str, description: &str) -> bool {
    let low = description.to_lowercase();
    PICTURES.iter().find(|(n, _, _)| *n == name).is_some_and(|(_, _, groups)| groups.iter().all(|words| words.iter().any(|w| low.contains(w))))
}

/// A picture as a model on this computer takes it, with the words it is asked: the OpenAI form.
pub fn asking(model: &str, mime: &str, bytes: &[u8], words: &str) -> Value {
    let url = format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes));
    json!({
        "model": model,
        "messages": [{ "role": "user", "content": [{ "type": "image_url", "image_url": { "url": url } }, { "type": "text", "text": words }] }],
        "stream": true,
        "temperature": 0,
        "max_tokens": 700,
        "chat_template_kwargs": { "enable_thinking": false },
        "reasoning_effort": "none",
    })
}

/// A description of one picture by a loaded model on this computer that sees.
pub async fn describe(engine: &Engine, model: &str, mime: &str, bytes: &[u8], stop: &AtomicBool) -> Result<String> {
    let answer = engine.answer(model, asking(model, mime, bytes, DESCRIBE), stop, &mut |_| {}).await?;
    // Half a description would be kept as the whole of it, and given for every later question about the picture.
    if answer.stopped {
        return Err(Error::Stopped("Stopped while it was looking at the picture.".into()));
    }
    let text = match answer.content.split_once("</think>") {
        Some((_, after)) => after.to_string(),
        None => answer.content.clone(),
    };
    if text.trim().is_empty() {
        return Err(Error::Other(format!("{model} wrote nothing of the picture.")));
    }
    Ok(text.trim().to_string())
}

/// How a trial went: right, of how many, and which were right.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
pub struct Trial {
    pub right: u32,
    pub of: u32,
    /// The pictures whose facts its descriptions held.
    pub seen: Vec<String>,
    pub took_ms: u64,
}

/// Tries a model on this computer at seeing (loading it if it is not), and keeps how it did with its facts.
pub async fn try_on(engine: &Engine, model: &str, stop: &AtomicBool) -> Result<Trial> {
    if engine.sees(model) != Some(true) {
        return Err(Error::Invalid(format!("{model} does not see: it has no vision part.")));
    }
    unless_stopped(stop, engine.load(model)).await.unwrap_or_else(|| Err(Error::Stopped("The trial was stopped.".into())))?;
    let started = std::time::Instant::now();
    let mut trial = Trial { of: PICTURES.len() as u32, ..Trial::default() };
    for (name, bytes, _) in PICTURES {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Error::Stopped("The trial was stopped.".into()));
        }
        // A part that loads but cannot be read gives an error, not a description: that is not seeing either.
        let said = describe(engine, model, "image/png", bytes, stop).await.unwrap_or_default();
        if right(name, &said) {
            trial.right += 1;
            trial.seen.push(name.to_string());
        }
    }
    trial.took_ms = started.elapsed().as_millis() as u64;
    engine.keep_sight(model, trial.right, trial.of)?;
    Ok(trial)
}

/// Whether a lent part passed its trial.
pub fn lent_sees(trial: &Trial) -> bool {
    trial.right >= LENT_PASSES && trial.seen.iter().any(|s| s == "receipt")
}

// ───────── lending ─────────

/// What was found for a model that cannot see, kept on disk (P): looked for once a week at most.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = SightFound)]
pub struct Found {
    /// The model it was made from, and how that was known.
    pub base: Option<String>,
    pub base_by: Option<String>,
    /// The vision part made for that model. `null`: there is none on Hugging Face.
    pub part: Option<FoundPart>,
    pub looked_at: i64,
    /// The person said no to it: it is not offered again.
    #[serde(default)]
    pub declined: bool,
    /// It was lent and the model did not see with it: why. It is not offered again.
    #[serde(default)]
    pub failed: Option<String>,
}

/// A lending as it goes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
pub struct Lending {
    /// `downloading`, `trying`, `done` or `failed`.
    pub state: String,
    /// The download, while it goes.
    pub download: Option<String>,
    pub problem: Option<String>,
    pub trial: Option<Trial>,
}

/// What Demido knows and offers about a model's sight (the model's page, the session, `demido models sight`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
#[schema(as = SightState)]
pub struct State {
    pub model: String,
    pub sees: bool,
    /// Its vision part's file, when it has one.
    pub vision_part: Option<String>,
    /// Where its vision part came from, when Demido lent it.
    pub lent: Option<Value>,
    /// How it did at the trial (right, of how many). `null` until tried.
    pub sight: Option<(u32, u32)>,
    /// For a model that cannot see: what was found (its base, the vision part made for it).
    pub found: Option<Found>,
    /// The sentence that offers it, when there is one to offer: "… can see with gemma-3-4b-it's vision part (851 MB)."
    pub offer: Option<String>,
    pub lending: Option<Lending>,
}

pub struct Sight {
    hub: Arc<Hub>,
    engine: Arc<Engine>,
    events: Arc<EventLog>,
    kept_at: PathBuf,
    kept: Mutex<HashMap<String, Found>>,
    lendings: Mutex<HashMap<String, Lending>>,
}

impl Sight {
    /// `home` is Demido's data folder.
    pub fn new(home: &std::path::Path, hub: Arc<Hub>, engine: Arc<Engine>, events: Arc<EventLog>) -> Self {
        let kept_at = home.join("engine").join("sight.json");
        let kept = crate::files::read_json_or_aside(&kept_at).unwrap_or_default();
        Self { hub, engine, events, kept_at, kept: Mutex::new(kept), lendings: Mutex::default() }
    }

    fn keep(&self, model: &str, found: Found) {
        let mut all = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        all.insert(model.to_string(), found);
        if let Some(dir) = self.kept_at.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = crate::files::write(&self.kept_at, serde_json::to_vec_pretty(&*all).unwrap_or_default());
    }

    fn kept(&self, model: &str) -> Option<Found> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner()).get(model).cloned()
    }

    /// The model a model on this computer was made from: as its file names it, else the card of the repository it was
    /// downloaded from, else Hugging Face's page of that repository, followed up to three steps (a GGUF copy of a
    /// fine-tune of the model that sees).
    async fn base_of(&self, model: &str) -> Result<(Option<String>, Option<String>)> {
        let origins = self.engine.origins(model)?;
        if let Some(base) = origins.in_file {
            return Ok((Some(base), Some("its file names the model it was made from".into())));
        }
        let mut repo = match (origins.in_card, origins.downloaded_from) {
            (Some(card), _) => card,
            (None, Some(from)) => from,
            (None, None) => return Ok((None, None)),
        };
        for _ in 0..3 {
            match self.hub.base_of(&repo).await? {
                Some(up) => repo = up,
                None => break,
            }
        }
        Ok((Some(repo), Some("Hugging Face names the model it was made from".into())))
    }

    /// What is known and offered about a model's sight. Asks Hugging Face for a model that cannot see, once a week at
    /// most; `fresh` asks again.
    pub async fn state(&self, model: &str, machine: Machine, fresh: bool) -> Result<State> {
        let list = self.engine.list().await?;
        let m = list.models.into_iter().find(|m| m.id == model).ok_or_else(|| Error::NotFound(format!("There is no model called \"{model}\".")))?;
        let sees = self.engine.sees(model) == Some(true);
        let lending = self.lendings.lock().unwrap_or_else(|e| e.into_inner()).get(model).cloned();
        let mut state = State { model: model.into(), sees, vision_part: m.vision_part.clone(), lent: self.engine.origins(model)?.vision_part, sight: m.sight, lending, ..State::default() };
        if sees {
            return Ok(state);
        }
        let mut found = self.kept(model).filter(|f| f.declined || f.failed.is_some() || (!fresh && now_ms() - f.looked_at < OFFER_IS_FRESH_MS));
        if found.is_none() {
            let (base, base_by) = self.base_of(model).await?;
            let part = match &base {
                Some(b) => self.hub.vision_part_for(b, machine).await?,
                None => None,
            };
            let f = Found { base, base_by, part, looked_at: now_ms(), declined: false, failed: None };
            self.keep(model, f.clone());
            found = Some(f);
        }
        if let Some(f) = &found
            && let Some(part) = &f.part
            && !f.declined
            && f.failed.is_none()
        {
            state.offer = Some(format!("{model} can see with {}'s vision part ({}). Download it?", short(&part.base), size(part.file.size)));
        }
        state.found = found;
        Ok(state)
    }

    /// The person said no: it is not offered again.
    pub fn decline(&self, model: &str) {
        let mut f = self.kept(model).unwrap_or_else(|| Found { looked_at: now_ms(), ..Found::default() });
        f.declined = true;
        self.keep(model, f);
    }

    /// Takes a vision part Demido lent away again, as the person asks: its file is deleted, the model is as it was, and
    /// the part is not offered again (lending it again is still allowed).
    pub async fn take_away(&self, model: &str) -> Result<crate::engine::LocalModel> {
        let back = self.engine.take_vision_part(model).await?;
        let mut f = self.kept(model).unwrap_or_else(|| Found { looked_at: now_ms(), ..Found::default() });
        f.declined = true;
        self.keep(model, f);
        self.lendings.lock().unwrap_or_else(|e| e.into_inner()).remove(model);
        self.events.tell("model.sight", Some(model), json!({ "state": "taken_away" }));
        Ok(back)
    }

    /// Lends a model the vision part found for it: downloads it, gives it to the model, tries it, and takes it away
    /// again if the model does not see with it. Returns at once; `state` says how it goes.
    pub async fn lend(self: &Arc<Self>, model: &str, machine: Machine) -> Result<Lending> {
        if let Some(going) = self.lendings.lock().unwrap_or_else(|e| e.into_inner()).get(model).filter(|l| matches!(l.state.as_str(), "downloading" | "trying")) {
            return Ok(going.clone());
        }
        // Known before anything is downloaded for it.
        self.engine.may_have_a_part(model)?;
        let state = self.state(model, machine, false).await?;
        if state.sees {
            return Err(Error::Invalid(format!("{model} sees already.")));
        }
        let found = state.found.unwrap_or_default();
        let part = match (&found.part, &found.failed) {
            (_, Some(why)) => return Err(Error::Invalid(format!("{model} was lent a vision part before and did not see with it: {why}"))),
            (Some(part), None) => part.clone(),
            (None, None) => return Err(Error::NotFound(format!("No vision part was found for {model}: it does not name a model that sees, or that model's vision part is not on Hugging Face."))),
        };
        let folder = self.engine.folder_of(model)?;
        let download = self.hub.start_part(&part, model, &folder).await?;
        let lending = Lending { state: "downloading".into(), download: Some(download.id.clone()), problem: None, trial: None };
        self.tell(model, &lending);
        let (me, model) = (self.clone(), model.to_string());
        tokio::spawn(async move { me.carry_out(&model, &part, &download.id).await });
        Ok(lending)
    }

    fn tell(&self, model: &str, lending: &Lending) {
        self.lendings.lock().unwrap_or_else(|e| e.into_inner()).insert(model.to_string(), lending.clone());
        self.events.tell("model.sight", Some(model), json!(lending));
    }

    async fn carry_out(&self, model: &str, part: &FoundPart, download: &str) {
        let mut lending = Lending { state: "downloading".into(), download: Some(download.into()), ..Lending::default() };
        let done = self.hub.wait_for(download, Duration::from_secs(24 * 3600)).await;
        let Some(done) = done.filter(|d| d.state == "done") else {
            lending.state = "failed".into();
            lending.problem = Some("The vision part's download did not finish.".into());
            self.tell(model, &lending);
            return;
        };
        let note = json!({ "repo": part.repo, "revision": part.revision, "file": part.file.path, "size": part.file.size, "sha256": part.file.sha256, "base": part.base, "lent_at": now_ms() });
        let file = Hub::part_file(&done);
        if let Err(e) = self.engine.add_vision_part(model, &file, note).await {
            lending.state = "failed".into();
            lending.problem = Some(format!("The vision part could not be given to {model}: {e}"));
            self.tell(model, &lending);
            return;
        }
        let _ = std::fs::remove_dir(file.parent().unwrap_or(&file));
        lending.state = "trying".into();
        self.tell(model, &lending);
        let trial = try_on(&self.engine, model, &AtomicBool::new(false)).await;
        match trial {
            Ok(t) if lent_sees(&t) => {
                lending.state = "done".into();
                lending.trial = Some(t.clone());
                let _ = self.events.append("model.sight.lent", Some(model), json!({ "from": part.repo, "right": t.right, "of": t.of }));
            }
            // The model was unloaded, or Demido stopped, before it was known: nothing is held against the part.
            Err(e @ Error::Stopped(_)) => {
                lending.state = "failed".into();
                lending.problem = Some(format!("{model} has the vision part, but was not tried with it: {e} Try its sight on its page."));
            }
            other => {
                let why = match &other {
                    Ok(t) => format!("with it, {model} described {} of {} test pictures rightly, so it does not see with it. It was taken away again.", t.right, t.of),
                    Err(e) => format!("{model} could not be tried with it ({e}). It was taken away again."),
                };
                let _ = self.engine.take_vision_part(model).await;
                let mut f = self.kept(model).unwrap_or_default();
                f.failed = Some(why.clone());
                self.keep(model, f);
                lending.state = "failed".into();
                lending.problem = Some(why);
                lending.trial = other.ok();
                let _ = self.events.append("model.sight.failed", Some(model), json!({ "from": part.repo, "problem": lending.problem }));
            }
        }
        self.tell(model, &lending);
    }
}

/// A repository's name without its owner: `gemma-3-4b-it`.
pub fn short(repo: &str) -> &str {
    repo.rsplit('/').next().unwrap_or(repo)
}

/// A size as people read it.
pub fn size(bytes: u64) -> String {
    if bytes >= 1_000_000_000 { format!("{:.1} GB", bytes as f64 / 1e9) } else { format!("{} MB", bytes / 1_000_000) }
}

/// The model offered when no model on this computer sees (note 64: it described best of three).
/// Repository, quantization, vision part (as measured: in 8 bits), bytes of both.
pub const SEER_TO_GET: (&str, &str, &str, u64) = ("Qwen/Qwen3-VL-2B-Instruct-GGUF", "Q4_K_M", "Q8_0", 1_552_463_168);

#[cfg(test)]
mod tests;
