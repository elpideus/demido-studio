//! A search of the mail Demido keeps: who it is from and to, its subject, and its text once it was read, or the first words
//! of it before that. Nothing is asked of a mail server: the search across all of Demido (`search_all`) reads this.

use std::collections::HashMap;

use super::{COLUMN_COUNT, COLUMNS, Mail, Summary, summary_row};
use crate::Result;
use crate::sessions::find::{Query, fold_into};

/// The mail a search found.
pub(crate) struct Found {
    /// The newest, each with its text, or with the first words of it where it was not read yet.
    pub mail: Vec<(Summary, Option<String>)>,
    /// How many there are.
    pub count: usize,
    /// All of it was looked at: the search was not ended before.
    pub whole: bool,
}

impl Mail {
    /// The kept mail that has all the words, in one account or in all, the newest first. Of one never opened, its first
    /// words are known. A message kept in several
    /// folders (Gmail's inbox and its All Mail) is found once, in the inbox when it is there. Ended where it is once
    /// `stopped`.
    pub(crate) fn find_kept(&self, account: Option<&str>, q: &Query, most: usize, stopped: &dyn Fn() -> bool) -> Result<Found> {
        let mut out = Found { mail: Vec::new(), count: 0, whole: true };
        if q.words.is_empty() || q.of_sessions() {
            return Ok(out);
        }
        self.db.reading(|c| {
            let mut read = c.prepare("SELECT rowid, coalesce(date, 0), message_id, upper(folder) = 'INBOX', account, from_who, to_who, cc_who, subject, coalesce(text, preview) FROM email_messages NOT INDEXED WHERE ?1 IS NULL OR account = ?1")?;
            let mut rows = read.query([account])?;
            let (mut whole, mut folded, mut n) = (String::new(), String::new(), 0usize);
            let mut found: Vec<(i64, i64)> = Vec::new();
            let mut known: HashMap<(String, String), usize> = HashMap::new();
            while let Some(r) = rows.next()? {
                n += 1;
                if n.is_multiple_of(64) && stopped() {
                    out.whole = false;
                    break;
                }
                whole.clear();
                for i in 5..=9 {
                    if let Some(part) = r.get_ref(i)?.as_str_or_null()? {
                        whole.push_str(part);
                        whole.push('\n');
                    }
                }
                fold_into(&mut folded, &whole);
                if !q.in_text(&folded) {
                    continue;
                }
                let this = (r.get(1)?, r.get(0)?);
                match r.get::<_, Option<String>>(2)?.filter(|id| !id.is_empty()) {
                    Some(id) => match known.entry((r.get(4)?, id)) {
                        std::collections::hash_map::Entry::Occupied(there) => {
                            if r.get(3)? {
                                found[*there.get()] = this;
                            }
                        }
                        std::collections::hash_map::Entry::Vacant(new) => {
                            new.insert(found.len());
                            found.push(this);
                        }
                    },
                    None => found.push(this),
                }
            }
            out.count = found.len();
            found.sort_unstable_by(|a, b| b.cmp(a));
            let mut one = c.prepare(&format!("SELECT {COLUMNS}, coalesce(text, preview) FROM email_messages WHERE rowid = ?1"))?;
            for (_, row) in found.into_iter().take(most) {
                // One deleted since is not shown.
                match one.query_row([row], |r| Ok((summary_row(r)?, r.get(COLUMN_COUNT)?))) {
                    Ok(mail) => out.mail.push(mail),
                    Err(rusqlite::Error::QueryReturnedNoRows) => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(())
        })?;
        Ok(out)
    }
}
