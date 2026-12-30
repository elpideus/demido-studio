//! What the person did with files, so that it can be undone, and done again. Kept in memory while Demido runs, as every
//! file manager keeps it: what lies further back is in the bin.
//!
//! Each step knows its own way back, and going back gives the step that leads forward again. Nothing is lost on either
//! way: what an undone copy had made goes into the bin, not away.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use serde::Serialize;
use utoipa::ToSchema;

use super::site::{At, Sites, site};
use super::work::Going;
use super::{Entry, named};
use crate::vaults::Vaults;
use crate::vaults::sync::Left;
use crate::{Error, Result};

/// So many things the person did are kept in mind.
const KEPT: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// It moved, or was renamed. `links`: whether the links to it in a vault went with it.
    Moved { from: At, to: At, links: Option<bool> },
    /// It is new there: a copy, a new file.
    Came { at: At },
    /// It went into the bin.
    Went { at: At, id: String },
    /// An empty folder came, or went, where a folder was put together with another.
    Folder { at: At, there: bool },
}

impl Step {
    fn places(&self) -> [Option<&str>; 2] {
        match self {
            Step::Moved { from, to, .. } => [Some(&from.place), Some(&to.place)],
            Step::Came { at } | Step::Went { at, .. } | Step::Folder { at, .. } => [Some(&at.place), None],
        }
    }

    fn at(&self) -> &At {
        match self {
            Step::Moved { to, .. } => to,
            Step::Came { at } | Step::Went { at, .. } | Step::Folder { at, .. } => at,
        }
    }
}

/// What could not be done with one thing, and why.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = FileFailed)]
pub struct Failed {
    pub place: String,
    pub path: String,
    pub why: String,
}

impl Failed {
    pub fn of(at: &At, why: &Error) -> Self {
        Self { place: at.place.clone(), path: at.path.clone(), why: why.to_string() }
    }
}

/// Where files changed, for the windows and for a vault's index.
pub type Touched = HashMap<String, Vec<String>>;

pub(crate) fn touch(touched: &mut Touched, at: &At) {
    touched.entry(at.place.clone()).or_default().push(at.path.clone());
}

/// The links of a vault's notes that went with a move.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
#[schema(as = FileLinks)]
pub struct Links {
    /// Made to lead to its new place.
    pub links_updated: usize,
    /// Still lead to its old place, as asked.
    pub links_left: usize,
    /// The notes whose links could not be written, and why.
    pub links_failed: Vec<Left>,
}

#[derive(Default)]
pub struct Journal {
    done: Mutex<VecDeque<(String, Vec<Step>)>>,
}

impl Journal {
    /// Keeps what was done, and gives the id it is undone by; none when nothing was.
    pub fn note(&self, steps: Vec<Step>) -> Option<String> {
        self.note_under(None, steps)
    }

    /// The same under an id the window gave: what it gave the same one before is undone together with this.
    pub fn note_under(&self, id: Option<&str>, steps: Vec<Step>) -> Option<String> {
        if steps.is_empty() {
            return None;
        }
        let id = id.map_or_else(|| uuid::Uuid::now_v7().to_string(), str::to_string);
        let mut done = self.done.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, before)) = done.iter_mut().find(|(i, _)| *i == id) {
            before.extend(steps);
            return Some(id);
        }
        done.push_back((id.clone(), steps));
        while done.len() > KEPT {
            done.pop_front();
        }
        Some(id)
    }

    /// Takes out what was done under these ids, in the order it was done. All of them, or none (404).
    pub fn take(&self, ids: &[String]) -> Result<Vec<Step>> {
        let mut done = self.done.lock().unwrap_or_else(|e| e.into_inner());
        if ids.is_empty() || !ids.iter().all(|id| done.iter().any(|(i, _)| i == id)) {
            return Err(Error::NotFound("That can no longer be undone: Demido was started again since, or it was undone already.".into()));
        }
        let mut steps = Vec::new();
        done.retain_mut(|(i, s)| {
            let asked = ids.contains(i);
            if asked {
                steps.append(s);
            }
            !asked
        });
        Ok(steps)
    }
}

/// The places these steps are about.
pub fn places_of(steps: &[Step]) -> Vec<String> {
    let mut all: Vec<String> = steps.iter().flat_map(|s| s.places()).flatten().map(str::to_string).collect();
    all.sort();
    all.dedup();
    all
}

