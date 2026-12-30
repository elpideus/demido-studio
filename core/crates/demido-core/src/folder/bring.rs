//! Things brought into a folder, moved or copied, one or many, from one place or several: and what becomes of what has
//! their names there already. Nothing is touched before the person has said it for every one of those. What is replaced
//! goes into the bin; a folder is put together with one of its name; and one thing that fails leaves the others.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::site::{At, Site, Sites, joined, site};
use super::undo::{Failed, InPlace, Links, MovedOn, Step, Touched, moved, moves_of, said, touch};
use super::work::Going;
use super::{Deleted, Entry};
use crate::vaults::Vaults;
use crate::{Error, Result};

/// So many of those that are there already are shown to be asked about; an answer for all covers the others too.
const ASKED: usize = 200;

/// What to do with something whose name is taken where it goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = FileThere)]
pub enum Rule {
    /// Ask the person: nothing at all is done until they said.
    #[default]
    Ask,
    /// This one takes its place, and that one goes into the bin. Of two folders: put together.
    Replace,
    /// Both stay: this one gets a name of its own.
    Both,
    /// This one stays where it is.
    Skip,
}

#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
#[schema(as = FilesToBring)]
pub struct Wanted {
    /// What moves, or is copied.
    pub things: Vec<At>,
    pub to_place: String,
    /// The folder there: empty for the place itself.
    #[serde(default)]
    pub to_folder: String,
    /// Copied: they stay where they are too.
    #[serde(default)]
    pub copy: bool,
    /// What to do with each that is there already, by the path it would have (`there` of an answer names them).
    #[serde(default)]
    pub there: HashMap<String, Rule>,
    /// And with every other one.
    #[serde(default)]
    pub rest: Rule,
    /// In a vault: whether the links to what moves are made to lead to its new place. Left out: as its settings say.
    #[serde(default)]
    pub update_links: Option<bool>,
    /// A name for this work: how far it is is told by it (`files.work`), and it is stopped by it.
    #[serde(default)]
    pub work: Option<String>,
}

/// Something that is there already.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = FileClash)]
pub struct Clash {
    /// The path it would have.
    pub path: String,
    pub from: At,
    pub new: Entry,
    pub old: Entry,
}

#[derive(Debug, Default, Serialize, ToSchema)]
#[schema(as = FilesBrought)]
pub struct Brought {
    pub entries: Vec<InPlace>,
    /// What moved, and where to: also what was in a folder that was put together with another.
    pub moves: Vec<MovedOn>,
    /// What is there already and was not said what to do with. When there is any, nothing was done.
    pub there: Vec<Clash>,
    /// How many more of those there are.
    pub there_more: usize,
    pub skipped: usize,
    pub failed: Vec<Failed>,
    /// The person stopped it: what was done before stays.
    pub stopped: bool,
    /// The id it is undone by.
    pub undo: Option<String>,
    #[serde(flatten)]
    pub links: Links,
    #[serde(skip)]
    pub touched: Touched,
}

enum Act {
    /// There is nothing of its name.
    Put { from: At, to: String },
    /// What is there goes into the bin.
    Over { from: At, to: String },
    /// A folder over a folder.
    Merge { from: At, to: String, inside: Vec<Act> },
}

struct Plan<'a> {
    vaults: &'a Vaults,
    sites: &'a Sites,
    wanted: &'a Wanted,
    to: &'a Site,
    /// The folder it goes to may hold Demido's own: each path is looked at.
    careful: bool,
    planned: HashSet<String>,
    out: Brought,
    things: usize,
}

