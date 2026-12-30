//! Whether a newer version of a downloaded model is there (DECISIONS H15).
//!
//! Makers put a corrected file under the same name: a chat template mended, a quantization made again. What Demido
//! downloaded is written down with its checksums (`.sources.json`), so the place it came from only has to be asked for
//! its list of files. That is done once a week for each model at most, a few at a time, while the person lets it
//! (`models.newer`), and when they ask; what was found is kept (`.newer.json`, beside the models). Only the model's own
//! files count: a new line in its card is no newer version. Nothing is downloaded until the person says so, and a version
//! they pass over is not said again.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::downloads::{Download, New, Shape, Source};
use super::places::Place;
use super::{Hub, HubFile, Machine, base_name};
use crate::{Error, Result, now_ms};

const KEPT: &str = ".newer.json";
/// A model's place is asked by itself this often at most, and when the person asks, not again within the hour.
const BY_ITSELF: i64 = 7 * 24 * 3600 * 1000;
const WHEN_ASKED: i64 = 3600 * 1000;
/// How many are looked at in one round, and the time between two.
const A_ROUND: usize = 5;
const BETWEEN: Duration = Duration::from_secs(2);
/// When the first look is after Demido started, and how often there is one.
pub const FIRST_LOOK_AFTER: Duration = Duration::from_secs(15 * 60);
pub const LOOK_EVERY: Duration = Duration::from_secs(3600);

/// A downloaded model on this computer, as the engine has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Downloaded {
    /// Its name.
    pub model: String,
    pub folder: PathBuf,
    /// The name its download was written down under.
    pub noted_as: String,
}

/// A newer version of a model on this computer.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = NewerModel)]
pub struct Newer {
    pub model: String,
    pub place: Place,
    /// Its page, or the file's address.
    pub from: String,
    /// The files that changed, and what is downloaded for it, in bytes.
    pub files: Vec<String>,
    pub size: u64,
    /// When the place last changed the model, as it writes it.
    pub changed: Option<String>,
    pub looked_at: i64,
}

/// How the looking stands.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = NewerModels)]
pub struct NewerModels {
    pub models: Vec<Newer>,
    /// When a model's place was last asked. `null`: never.
    pub looked_at: Option<i64>,
    /// How many models on this computer can be asked about: those Demido downloaded.
    pub of: usize,
}

/// What a look at one model gave.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Look {
    looked_at: i64,
    /// Which download this is of: after another, it says nothing.
    downloaded_at: i64,
    found: Option<Found>,
    /// The version the person passed over.
    #[serde(default)]
    passed_over: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Found {
    /// What tells this version from others: its files' checksums.
    mark: String,
    files: Vec<String>,
    size: u64,
    changed: Option<String>,
}

type Looks = HashMap<String, Look>;

fn key_of(m: &Downloaded) -> String {
    m.folder.join(&m.noted_as).display().to_string()
}

/// The files a repository has now, of those a model was downloaded as; `None` when one of them is not there any more.
fn now_of(source: &Source, siblings: &[Value]) -> Option<Vec<HubFile>> {
    source
        .files
        .iter()
        .map(|f| {
            let there = siblings.iter().find(|s| s["rfilename"].as_str() == Some(&f.path))?;
            Some(HubFile {
                path: f.path.clone(),
                size: there["size"].as_u64().or_else(|| there.pointer("/lfs/size").and_then(Value::as_u64)).unwrap_or(0),
                sha256: there.pointer("/lfs/sha256").and_then(Value::as_str).map(str::to_string),
            })
        })
        .collect()
}

/// Whether two are the same file, as far as what is known of them says.
fn is_same(a: &HubFile, b: &HubFile) -> bool {
    match (&a.sha256, &b.sha256) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => a.size == b.size,
    }
}

fn mark_of(files: &[HubFile], stamps: &[Option<String>]) -> String {
    files.iter().enumerate().map(|(i, f)| f.sha256.clone().or_else(|| stamps.get(i).cloned().flatten()).unwrap_or_else(|| f.size.to_string())).collect::<Vec<_>>().join(" ")
}

impl Hub {
    fn looks(&self) -> Looks {
        crate::files::read_json_or_aside(&self.models_dir.join(KEPT)).unwrap_or_default()
    }

