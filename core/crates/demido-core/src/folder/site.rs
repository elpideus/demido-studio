//! A place as the work on its files needs it: where it is, where what is deleted from it is kept, and what of it nobody
//! reaches (Demido's own folder, when the place holds it: the person's home does).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::places::{Place, Places};
use crate::{Error, Result};

/// Something in a place.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[schema(as = FileAt)]
pub struct At {
    /// The place's id.
    pub place: String,
    /// Its path there, as a listing gives it.
    pub path: String,
}

impl At {
    pub fn new(place: &str, path: &str) -> Self {
        Self { place: place.into(), path: path.trim_matches('/').into() }
    }

    /// The name at its end.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// The folder it is in: empty for the place itself.
    pub fn parent(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |(parent, _)| parent)
    }

    /// Something in it, by its name.
    pub fn inside(&self, name: &str) -> At {
        At { place: self.place.clone(), path: joined(&self.path, name) }
    }
}

/// A name in a folder of a place.
pub fn joined(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") }
}

#[derive(Clone, Debug)]
pub struct Site {
    pub place: Place,
    pub root: PathBuf,
    pub kept_in: PathBuf,
}

impl Site {
    /// Whether a path may be opened, written or listed: not when it leads into Demido's own folder.
    pub fn reach(&self, places: &Places, path: &str) -> Result<()> {
        not_demidos(places, &super::real(&self.root, path)?)
    }

    /// And whether it may be moved, copied or deleted: not when Demido's folder lies in it, for Demido would go with it.
    pub fn whole(&self, places: &Places, path: &str) -> Result<()> {
        // The thing itself: a link that leads nowhere is deleted as any other.
        let real = super::real_itself(&self.root, path)?;
        not_demidos(places, &real)?;
        if places.holds_demido(&real) {
            return Err(Error::Invalid("Demido's own folder is in it: its database and keys are there, so it is not moved, copied or deleted from here.".into()));
        }
        Ok(())
    }
}

pub fn not_demidos(places: &Places, real: &Path) -> Result<()> {
    if places.outside_demido(real) {
        return Ok(());
    }
    Err(Error::Invalid("That is Demido's own folder: its database and keys are there, and Files does not reach into it.".into()))
}

/// The places a piece of work is about, by their ids.
pub type Sites = HashMap<String, Site>;

pub fn site<'a>(sites: &'a Sites, id: &str) -> Result<&'a Site> {
    sites.get(id).ok_or_else(|| Error::NotFound("That place is not there now.".into()))
}