impl Plan<'_> {
    fn of(&mut self, from: &At, to: String) -> Result<Option<Act>> {
        let source = site(self.sites, &from.place)?;
        if self.careful {
            self.to.whole(self.vaults.places(), &to)?;
        }
        let new = super::entry(&source.root, &from.path)?;
        let (real_from, real_to) = (super::real_itself(&source.root, &from.path)?, super::real_itself(&self.to.root, &to)?);
        if new.is_folder() && !new.link && real_to != real_from && real_to.starts_with(&real_from) {
            return Err(Error::Invalid(format!("\"{}\" cannot go inside itself.", said(&new.name))));
        }
        let taken = self.planned.contains(&to);
        let old = match super::entry(&self.to.root, &to) {
            Ok(old) => Some(old),
            Err(Error::NotFound(_)) => None,
            // A link whose end is away, or outside: it is there, and what it is nobody can say.
            Err(e) => match super::is_there(&self.to.root, &to) {
                Ok(true) => Some(Entry { name: new.name.clone(), path: to.clone(), kind: "file".into(), shown_as: None, size: 0, modified: None, link: true }),
                Ok(false) => None,
                Err(_) => return Err(e),
            },
        };
        let Some(old) = old.filter(|_| !taken) else {
            // Two of one name come together, from two folders: both are kept.
            let to = if taken { self.free(&to, "")? } else { to };
            return Ok(Some(self.put(from, to)));
        };
        if real_from == real_to {
            if !self.wanted.copy {
                self.out.skipped += 1;
                return Ok(None);
            }
            let to = self.free(&to, "copy")?;
            return Ok(Some(self.put(from, to)));
        }
        match self.wanted.there.get(&to).copied().unwrap_or(self.wanted.rest) {
            Rule::Ask => {
                if self.out.there.len() < ASKED {
                    self.out.there.push(Clash { path: to, from: from.clone(), new, old });
                } else {
                    self.out.there_more += 1;
                }
                Ok(None)
            }
            Rule::Skip => {
                self.out.skipped += 1;
                Ok(None)
            }
            Rule::Both => {
                let to = self.free(&to, "")?;
                Ok(Some(self.put(from, to)))
            }
            Rule::Replace if new.is_folder() && old.is_folder() && !new.link && !old.link => {
                let mut inside = Vec::new();
                for name in super::names_in(&source.root, &from.path)? {
                    let child = from.inside(&name);
                    match self.of(&child, joined(&to, &name)) {
                        Ok(act) => inside.extend(act),
                        Err(why) => self.out.failed.push(Failed::of(&child, &why)),
                    }
                }
                Ok(Some(Act::Merge { from: from.clone(), to, inside }))
            }
            Rule::Replace => {
                if real_from.starts_with(&real_to) {
                    return Err(Error::Invalid(format!("\"{}\" cannot take the place of the folder it is in.", said(&new.name))));
                }
                self.to.whole(self.vaults.places(), &to)?;
                self.planned.insert(to.clone());
                self.things += 1;
                Ok(Some(Act::Over { from: from.clone(), to }))
            }
        }
    }

    fn put(&mut self, from: &At, to: String) -> Act {
        self.planned.insert(to.clone());
        self.things += 1;
        Act::Put { from: from.clone(), to }
    }

    fn free(&self, to: &str, word: &str) -> Result<String> {
        super::free_path_but(&self.to.root, to, word, |path| self.planned.contains(path))
    }
}