    fn keep_look(&self, key: String, change: impl FnOnce(&mut Look)) {
        let _one = self.keeping_looks.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.looks();
        change(all.entry(key).or_default());
        // Models that are gone are not kept.
        all.retain(|key, _| PathBuf::from(key).exists() || PathBuf::from(format!("{key}.gguf")).exists());
        match serde_json::to_vec_pretty(&all) {
            Ok(text) => {
                if let Err(e) = crate::files::write(&self.models_dir.join(KEPT), text) {
                    tracing::warn!("What was found of newer models could not be kept: {e}");
                }
            }
            Err(e) => tracing::warn!("What was found of newer models could not be kept: {e}"),
        }
    }

    /// The newer versions found, as they were kept. Asks nobody.
    pub fn newer(&self, models: &[Downloaded]) -> NewerModels {
        let looks = self.looks();
        let (mut found, mut last, mut of) = (Vec::new(), None, 0);
        for m in models {
            let Some(source) = self.source_of(&m.folder, &m.noted_as).filter(|s| !s.files.is_empty()) else { continue };
            of += 1;
            let Some(look) = looks.get(&key_of(m)) else { continue };
            last = last.max(Some(look.looked_at));
            if let Some(f) = &look.found
                && look.downloaded_at == source.downloaded_at
                && look.passed_over.as_ref() != Some(&f.mark)
            {
                found.push(Newer {
                    model: m.model.clone(),
                    place: source.place,
                    from: self.where_from(&source),
                    files: f.files.clone(),
                    size: f.size,
                    changed: f.changed.clone(),
                    looked_at: look.looked_at,
                });
            }
        }
        NewerModels { models: found, looked_at: last, of }
    }

    fn where_from(&self, source: &Source) -> String {
        match &source.address {
            Some(address) => url::Url::parse(address).map(|u| super::places::shown(&u)).unwrap_or_default(),
            None => Self::page_of(source.place, &source.repo),
        }
    }

    /// Asks the places the models came from, those that are due. `asked`: the person asked, for all of them; else a few,
    /// each once a week. Whether anything new was found. A place that does not answer is left alone for the rest of the
    /// round and asked again at the next; the models of other places are looked at all the same.
    pub async fn look_for_newer(&self, models: &[Downloaded], asked: bool, machine: Machine) -> Result<bool> {
        let looks = self.looks();
        let age = if asked { WHEN_ASKED } else { BY_ITSELF };
        let mut due: Vec<(&Downloaded, Source)> = models
            .iter()
            .filter_map(|m| Some((m, self.source_of(&m.folder, &m.noted_as).filter(|s| !s.files.is_empty())?)))
            .filter(|(m, s)| looks.get(&key_of(m)).is_none_or(|l| l.downloaded_at != s.downloaded_at || now_ms() - l.looked_at >= age))
            // A model just downloaded is as new as it can be.
            .filter(|(_, s)| now_ms() - s.downloaded_at >= age)
            .collect();
        // Those looked at longest ago first.
        due.sort_by_key(|(m, _)| looks.get(&key_of(m)).map_or(0, |l| l.looked_at));
        let (mut any, mut looked) = (false, 0);
        let (mut silent, mut said) = (Vec::new(), None);
        for (m, source) in due {
            if !asked && looked == A_ROUND {
                break;
            }
            // The place that is asked: a hub, or the server of an address.
            let place = (source.place, source.address.as_deref().and_then(|a| url::Url::parse(a).ok()).map(|u| super::places::authority(&u)));
            if silent.contains(&place) {
                continue;
            }
            if looked > 0 || said.is_some() {
                tokio::time::sleep(if self.stand_ins.is_empty() { BETWEEN } else { Duration::ZERO }).await;
            }
            let found = match self.newer_of(&source, machine).await {
                Ok(found) => found.map(|(files, stamps, changed)| Found {
                    mark: mark_of(&files, &stamps),
                    size: files.iter().map(|f| f.size).sum(),
                    files: files.iter().zip(&source.files).filter(|(now, had)| !is_same(now, had) || source.address.is_some()).map(|(f, _)| base_name(&f.path).to_string()).collect(),
                    changed,
                }),
                // It is gone from there, or not shown any more: there is nothing newer, and it is asked again in a week.
                Err(Error::NotFound(_) | Error::Invalid(_)) => None,
                Err(e) => {
                    silent.push(place);
                    said.get_or_insert(e);
                    continue;
                }
            };
            looked += 1;
            let is_new = found.is_some() && looks.get(&key_of(m)).and_then(|l| l.found.as_ref()).map(|f| &f.mark) != found.as_ref().map(|f| &f.mark);
            self.keep_look(key_of(m), |l| (l.looked_at, l.downloaded_at, l.found) = (now_ms(), source.downloaded_at, found));
            if is_new {
                any = true;
                self.events.append("model.newer", Some(&m.model), json!({ "from": self.where_from(&source) }))?;
            }
        }
        match said {
            // The person is told of a place that did not answer; by itself, only a round that came to nothing is worth a word.
            Some(e) if asked || looked == 0 => Err(e),
            _ => Ok(any),
        }
    }

