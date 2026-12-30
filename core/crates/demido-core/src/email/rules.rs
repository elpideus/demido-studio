//! What is done with new mail as it comes (DECISIONS Y30): the person's own rules, and the mail of those they blocked. Only
//! Demido does it, while it runs, when it sees the mail; the mail server knows nothing of it. Nothing here deletes for
//! good, and every move can be seen where it went.

use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use super::{Account, Mail, Summary, addresses};
use crate::sessions::find::fold;
use crate::{Error, Result, now_ms};

/// What new mail is looked at for, and what is done with it. All that is said must be so.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = EmailRule)]
#[serde(default)]
pub struct Rule {
    pub id: String,
    /// One account's mail; `null`: every account's.
    pub account: Option<String>,
    pub from: String,
    pub to: String,
    pub subject: String,
    /// In the subject or the first lines.
    pub words: String,
    pub has_files: bool,
    /// The folder it goes to, or what the folder is for: `role:archive`, `role:trash`, `role:junk`.
    pub move_to: Option<String>,
    pub read: bool,
    pub star: bool,
    pub on: bool,
    /// How often it was used, and when last.
    pub used: i64,
    pub used_at: Option<i64>,
}

impl Rule {
    /// Whether a message is one it is for.
    fn fits(&self, m: &Summary) -> bool {
        // Several, set off by commas: one of them is enough.
        let one_of = |wanted: &str, texts: &[&str]| {
            let wanted: Vec<String> = wanted.split(',').map(|w| fold(w.trim())).filter(|w| !w.is_empty()).collect();
            wanted.is_empty() || texts.iter().map(|t| fold(t)).any(|t| wanted.iter().any(|w| t.contains(w)))
        };
        one_of(&self.from, &[&m.from])
            && one_of(&self.to, &[&m.to, &m.cc])
            && one_of(&self.subject, &[&m.subject])
            && one_of(&self.words, &[&m.subject, m.preview.as_deref().unwrap_or_default()])
            && (!self.has_files || m.has_files)
    }

    fn checked(&self) -> Result<()> {
        if [&self.from, &self.to, &self.subject, &self.words].iter().all(|t| t.trim().trim_matches(',').is_empty()) && !self.has_files {
            return Err(Error::Invalid("Say which mail the rule is for: who it is from or to, or words in it.".into()));
        }
        if self.move_to.as_deref().is_none_or(|m| m.trim().is_empty()) && !self.read && !self.star {
            return Err(Error::Invalid("Say what the rule does with that mail.".into()));
        }
        Ok(())
    }
}

impl Mail {
    /// The rules, in the order they are gone through.
    pub fn rules(&self) -> Result<Vec<Rule>> {
        self.db.with(|c| {
            c.prepare("SELECT id, account, rule, is_on, used, used_at FROM email_rules ORDER BY place, rowid")?
                .query_map([], |r| {
                    let rule: Rule = serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or_default();
                    Ok(Rule { id: r.get(0)?, account: r.get(1)?, on: r.get(3)?, used: r.get(4)?, used_at: r.get(5)?, ..rule })
                })?
                .collect()
        })
    }

    /// Keeps a rule: a new one, at the end, or a changed one where it was.
    pub fn keep_rule(&self, rule: &Rule) -> Result<Rule> {
        rule.checked()?;
        if let Some(account) = &rule.account {
            self.account(account)?;
        }
        let id = if rule.id.trim().is_empty() { uuid::Uuid::new_v4().simple().to_string()[..12].to_string() } else { rule.id.clone() };
        let said = serde_json::to_string(rule)?;
        self.db.with(|c| {
            c.execute(
                "INSERT INTO email_rules (id, account, place, rule, is_on) VALUES (?1, ?2, (SELECT coalesce(max(place), 0) + 1 FROM email_rules), ?3, ?4)
                 ON CONFLICT (id) DO UPDATE SET account = excluded.account, rule = excluded.rule, is_on = excluded.is_on",
                rusqlite::params![id, rule.account, said, rule.on],
            )
        })?;
        self.events.append("email.rules", Some(&id), json!({ "on": rule.on }))?;
        self.rules()?.into_iter().find(|r| r.id == id).ok_or_else(|| Error::Other("The rule was not kept.".into()))
    }

    pub fn forget_rule(&self, id: &str) -> Result<()> {
        if self.db.with(|c| c.execute("DELETE FROM email_rules WHERE id = ?1", [id]))? == 0 {
            return Err(Error::NotFound("There is no such rule any more.".into()));
        }
        self.events.append("email.rules", Some(id), json!({ "gone": true }))?;
        Ok(())
    }

    /// Goes by the rules with mail that just came to an inbox. What is still in the inbox, as it is now.
    pub(super) async fn by_the_rules(&self, account: &Account, arrived: Vec<Summary>) -> Result<Vec<Summary>> {
        let rules: Vec<Rule> = self.rules()?.into_iter().filter(|r| r.on && r.account.as_ref().is_none_or(|a| *a == account.id)).collect();
        let mut blocked = Vec::new();
        let mut rest = Vec::new();
        for m in arrived {
            let from = addresses(&m.from).into_iter().next().unwrap_or_default().to_lowercase();
            let is = self.one("SELECT blocked FROM email_people WHERE address = ?1", [&from], |r| r.get::<_, bool>(0))?.unwrap_or(false);
            if is { blocked.push(m.uid) } else { rest.push(m) }
        }
        if !blocked.is_empty() && account.incoming != "pop3" {
            let moved = async { self.move_message(&account.id, "INBOX", &blocked, &self.folder_for_or_new(&account.id, "junk").await?).await };
            if let Err(e) = moved.await {
                // They stay where they are, and hide no other mail.
                tracing::warn!("Mail of somebody blocked could not be moved to the spam folder: {e}");
            }
        }
        for rule in rules {
            self.go_by(account, &rule, &mut rest).await?;
        }
        Ok(rest)
    }