/// Moves or copies them, or says what is there already.
pub fn bring(vaults: &Vaults, sites: &Sites, wanted: &Wanted, going: &Going) -> Result<Brought> {
    let to = site(sites, &wanted.to_place)?;
    let folder = wanted.to_folder.trim_matches('/');
    to.reach(vaults.places(), folder)?;
    let real_to = super::real(&to.root, folder)?;
    if !real_to.is_dir() {
        return Err(Error::NotFound(format!("There is no folder \"{}\" there.", said(folder))));
    }
    let mut plan = Plan { vaults, sites, wanted, to, careful: vaults.places().holds_demido(&real_to), planned: HashSet::new(), out: Brought::default(), things: 0 };
    let mut acts = Vec::new();
    for thing in outermost(&wanted.things) {
        let act = site(sites, &thing.place).and_then(|s| s.whole(vaults.places(), &thing.path)).and_then(|()| {
            if thing.path.is_empty() {
                return Err(Error::Invalid("A place itself is not moved here: choose what is in it.".into()));
            }
            plan.of(&thing, joined(folder, thing.name()))
        });
        match act {
            Ok(act) => acts.extend(act),
            Err(why) => plan.out.failed.push(Failed::of(&thing, &why)),
        }
    }
    let (mut out, things) = (plan.out, plan.things);
    if !out.there.is_empty() {
        // Nothing yet: what failed is told when it is done.
        return Ok(Brought { there: out.there, there_more: out.there_more, ..Brought::default() });
    }
    going.of_things(things);
    if wanted.copy {
        going.expect(acts.iter().map(|a| size_of(sites, a)).sum());
    }
    let mut steps = Vec::new();
    for act in &acts {
        if !act_out(vaults, sites, wanted, act, true, &mut out, &mut steps, going) {
            out.stopped = true;
            break;
        }
    }
    out.moves = moves_of(&steps);
    out.undo = vaults.journal().note(steps);
    Ok(out)
}

/// Chosen things without those that lie in another one that is chosen: they go with it.
pub(crate) fn outermost(things: &[At]) -> Vec<At> {
    let all: Vec<At> = things.iter().map(|t| At::new(&t.place, &t.path)).collect();
    let mut seen = HashSet::new();
    all.iter().filter(|t| !all.iter().any(|o| o.place == t.place && t.path.strip_prefix(&o.path).is_some_and(|rest| rest.starts_with('/')))).filter(|t| seen.insert((*t).clone())).cloned().collect()
}

fn size_of(sites: &Sites, act: &Act) -> u64 {
    match act {
        Act::Put { from, .. } | Act::Over { from, .. } => site(sites, &from.place).map(|s| super::weight(&s.root, &from.path)).unwrap_or(0),
        Act::Merge { inside, .. } => inside.iter().map(|a| size_of(sites, a)).sum(),
    }
}

/// Does one of them. False when the person stopped it.
#[allow(clippy::too_many_arguments)]
fn act_out(vaults: &Vaults, sites: &Sites, wanted: &Wanted, act: &Act, shown: bool, out: &mut Brought, steps: &mut Vec<Step>, going: &Going) -> bool {
    if going.stopped() {
        return false;
    }
    let (from, to) = match act {
        Act::Put { from, to } | Act::Over { from, to } | Act::Merge { from, to, .. } => (from, At { place: wanted.to_place.clone(), path: to.clone() }),
    };
    if let Act::Merge { inside, .. } = act {
        for act in inside {
            if !act_out(vaults, sites, wanted, act, false, out, steps, going) {
                return false;
            }
        }
        let entry = site(sites, &to.place).and_then(|s| super::entry(&s.root, &to.path));
        if let (true, Ok(entry)) = (shown, entry) {
            out.entries.push(InPlace { place: to.place.clone(), entry });
        }
        touch(&mut out.touched, &to);
        // All of it went: the folder it was in goes too. What was left out stays in it.
        if !wanted.copy && site(sites, &from.place).and_then(|s| super::remove_empty(&s.root, &from.path)).unwrap_or(false) {
            touch(&mut out.touched, from);
            steps.push(Step::Folder { at: from.clone(), there: false });
        }
        return true;
    }
    going.at(from.name());
    match one(vaults, sites, wanted, from, &to, matches!(act, Act::Over { .. }), &mut out.links, steps, going) {
        Ok(entry) => {
            touch(&mut out.touched, &to);
            if !wanted.copy {
                touch(&mut out.touched, from);
            }
            if shown {
                out.entries.push(InPlace { place: to.place.clone(), entry });
            }
        }
        Err(Error::Stopped(_)) => return false,
        Err(why) => out.failed.push(Failed::of(from, &why)),
    }
    going.thing_done();
    true
}