    /// The files of a model as its place has them now, when they are others than were downloaded; and when that changed.
    async fn newer_of(&self, source: &Source, machine: Machine) -> Result<Option<(Vec<HubFile>, Vec<Option<String>>, Option<String>)>> {
        if let Some(address) = &source.address {
            let url = url::Url::parse(address).map_err(|_| Error::Invalid("The address it came from cannot be read.".into()))?;
            let seen = self.seen_at(&url, source.own_network, machine).await?;
            let files: Vec<HubFile> = seen.pieces.iter().map(|p| p.file.clone()).collect();
            let stamps: Vec<Option<String>> = seen.pieces.iter().map(|p| p.stamp.clone()).collect();
            // By its checksum where the place gives one, else by what it says of its version, else by its size.
            let same = files.len() == source.files.len()
                && files.iter().zip(&source.files).enumerate().all(|(i, (now, had))| match (&now.sha256, stamps[i].as_ref().zip(source.stamps.get(i).and_then(|s| s.as_ref()))) {
                    (None, Some((now, had))) => now == had,
                    _ => is_same(now, had),
                });
            let changed = stamps.first().cloned().flatten().filter(|s| !s.starts_with('"'));
            return Ok((!same).then_some((files, stamps, changed)));
        }
        let (facts, _) = self.facts_at(source.place, &source.repo).await?;
        let siblings = facts["siblings"].as_array().cloned().unwrap_or_default();
        let Some(now) = now_of(source, &siblings) else { return Ok(None) };
        let same = now.iter().zip(&source.files).all(|(now, had)| is_same(now, had));
        Ok((!same).then(|| (now, Vec::new(), facts["lastModified"].as_str().map(str::to_string))))
    }

    /// Downloads the newer version of a model. It takes the model's place when it is complete.
    pub async fn take_newer(self: &Arc<Self>, m: &Downloaded, machine: Machine) -> Result<Download> {
        let nothing = || Error::NotFound(format!("There is no newer version of {}.", m.model));
        let source = self
            .source_of(&m.folder, &m.noted_as)
            .filter(|s| !s.files.is_empty())
            .ok_or_else(|| Error::Invalid(format!("{} was not downloaded through Demido, so it is not known where a newer version would be.", m.model)))?;
        let (files, _, _) = self.newer_of(&source, machine).await?.ok_or_else(nothing)?;
        let shape = if files.len() > 1 { Shape::Folder } else { Shape::File };
        let new = match &source.address {
            Some(address) => {
                let url = url::Url::parse(address).map_err(|_| Error::Invalid("The address it came from cannot be read.".into()))?;
                let seen = self.seen_at(&url, source.own_network, machine).await?;
                New { local_id: m.noted_as.clone(), replaces: Some(m.model.clone()), ..self.new_from(&url, seen, m.folder.clone()) }
            }
            None => {
                let (facts, _) = self.facts_at(source.place, &source.repo).await?;
                let revision = facts["sha"].as_str().unwrap_or("main").to_string();
                let gated = super::is_gated(&facts);
                New {
                    pieces: self.pieces_of(source.place, &source.repo, &revision, &files),
                    shape,
                    local_id: m.noted_as.clone(),
                    folder: m.folder.clone(),
                    from: Self::page_of(source.place, &source.repo),
                    gated,
                    part_for: None,
                    replaces: Some(m.model.clone()),
                    source: Source { revision, files, ..source },
                }
            }
        };
        self.add(new)
    }

    /// The person passes a newer version over: it is said again only when there is another.
    pub fn pass_over(&self, m: &Downloaded) {
        self.keep_look(key_of(m), |l| l.passed_over = l.found.as_ref().map(|f| f.mark.clone()));
    }
}
