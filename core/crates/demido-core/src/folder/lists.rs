//! A folder of thousands is given to the window in parts. The parts are of one reading of it: read again for each, a file
//! made in between would push the others along, and one would be seen twice, or never.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::Listing;
use super::order::Order;

/// So many things are in one part, unless the window asks for another number.
pub const PART: usize = 2_000;
/// And at most so many.
pub const MOST: usize = 20_000;
/// The readings kept: a window with two folders side by side, and another.
const KEPT: usize = 4;

/// Which reading it is: of which folder, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub root: PathBuf,
    pub path: String,
    pub hidden: bool,
    pub order: Order,
}

#[derive(Default)]
pub struct Lists {
    kept: Mutex<VecDeque<(Key, Arc<Listing>)>>,
}

impl Lists {
    /// Keeps a reading that is given in parts.
    pub fn keep(&self, key: Key, listing: Arc<Listing>) {
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|(k, _)| *k != key);
        kept.push_back((key, listing));
        while kept.len() > KEPT {
            kept.pop_front();
        }
    }

    /// The reading a part was given of.
    pub fn get(&self, key: &Key, mark: &str) -> Option<Arc<Listing>> {
        let kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.iter().find(|(k, l)| k == key && l.mark == mark).map(|(_, l)| l.clone())
    }
}