#[allow(clippy::too_many_arguments)]
fn one(vaults: &Vaults, sites: &Sites, wanted: &Wanted, from: &At, to: &At, over: bool, links: &mut Links, steps: &mut Vec<Step>, going: &Going) -> Result<Entry> {
    let (source, target) = (site(sites, &from.place)?, site(sites, &to.place)?);
    let came = |wanted: &Wanted| if wanted.copy { Step::Came { at: to.clone() } } else { Step::Moved { from: from.clone(), to: to.clone(), links: wanted.update_links } };
    if !over {
        let entry = if wanted.copy { super::across(&source.root, &from.path, &target.root, &to.path, true, going)? } else { moved(vaults, sites, from, to, wanted.update_links, links, going)? };
        steps.push(came(wanted));
        return Ok(entry);
    }
    if wanted.copy {
        // Whole beside it first: the old one leaves only for one that is there.
        let (entry, gone) = super::copy_over(&source.root, &from.path, &target.root, &to.path, &target.kept_in, going)?;
        steps.extend([Step::Went { at: to.clone(), id: gone.id }, came(wanted)]);
        return Ok(entry);
    }
    let gone = super::delete_with(&target.root, &to.path, &target.kept_in, false, going)?;
    match moved(vaults, sites, from, to, wanted.update_links, links, going) {
        Ok(entry) => {
            steps.extend([Step::Went { at: to.clone(), id: gone.id }, came(wanted)]);
            Ok(entry)
        }
        Err(why) => {
            // The old one comes back; if even that does not go, it is in the bin, and can be undone from there.
            if super::put_back(&target.root, &target.kept_in, &gone.id, false).is_err() {
                steps.push(Step::Went { at: to.clone(), id: gone.id });
            }
            Err(why)
        }
    }
}

/* ───────── deleting several ───────── */

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[schema(as = FilesToDelete)]
pub struct ToDelete {
    pub things: Vec<At>,
    /// Removed with nothing kept, as the person asked.
    #[serde(default)]
    pub for_good: bool,
    #[serde(default)]
    pub work: Option<String>,
}

#[derive(Debug, Default, Serialize, ToSchema)]
#[schema(as = FilesDeleted)]
pub struct Gone {
    pub gone: Vec<GoneFrom>,
    pub failed: Vec<Failed>,
    /// Of those that failed, the ones that only are too large to be kept: they can be deleted for good.
    pub too_large: Vec<At>,
    pub stopped: bool,
    pub undo: Option<String>,
    #[serde(skip)]
    pub touched: Touched,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = FileDeletedFrom)]
pub struct GoneFrom {
    pub place: String,
    #[serde(flatten)]
    pub deleted: Deleted,
}

/// Deletes them: into the bin of each one's place, or for good.
pub fn delete(vaults: &Vaults, sites: &Sites, wanted: &ToDelete, going: &Going) -> Gone {
    let mut out = Gone::default();
    let mut steps = Vec::new();
    let things = outermost(&wanted.things);
    going.of_things(things.len());
    for thing in things {
        if going.stopped() {
            out.stopped = true;
            break;
        }
        going.at(thing.name());
        let done = site(sites, &thing.place).and_then(|s| {
            s.whole(vaults.places(), &thing.path)?;
            super::delete_with(&s.root, &thing.path, &s.kept_in, wanted.for_good, going)
        });
        match done {
            Ok(deleted) => {
                touch(&mut out.touched, &thing);
                if deleted.kept {
                    steps.push(Step::Went { at: thing.clone(), id: deleted.id.clone() });
                }
                out.gone.push(GoneFrom { place: thing.place.clone(), deleted });
            }
            Err(Error::Stopped(_)) => {
                out.stopped = true;
                break;
            }
            Err(why) => {
                if matches!(why, Error::Busy(_)) {
                    out.too_large.push(thing.clone());
                }
                out.failed.push(Failed::of(&thing, &why));
            }
        }
        going.thing_done();
    }
    out.undo = vaults.journal().note(steps);
    out
}

