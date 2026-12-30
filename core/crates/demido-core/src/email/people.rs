//! The people of the person's mail (DECISIONS Y28, Y30): their own list, and everybody who wrote to them or whom they
//! wrote to, for an address completed while it is written; whose pictures are loaded; whose mail goes to the spam folder.
//! Those met are read from the mail that is kept, so a mail account removed takes them with it.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use super::write::each;
use super::{Mail, addresses};
use crate::sessions::find::fold;
use crate::{Error, Result};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = EmailPerson)]
pub struct Person {
    /// In small letters.
    pub address: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub note: String,
    /// In the person's own list.
    #[serde(default)]
    pub mine: bool,
    /// How many mails went to them from Demido.
    #[serde(default)]
    pub written: i64,
    /// The last mail from them or to them, in milliseconds since 1970.
    #[serde(default)]
    pub last_at: Option<i64>,
    /// Pictures on the internet in their mail are loaded.
    #[serde(default)]
    pub pictures: bool,
    /// Their mail goes to the spam folder as it comes.
    #[serde(default)]
    pub blocked: bool,
}

/// A name as it is given in a list of people: "Ada Lovelace" of `"Ada Lovelace" <ada@example.org>`.
fn name_in(one: &str) -> String {
    one.rsplit_once('<').map(|(n, _)| n.trim().trim_matches(['"', '\'']).trim().to_string()).unwrap_or_default()
}

fn valid(address: &str) -> Result<String> {
    let address = address.trim().to_lowercase();
    if address.parse::<lettre::Address>().is_err() {
        return Err(Error::Invalid(format!("\"{address}\" is not an email address.")));
    }
    Ok(address)
}

/// Addresses nobody reads: a machine's. They are not offered while an address is written.
fn a_machine(address: &str) -> bool {
    let name = address.split('@').next().unwrap_or_default();
    ["noreply", "no-reply", "no_reply", "donotreply", "do-not-reply", "mailer-daemon", "bounce", "notifications"].iter().any(|m| name.starts_with(m)) || name.len() > 48
}

impl Mail {
    /// Everybody known, by address: the kept words about them, and those met in the mail that is kept.
    fn everybody(&self) -> Result<HashMap<String, Person>> {
        let mut out: HashMap<String, Person> = self.db.reading(|c| {
            c.prepare("SELECT address, name, note, mine, written, last_at, pictures, blocked FROM email_people")?
                .query_map([], |r| {
                    Ok(Person { address: r.get(0)?, name: r.get(1)?, note: r.get(2)?, mine: r.get(3)?, written: r.get(4)?, last_at: r.get(5)?, pictures: r.get(6)?, blocked: r.get(7)? })
                })?
                .map(|p| p.map(|p| (p.address.clone(), p)))
                .collect()
        })?;
        // Who wrote, but for the spam; and whom the person wrote to, with another program too.
        let met: Vec<(String, i64, bool)> = self.db.reading(|c| {
            c.prepare(
                "SELECT who, max(at), sent FROM (
                    SELECT m.from_who AS who, coalesce(m.date, m.kept_at) AS at, 0 AS sent FROM email_messages m LEFT JOIN email_folders f ON f.account = m.account AND f.name = m.folder WHERE coalesce(f.role, '') NOT IN ('junk', 'trash', 'sent', 'drafts')
                    UNION ALL SELECT m.to_who || ',' || m.cc_who, coalesce(m.date, m.kept_at), 1 FROM email_messages m JOIN email_folders f ON f.account = m.account AND f.name = m.folder WHERE f.role = 'sent'
                 ) GROUP BY who, sent",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect()
        })?;
        for (who, at, sent) in met {
            for one in each(&who) {
                let Some(address) = addresses(&one).into_iter().next().map(|a| a.to_lowercase()) else { continue };
                let name = name_in(&one);
                let p = out.entry(address.clone()).or_insert_with(|| Person { address, ..Person::default() });
                if p.name.is_empty() && !name.to_lowercase().contains(&p.address) {
                    p.name = name;
                }
                p.last_at = p.last_at.max(Some(at));
                if sent && p.written == 0 {
                    p.written = 1;
                }
            }
        }
        for account in self.accounts()? {
            for own in account.own() {
                out.remove(&own);
            }
        }
        Ok(out)
    }