#[derive(Debug, Default, Serialize, ToSchema)]
#[schema(as = FilesUndone)]
pub struct Undone {
    /// What is there again, or there anew.
    pub entries: Vec<InPlace>,
    /// What has another path now.
    pub moves: Vec<MovedOn>,
    /// What could not be undone, and why.
    pub failed: Vec<Failed>,
    pub stopped: bool,
    /// The id this itself is undone by: to do it again.
    pub undo: Option<String>,
    /// Stopped half way: the id by which the rest is undone.
    pub left: Option<String>,
    #[serde(flatten)]
    pub links: Links,
    #[serde(skip)]
    pub touched: Touched,
}

/// Something that has another path now: what was open or being written goes on there.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = FileMovedOn)]
pub struct MovedOn {
    pub from: At,
    pub to: At,
}

/// What these steps moved, and where to.
pub(crate) fn moves_of(steps: &[Step]) -> Vec<MovedOn> {
    steps.iter().filter_map(|s| if let Step::Moved { from, to, .. } = s { Some(MovedOn { from: from.clone(), to: to.clone() }) } else { None }).collect()
}

/// Something as it is now, and in which place.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = FileInPlace)]
pub struct InPlace {
    pub place: String,
    pub entry: Entry,
}

/// Moves one thing: within a vault with its links, elsewhere as it is.
pub(crate) fn moved(vaults: &Vaults, sites: &Sites, from: &At, to: &At, update_links: Option<bool>, links: &mut Links, going: &Going) -> Result<Entry> {
    let (one, other) = (site(sites, &from.place)?, site(sites, &to.place)?);
    if from.place != to.place {
        return super::across(&one.root, &from.path, &other.root, &to.path, false, going);
    }
    let done = vaults.rename_with(&one.place, &from.path, &to.path, update_links, going)?;
    links.links_updated += done.updated;
    links.links_left += done.left;
    links.links_failed.extend(done.failed);
    Ok(done.entry)
}

/// Goes back over these steps, the last first.
pub fn undo(vaults: &Vaults, sites: &Sites, mut steps: Vec<Step>, going: &Going) -> Undone {
    let mut out = Undone::default();
    let mut back = Vec::new();
    going.of_things(steps.len());
    while let Some(step) = steps.pop() {
        if going.stopped() {
            steps.push(step);
            out.stopped = true;
            break;
        }
        let at = step.at().clone();
        going.at(at.name());
        match one(vaults, sites, &step, &mut out, going) {
            Ok(step) => back.extend(step),
            Err(Error::Stopped(_)) => {
                steps.push(step);
                out.stopped = true;
                break;
            }
            Err(why) => out.failed.push(Failed::of(&at, &why)),
        }
        going.thing_done();
    }
    out.moves = moves_of(&back);
    out.undo = vaults.journal().note(back);
    // Not lost with the stop: it can be gone on with.
    out.left = vaults.journal().note(steps);
    out
}

/// Undoes one step, and gives the one that leads forward again.
fn one(vaults: &Vaults, sites: &Sites, step: &Step, out: &mut Undone, going: &Going) -> Result<Option<Step>> {
    let came = |out: &mut Undone, at: &At, entry: Entry| {
        touch(&mut out.touched, at);
        out.entries.push(InPlace { place: at.place.clone(), entry });
    };
    Ok(Some(match step {
        Step::Moved { from, to, links } => {
            let entry = moved(vaults, sites, to, from, *links, &mut out.links, going)?;
            touch(&mut out.touched, to);
            came(out, from, entry);
            Step::Moved { from: to.clone(), to: from.clone(), links: *links }
        }
        Step::Came { at } => {
            let here = site(sites, &at.place)?;
            here.whole(vaults.places(), &at.path)?;
            let gone = super::delete_with(&here.root, &at.path, &here.kept_in, false, going)?;
            touch(&mut out.touched, at);
            Step::Went { at: at.clone(), id: gone.id }
        }
        Step::Went { at, id } => {
            let here = site(sites, &at.place)?;
            let entry = super::put_back(&here.root, &here.kept_in, id, false)?;
            came(out, at, entry);
            Step::Came { at: at.clone() }
        }
        Step::Folder { at, there: true } => {
            let here = site(sites, &at.place)?;
            // Something was put into it since: it stays, with that.
            if super::remove_empty(&here.root, &at.path)? {
                touch(&mut out.touched, at);
                Step::Folder { at: at.clone(), there: false }
            } else {
                return Ok(None);
            }
        }
        Step::Folder { at, there: false } => {
            let here = site(sites, &at.place)?;
            match super::make_folder(&here.root, &at.path) {
                Ok(entry) => came(out, at, entry),
                // What was in it came back first, and made it.
                Err(Error::Busy(_)) => {}
                Err(e) => return Err(e),
            }
            Step::Folder { at: at.clone(), there: true }
        }
    }))
}

/// A name for a sentence.
pub(crate) fn said(path: &str) -> String {
    named::for_the_eye(path)
}