    /// A folder is called something else: the rules that name it, or one in it, name it so. `inner`: what the names of those
    /// in it begin with. A rule for every account goes along where no other account has a folder of that name.
    pub(super) fn rules_follow(&self, account: &str, name: &str, inner: &str, to: &str) -> Result<()> {
        for rule in self.rules()? {
            let Some(named) = rule.move_to.as_deref() else { continue };
            let new = match named.strip_prefix(inner) {
                Some(rest) => format!("{to}{}{rest}", &inner[name.len()..]),
                None if named == name => to.to_string(),
                None => continue,
            };
            let its = match &rule.account {
                Some(of) => of == account,
                None => self.one("SELECT 1 FROM email_folders WHERE account != ?1 AND name = ?2", [account, named], |_| Ok(()))?.is_none(),
            };
            if its {
                self.keep_rule(&Rule { move_to: Some(new), ..rule })?;
            }
        }
        Ok(())
    }

    /// One rule, with messages of an inbox. Those it moved are no longer among them. How many it was for.
    async fn go_by(&self, account: &Account, rule: &Rule, mail: &mut Vec<Summary>) -> Result<usize> {
        let uids: Vec<u32> = mail.iter().filter(|m| rule.fits(m)).map(|m| m.uid).collect();
        if uids.is_empty() {
            return Ok(0);
        }
        let done = async {
            if rule.read || rule.star {
                self.set_flags(&account.id, "INBOX", &uids, rule.read.then_some(true), rule.star.then_some(true)).await?;
                for m in mail.iter_mut().filter(|m| uids.contains(&m.uid)) {
                    m.seen |= rule.read;
                    m.flagged |= rule.star;
                }
            }
            let to = rule.move_to.as_deref().map(str::trim).filter(|t| !t.is_empty());
            if let Some(to) = to.filter(|_| account.incoming != "pop3") {
                let to = match to.strip_prefix("role:") {
                    Some(role) => self.folder_for_or_new(&account.id, role).await?,
                    None => to.to_string(),
                };
                // A folder of another account, or one deleted since: the mail stays where it is, and is said to.
                if !self.folders_kept(&account.id)?.iter().any(|f| f.name == to) {
                    return Err(Error::NotFound(format!("There is no folder \"{to}\" in {}.", account.address)));
                }
                self.move_message(&account.id, "INBOX", &uids, &to).await?;
                mail.retain(|m| !uids.contains(&m.uid));
            }
            Ok(())
        };
        let done: Result<()> = done.await;
        if let Err(e) = done {
            // One rule that cannot be gone by hides no mail, and holds up no other rule.
            tracing::warn!("A mail rule could not be gone by: {e}");
            return Ok(0);
        }
        self.db.with(|c| c.execute("UPDATE email_rules SET used = used + ?2, used_at = ?3 WHERE id = ?1", rusqlite::params![rule.id, uids.len() as i64, now_ms()]))?;
        self.events.append("email.ruled", Some(&account.id), json!({ "rule": rule.id, "count": uids.len(), "to": rule.move_to }))?;
        Ok(uids.len())
    }

    /// Goes by one rule with what is in the inbox's list already, on the person's word. How many messages it was for.
    pub async fn use_rule_now(&self, id: &str) -> Result<usize> {
        let rule = self.rules()?.into_iter().find(|r| r.id == id).ok_or_else(|| Error::NotFound("There is no such rule any more.".into()))?;
        let mut n = 0;
        for account in self.accounts()?.into_iter().filter(|a| rule.account.as_ref().is_none_or(|r| *r == a.id)) {
            let mut listed = self.refresh_back(&account.id, "INBOX", super::LISTED_AGAIN).await?;
            n += self.go_by(&account, &rule, &mut listed).await?;
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_is_for_mail_that_is_all_it_says() {
        let m = Summary { from: "Shop <news@shop.example>".into(), to: "me@x.example".into(), subject: "Your Bestellung".into(), preview: Some("It was sent today.".into()), ..Summary::default() };
        let rule = |f: fn(&mut Rule)| {
            let mut r = Rule { read: true, ..Rule::default() };
            f(&mut r);
            r
        };
        assert!(rule(|r| r.from = "@shop.example".into()).fits(&m));
        assert!(rule(|r| r.from = "bank, SHOP".into()).fits(&m), "one of several is enough");
        assert!(rule(|r| r.words = "sent".into()).fits(&m) && rule(|r| r.words = "bestellung".into()).fits(&m));
        assert!(!rule(|r| (r.from, r.subject) = ("shop".into(), "invoice".into())).fits(&m), "both must be so");
        assert!(!rule(|r| r.has_files = true).fits(&m));
        assert!(rule(|_| {}).checked().is_err(), "one for all mail is a mistake");
        assert!(Rule { from: "a".into(), ..Rule::default() }.checked().is_err(), "one that does nothing too");
    }
}