    /// The people whose name or address has these words in it: the person's own list first, then those they write to, then
    /// those who wrote, the last first. With no words, all of them. `mine`: only their own list.
    pub fn people(&self, words: &str, mine: bool, most: usize) -> Result<Vec<Person>> {
        let words: Vec<String> = fold(words).split_whitespace().map(str::to_string).collect();
        let mut out: Vec<(bool, Person)> = self
            .everybody()?
            .into_values()
            .filter(|p| !mine || p.mine)
            .filter(|p| words.is_empty() || p.mine || p.written > 0 || !a_machine(&p.address))
            .filter_map(|p| {
                let (name, text) = (fold(&p.name), fold(&format!("{} {} {}", p.name, p.address, p.note)));
                // Begun with, as names are: at the start of a word of the name, or of the address.
                let begins = |w: &String| name.split_whitespace().any(|n| n.starts_with(w.as_str())) || p.address.starts_with(w.as_str());
                let (all, first) = (words.iter().all(|w| text.contains(w.as_str())), words.iter().all(begins));
                all.then_some((first, p))
            })
            .collect();
        if mine {
            out.sort_by_cached_key(|(_, p)| fold(if p.name.is_empty() { &p.address } else { &p.name }));
        } else {
            out.sort_by_key(|(begins, p)| (std::cmp::Reverse((*begins, p.mine, p.written.min(3))), std::cmp::Reverse(p.last_at)));
        }
        Ok(out.into_iter().take(most).map(|(_, p)| p).collect())
    }

    /// What is known of one person.
    pub fn person(&self, address: &str) -> Result<Person> {
        let address = address.trim().to_lowercase();
        Ok(self.everybody()?.remove(&address).unwrap_or(Person { address, ..Person::default() }))
    }

    /// Whether the person knows someone: in their own list, or written to.
    pub(super) fn known_people(&self) -> Result<std::collections::HashSet<String>> {
        Ok(self.everybody()?.into_values().filter(|p| (p.mine || p.written > 0) && !p.blocked).map(|p| p.address).collect())
    }

    /// Puts someone into the person's own list, or changes what is there. `was`: the address they had there.
    pub fn keep_person(&self, person: &Person, was: Option<&str>) -> Result<Person> {
        let address = valid(&person.address)?;
        let name: String = person.name.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(200).collect();
        let note: String = person.note.trim().chars().take(5000).collect();
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            if let Some(was) = was.map(|w| w.trim().to_lowercase()).filter(|w| *w != address) {
                tx.execute("UPDATE email_people SET mine = 0, note = '' WHERE address = ?1", [was])?;
            }
            tx.execute(
                "INSERT INTO email_people (address, name, note, mine) VALUES (?1, ?2, ?3, 1) ON CONFLICT (address) DO UPDATE SET name = excluded.name, note = excluded.note, mine = 1",
                [&address, &name, &note],
            )?;
            tx.commit()
        })?;
        self.events.append("email.people", Some(&address), json!({ "kept": true }))?;
        self.person(&address)
    }

    /// Takes someone off the person's own list. That they wrote, or were written to, is in the mail as before.
    pub fn forget_person(&self, address: &str) -> Result<()> {
        let address = address.trim().to_lowercase();
        self.db.with(|c| {
            c.execute("UPDATE email_people SET mine = 0, note = '' WHERE address = ?1", [&address])?;
            c.execute("DELETE FROM email_people WHERE address = ?1 AND written = 0 AND pictures = 0 AND blocked = 0", [&address])
        })?;
        self.events.append("email.people", Some(&address), json!({ "kept": false }))?;
        Ok(())
    }

    /// Whether pictures on the internet are loaded in someone's mail, and whether their mail goes to the spam folder.
    pub fn treat_person(&self, address: &str, pictures: Option<bool>, blocked: Option<bool>) -> Result<Person> {
        let address = valid(address)?;
        self.db.with(|c| {
            c.execute(
                "INSERT INTO email_people (address, pictures, blocked) VALUES (?1, coalesce(?2, 0), coalesce(?3, 0))
                 ON CONFLICT (address) DO UPDATE SET pictures = coalesce(?2, pictures), blocked = coalesce(?3, blocked)",
                rusqlite::params![address, pictures, blocked],
            )
        })?;
        self.events.append("email.people", Some(&address), json!({ "pictures": pictures, "blocked": blocked }))?;
        self.person(&address)
    }

    /// Takes in the people of a vCard file, as every address book writes one. How many of them have an address.
    pub fn take_in_people(&self, file: &str) -> Result<usize> {
        let people = from_vcards(file);
        if people.is_empty() {
            return Err(Error::Invalid("There is nobody with an email address in that file. Demido reads vCard files (.vcf), as address books save them.".into()));
        }
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            for p in &people {
                tx.execute(
                    "INSERT INTO email_people (address, name, note, mine) VALUES (?1, ?2, ?3, 1)
                     ON CONFLICT (address) DO UPDATE SET mine = 1, name = CASE WHEN excluded.name = '' THEN name ELSE excluded.name END, note = CASE WHEN note = '' THEN excluded.note ELSE note END",
                    [&p.address, &p.name, &p.note],
                )?;
            }
            tx.commit()
        })?;
        self.events.append("email.people", None, json!({ "taken_in": people.len() }))?;
        Ok(people.len())
    }

    /// The person's own list as a vCard file, for another address book.
    pub fn give_out_people(&self) -> Result<String> {
        let escaped = |t: &str| t.replace('\\', "\\\\").replace(',', "\\,").replace(';', "\\;").replace('\n', "\\n");
        let mut out = String::new();
        for p in self.people("", true, usize::MAX)? {
            let name = if p.name.is_empty() { &p.address } else { &p.name };
            out.push_str(&format!("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:{}\r\nEMAIL:{}\r\n", escaped(name), p.address));
            if !p.note.is_empty() {
                out.push_str(&format!("NOTE:{}\r\n", escaped(&p.note)));
            }
            out.push_str("END:VCARD\r\n");
        }
        Ok(out)
    }
}