/// A file that arrived, given its name in a folder: as the rule says when that is taken. `undo`: the id it is undone by,
/// with others of the same one.
pub fn arrived(vaults: &Vaults, target: &Site, arriving: super::Arriving, rule: Rule, changed: Option<std::time::SystemTime>, undo: Option<&str>) -> Result<(Option<Entry>, Option<String>)> {
    let to = At::new(&target.place.id, &arriving.path());
    let there = super::is_there(&target.root, &to.path)?;
    let (entry, steps) = match rule {
        Rule::Skip if there => return Ok((None, None)),
        Rule::Both if there => {
            let entry = arriving.named(&super::free_path(&target.root, &to.path, "")?)?.whole(changed)?;
            let steps = vec![Step::Came { at: At::new(&to.place, &entry.path) }];
            (entry, steps)
        }
        Rule::Replace if there => {
            if super::entry(&target.root, &to.path).is_ok_and(|old| old.is_folder() && !old.link) {
                return Err(Error::Invalid(format!("\"{}\" is a folder there, and a file does not take its place.", said(&to.path))));
            }
            let (entry, gone) = arriving.over(&target.kept_in, changed)?;
            (entry, vec![Step::Went { at: to.clone(), id: gone.id }, Step::Came { at: to }])
        }
        _ => (arriving.whole(changed)?, vec![Step::Came { at: to }]),
    };
    Ok((Some(entry), vaults.journal().note_under(undo, steps)))
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use super::super::undo::{self, Undone};
    use super::*;
    use crate::db::Db;
    use crate::events::EventLog;
    use crate::places::Places;
    use crate::testing::TempDir;

    /// Two places beside Demido's own folder, each with its bin.
    struct Two {
        dir: TempDir,
        vaults: Vaults,
        sites: Sites,
        one: String,
        two: String,
    }

    impl Two {
        fn new(kind: &str) -> Self {
            let dir = TempDir::new("demido-bring");
            let home = dir.join("demido");
            for folder in [&home, &dir.join("one"), &dir.join("two")] {
                std::fs::create_dir_all(folder).unwrap();
            }
            let db = Arc::new(Db::memory().unwrap());
            let events = Arc::new(EventLog::new(db.clone()));
            let vaults = Vaults::new(Arc::new(Places::new(db, &home)), events, home.join("deleted"));
            let mut sites = Sites::new();
            let mut ids = Vec::new();
            for name in ["one", "two"] {
                let place = vaults.places().add(&dir.join(name).display().to_string(), None, kind).unwrap();
                ids.push(place.id.clone());
                sites.insert(place.id.clone(), Site { root: dir.join(name), kept_in: home.join("deleted").join(&place.id), place });
            }
            let two = ids.pop().unwrap();
            Self { dir, vaults, sites, one: ids.pop().unwrap(), two }
        }
        fn write(&self, path: &str, text: &str) {
            let at = self.dir.join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
        /// Every file under both places with what is in it, and every empty folder: what a person would find there.
        fn all(&self) -> Vec<(String, String)> {
            fn go(at: &Path, name: &str, out: &mut Vec<(String, String)>) {
                let mut inside: Vec<_> = std::fs::read_dir(at).unwrap().map(|e| e.unwrap()).collect();
                inside.sort_by_key(|e| e.file_name());
                if inside.is_empty() {
                    out.push((format!("{name}/"), String::new()));
                }
                for e in inside {
                    let name = format!("{name}/{}", e.file_name().to_string_lossy());
                    if e.file_type().unwrap().is_dir() { go(&e.path(), &name, out) } else { out.push((name, std::fs::read_to_string(e.path()).unwrap())) }
                }
            }
            let mut out = Vec::new();
            for name in ["one", "two"] {
                go(&self.dir.join(name), name, &mut out);
            }
            out
        }
        fn wanted(&self, paths: &[&str], to_folder: &str, copy: bool, rest: Rule) -> Wanted {
            Wanted { things: paths.iter().map(|p| At::new(&self.one, p)).collect(), to_place: self.two.clone(), to_folder: to_folder.into(), copy, rest, ..Wanted::default() }
        }
        fn bring(&self, wanted: &Wanted) -> Brought {
            bring(&self.vaults, &self.sites, wanted, &Going::unseen()).unwrap()
        }
        fn undo(&self, id: &Option<String>) -> Undone {
            let steps = self.vaults.journal().take(&[id.clone().expect("it can be undone")]).unwrap();
            undo::undo(&self.vaults, &self.sites, steps, &Going::unseen())
        }
    }

    #[test]
    fn nothing_is_touched_before_the_person_said_what_becomes_of_each_that_is_there() {
        let t = Two::new("folder");
        for (path, text) in [("one/a.txt", "new a"), ("one/b.txt", "new b"), ("one/c.txt", "c"), ("two/a.txt", "old a"), ("two/b.txt", "old b")] {
            t.write(path, text);
        }
        let before = t.all();
        let mut wanted = t.wanted(&["a.txt", "b.txt", "c.txt"], "", false, Rule::Ask);
        let asked = t.bring(&wanted);
        assert_eq!(asked.there.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["a.txt", "b.txt"]);
        assert!(asked.entries.is_empty() && asked.undo.is_none());
        assert_eq!(t.all(), before, "also what nothing stands in the way of waits");
        // Said for one only: the other is asked about still, and nothing is done yet.
        wanted.there.insert("a.txt".into(), Rule::Replace);
        assert_eq!(t.bring(&wanted).there.len(), 1);
        assert_eq!(t.all(), before);
        wanted.there.insert("b.txt".into(), Rule::Both);
        let done = t.bring(&wanted);
        assert!(done.failed.is_empty() && done.there.is_empty(), "{done:?}");
        let now = t.all();
        assert!(now.contains(&("two/a.txt".into(), "new a".into())) && now.contains(&("two/b.txt".into(), "old b".into())) && now.contains(&("two/c.txt".into(), "c".into())));
        assert_eq!(now.iter().filter(|(_, text)| text == "new b").count(), 1, "both of them are kept: {now:?}");
        // Undone: what was replaced comes back out of the bin, and all is as it was. Done again, and undone again.
        let undone = t.undo(&done.undo);
        assert!(undone.failed.is_empty(), "{undone:?}");
        assert_eq!(t.all(), before);
        let again = t.undo(&undone.undo);
        assert_eq!(t.all(), now);
        t.undo(&again.undo);
        assert_eq!(t.all(), before);
        assert!(t.vaults.journal().take(&[done.undo.unwrap()]).is_err(), "what was undone is not undone twice");
    }

    #[test]
    fn a_folder_is_put_together_with_one_of_its_name_and_comes_apart_again() {
        let t = Two::new("folder");
        for (path, text) in
            [("one/trip/a.txt", "new"), ("one/trip/in/deep.txt", "deep"), ("one/trip/kept.txt", "mine"), ("two/trip/a.txt", "old"), ("two/trip/there.txt", "there"), ("two/trip/kept.txt", "theirs")]
        {
            t.write(path, text);
        }
        let before = t.all();
        let mut wanted = t.wanted(&["trip"], "", false, Rule::Replace);
        wanted.there.insert("trip/kept.txt".into(), Rule::Skip);
        let done = t.bring(&wanted);
        assert_eq!((done.skipped, done.failed.len(), done.entries.len()), (1, 0, 1), "{done:?}");
        let now = t.all();
        for (path, text) in [("one/trip/kept.txt", "mine"), ("two/trip/a.txt", "new"), ("two/trip/in/deep.txt", "deep"), ("two/trip/there.txt", "there"), ("two/trip/kept.txt", "theirs")] {
            assert!(now.contains(&(path.into(), text.into())), "{path}: {now:?}");
        }
        assert_eq!(now.len(), 5);
        t.undo(&done.undo);
        assert_eq!(t.all(), before);
        // With nothing left out, the folder it came from goes as well, and comes back.
        let done = t.bring(&t.wanted(&["trip"], "", false, Rule::Replace));
        assert!(!t.dir.join("one/trip").exists());
        t.undo(&done.undo);
        assert_eq!(t.all(), before);
    }

    #[test]
    fn what_cannot_be_done_leaves_the_others_and_loses_nothing() {
        let t = Two::new("folder");
        for (path, text) in [("one/box/in/x.txt", "x"), ("one/a.txt", "a"), ("two/a.txt/under.txt", "a folder of that name")] {
            t.write(path, text);
        }
        // Into itself, one that is not there, and one that goes.
        let mut wanted = t.wanted(&["box", "gone.txt", "a.txt"], "box/in", false, Rule::Ask);
        wanted.to_place = t.one.clone();
        let done = t.bring(&wanted);
        assert_eq!(done.failed.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["box", "gone.txt"]);
        assert_eq!(std::fs::read_to_string(t.dir.join("one/box/in/a.txt")).unwrap(), "a");
        assert!(done.failed.iter().all(|f| !f.why.contains("os error")), "{:?}", done.failed);
        t.undo(&done.undo);
        // A file over a folder of its name: the folder is in the bin, whole, and comes back.
        let before = t.all();
        let done = t.bring(&t.wanted(&["a.txt"], "", true, Rule::Replace));
        assert_eq!(std::fs::read_to_string(t.dir.join("two/a.txt")).unwrap(), "a");
        t.undo(&done.undo);
        assert_eq!(t.all(), before);
        // What is in a chosen folder goes with it, once; and a copy beside itself gets another name.
        let mut wanted = t.wanted(&["box", "box/in/x.txt"], "", true, Rule::Ask);
        wanted.to_place = t.one.clone();
        let done = t.bring(&wanted);
        assert_eq!((done.entries.len(), done.failed.len(), done.there.len()), (1, 0, 0), "{done:?}");
        assert_ne!(done.entries[0].entry.path, "box");
    }

    #[test]
    fn what_changed_since_is_not_written_over_when_something_is_undone() {
        let t = Two::new("folder");
        t.write("one/a.txt", "a");
        t.write("one/b.txt", "b");
        let done = t.bring(&t.wanted(&["a.txt", "b.txt"], "", false, Rule::Ask));
        t.write("one/a.txt", "written since");
        let undone = t.undo(&done.undo);
        assert_eq!(undone.failed.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);
        let now = t.all();
        for (path, text) in [("one/a.txt", "written since"), ("one/b.txt", "b"), ("two/a.txt", "a")] {
            assert!(now.contains(&(path.into(), text.into())), "{path}: {now:?}");
        }
    }

    #[test]
    fn a_note_that_moves_takes_its_links_and_undoing_leads_them_back() {
        let t = Two::new("vault");
        t.write("one/Beds.md", "x");
        t.write("one/Plan.md", "See [[Beds]] and [[old/Beds|those]].");
        t.write("one/old/keep.md", "k");
        let mut wanted = t.wanted(&["Beds.md"], "old", false, Rule::Ask);
        wanted.to_place = t.one.clone();
        t.vaults.index(&t.sites[&t.one].place).unwrap();
        let done = t.bring(&wanted);
        assert_eq!(done.moves, [MovedOn { from: At::new(&t.one, "Beds.md"), to: At::new(&t.one, "old/Beds.md") }]);
        t.undo(&done.undo);
        assert!(std::fs::read_to_string(t.dir.join("one/Plan.md")).unwrap().starts_with("See [[Beds]]"));
        assert!(t.dir.join("one/Beds.md").exists() && !t.dir.join("one/old/Beds.md").exists());
    }

    #[test]
    fn several_are_deleted_and_come_back_together_and_one_deleted_for_good_does_not() {
        let t = Two::new("folder");
        for path in ["one/a.txt", "one/box/x.txt", "one/b.txt"] {
            t.write(path, path);
        }
        let before = t.all();
        let delete_ = |paths: &[&str], for_good| delete(&t.vaults, &t.sites, &ToDelete { things: paths.iter().map(|p| At::new(&t.one, p)).collect(), for_good, work: None }, &Going::unseen());
        let gone = delete_(&["a.txt", "box", "box/x.txt", "never.txt"], false);
        assert_eq!((gone.gone.len(), gone.failed.len(), gone.too_large.len()), (2, 1, 0), "{gone:?}");
        assert!(!t.dir.join("one/box").exists());
        t.undo(&gone.undo);
        assert_eq!(t.all(), before);
        assert!(delete_(&["b.txt"], true).undo.is_none());
        assert!(!t.dir.join("one/b.txt").exists());
    }

    #[test]
    fn what_was_stopped_leaves_what_was_done_and_no_half_of_the_next() {
        let t = Two::new("folder");
        t.write("one/a.txt", "a");
        let works = Arc::new(super::super::work::Works::default());
        let events = Arc::new(EventLog::new(Arc::new(Db::memory().unwrap())));
        let held = works.begin(Some("w"), "copy", &events).unwrap();
        assert!(works.stop("w"));
        let before = t.all();
        let done = bring(&t.vaults, &t.sites, &t.wanted(&["a.txt"], "", true, Rule::Ask), &held).unwrap();
        assert!(done.stopped && done.entries.is_empty() && done.undo.is_none(), "{done:?}");
        assert_eq!(t.all(), before);
        // An undo that is stopped can be gone on with.
        let copied = t.bring(&t.wanted(&["a.txt"], "", true, Rule::Ask));
        let steps = t.vaults.journal().take(&[copied.undo.unwrap()]).unwrap();
        let half = undo::undo(&t.vaults, &t.sites, steps, &held);
        assert!(half.stopped && half.entries.is_empty() && half.undo.is_none(), "{half:?}");
        assert!(t.dir.join("two/a.txt").exists());
        t.undo(&half.left);
        assert_eq!(t.all(), before);
    }

    #[test]
    fn a_file_that_arrives_does_as_was_said_and_those_of_one_id_are_undone_together() {
        let t = Two::new("folder");
        t.write("one/a.txt", "old");
        let site = &t.sites[&t.one];
        let send = |path: &str, text: &str, rule| {
            use std::io::Write;
            let mut arriving = super::super::Arriving::at(&site.root, path)?;
            arriving.file().unwrap().write_all(text.as_bytes())?;
            arrived(&t.vaults, site, arriving, rule, None, Some("mine"))
        };
        let before = t.all();
        assert!(send("a.txt", "new", Rule::Ask).is_err(), "not over what is there unless it was said");
        assert_eq!(send("a.txt", "new", Rule::Skip).unwrap().0, None);
        assert_eq!(t.all(), before, "nothing is left beside it");
        send("a.txt", "new", Rule::Replace).unwrap();
        let (both, id) = send("a.txt", "third", Rule::Both).unwrap();
        assert_ne!(both.unwrap().path, "a.txt");
        send("in/b.txt", "b", Rule::Ask).unwrap();
        assert_eq!((std::fs::read_to_string(t.dir.join("one/a.txt")).unwrap().as_str(), id.as_deref()), ("new", Some("mine")));
        t.undo(&id);
        assert_eq!(std::fs::read_to_string(t.dir.join("one/a.txt")).unwrap(), "old");
        assert!(!t.dir.join("one/in/b.txt").exists());
    }
}