/// The people in vCards of any version (RFC 6350, 2426, and 2.1 with its quoted-printable): one for each address.
fn from_vcards(file: &str) -> Vec<Person> {
    // Long lines go on on the next one, behind a space; in quoted-printable behind a `=` at the end.
    let mut lines: Vec<String> = Vec::new();
    for line in file.lines() {
        let line = line.trim_end_matches('\r');
        match lines.last_mut() {
            Some(before) if line.starts_with([' ', '\t']) => before.push_str(&line[1..]),
            Some(before) if before.ends_with('=') && before.to_ascii_uppercase().contains("QUOTED-PRINTABLE") => {
                before.pop();
                before.push_str(line);
            }
            _ => lines.push(line.to_string()),
        }
    }
    let read = |value: &str| {
        let mut out = String::new();
        let mut chars = value.chars();
        while let Some(c) = chars.next() {
            match (c, c == '\\') {
                (_, true) => match chars.next() {
                    Some('n' | 'N') => out.push('\n'),
                    Some(c) => out.push(c),
                    None => {}
                },
                (c, _) => out.push(c),
            }
        }
        out.trim().to_string()
    };
    let (mut out, mut name, mut note, mut mails): (Vec<Person>, String, String, Vec<String>) = Default::default();
    for line in lines {
        let Some((head, value)) = line.split_once(':') else { continue };
        let mut head = head.split(';');
        let field = head.next().unwrap_or_default();
        let field = field.rsplit('.').next().unwrap_or_default().to_ascii_uppercase();
        let value = if head.any(|p| p.to_ascii_uppercase().contains("QUOTED-PRINTABLE")) { quoted_printable(value) } else { value.to_string() };
        match field.as_str() {
            "BEGIN" => (name, note, mails) = Default::default(),
            "FN" => name = read(&value),
            // Last name; first name: only when the whole name is not said.
            "N" if name.is_empty() => {
                let parts: Vec<String> = value.split(';').map(read).collect();
                name = [parts.get(1), parts.first()].into_iter().flatten().filter(|p| !p.is_empty()).cloned().collect::<Vec<_>>().join(" ");
            }
            "NOTE" => note = read(&value),
            "EMAIL" => mails.extend(valid(read(&value).trim_start_matches("mailto:"))),
            "END" => out.extend(mails.drain(..).map(|address| Person {
                address,
                name: name.chars().filter(|c| !c.is_control()).take(200).collect(),
                note: note.chars().take(5000).collect(),
                mine: true,
                ..Person::default()
            })),
            _ => {}
        }
    }
    out
}

fn quoted_printable(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < bytes.len() {
        let hex = (bytes[i] == b'=').then(|| text.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_people_of_an_address_book_are_read() {
        let file = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Lovelace;Ada;;;\r\nFN:Ada Lovelace\r\nitem1.EMAIL;TYPE=INTERNET:Ada@Example.org\r\nEMAIL;TYPE=work:ada@work.exam\r\n ple\r\nNOTE:Likes engines\\, tea\\nand more\r\nEND:VCARD\r\n\
                    BEGIN:VCARD\nVERSION:2.1\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:M=C3=BCller;J=C3=BC=\nrg\nEMAIL:j@x.example\nEND:VCARD\nBEGIN:VCARD\nFN:No address\nTEL:1\nEND:VCARD\n";
        let people = from_vcards(file);
        let said: Vec<(&str, &str)> = people.iter().map(|p| (p.address.as_str(), p.name.as_str())).collect();
        assert_eq!(said, [("ada@example.org", "Ada Lovelace"), ("ada@work.example", "Ada Lovelace"), ("j@x.example", "J\u{fc}rg M\u{fc}ller")]);
        assert_eq!(people[0].note, "Likes engines, tea\nand more");
        assert!(from_vcards("not a file of people").is_empty());
    }

    #[test]
    fn a_machine_is_not_offered() {
        assert!(a_machine("noreply@shop.example") && a_machine("bounce+abc@x.example") && !a_machine("nora@x.example"));
    }
}
