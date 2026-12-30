//! An answer sent by the mail server while the person is away (DECISIONS Y32), where the server offers it: by its own
//! filter language (Sieve with `vacation`, RFC 5228 and 5230), which it is told over ManageSieve (RFC 5804). The server
//! answers, so it does with this computer off, and it knows to answer nobody twice in a week, and no list or machine.
//!
//! Demido keeps a script of its own beside those the person has, by the name `demido-away`. A script that was at work
//! before goes on: Demido's includes it (RFC 6609), and gives the place back to it when the person is here again.

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use utoipa::ToSchema;

use super::line::{Patient, Stream, upgrade};
use super::{Account, Mail, Wire};
use crate::{Error, Result};

const PORT: u16 = 4190;
const OURS: &str = "demido-away";
/// What Demido's script says of itself, for Demido to read it back.
const MARK: &str = "# demido: ";

/// What is answered while the person is away.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = EmailAway)]
#[serde(default)]
pub struct Away {
    pub on: bool,
    /// Empty: "Re: " and the subject of the mail that is answered.
    pub subject: String,
    pub text: String,
    /// The first and the last day, as `2026-12-31`. Empty: from now, and until it is turned off.
    pub from: String,
    pub until: String,
    /// The script that was at work before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
}

/// Whether an account's server answers for the person, and what it answers.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = EmailAwayNow)]
pub struct AwayNow {
    pub offered: bool,
    /// Why it is not, and what to do instead.
    pub why: Option<String>,
    pub away: Away,
}

struct Sieve {
    reader: BufReader<Box<dyn Stream>>,
    host: String,
    /// What the server's Sieve knows.
    knows: Vec<String>,
}

fn string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

impl Sieve {
    fn off(&self, e: std::io::Error) -> Error {
        super::line::off(&self.host, true, &e)
    }

    /// The lines of an answer, up to its OK. A text the server sends by its length is one of them.
    async fn answer(&mut self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        loop {
            let mut line = String::new();
            if self.reader.read_line(&mut line).await.map_err(|e| self.off(e))? == 0 {
                return Err(Error::Net(format!("{} closed the connection.", self.host)));
            }
            let line = line.trim_end();
            if let Some(size) = line.strip_prefix('{').and_then(|l| l.strip_suffix('}')).and_then(|n| n.trim_end_matches('+').parse::<usize>().ok()) {
                let mut text = vec![0; size.min(1024 * 1024)];
                self.reader.read_exact(&mut text).await.map_err(|e| self.off(e))?;
                out.push(String::from_utf8_lossy(&text).into_owned());
                continue;
            }
            let word = line.split([' ', '(']).next().unwrap_or_default().to_ascii_uppercase();
            match word.as_str() {
                "OK" => return Ok(out),
                "NO" | "BYE" => return Err(Error::Invalid(format!("{} said no ({}).", self.host, line.chars().filter(|c| !c.is_control()).skip(3).take(300).collect::<String>().trim()))),
                _ => out.push(line.to_string()),
            }
        }
    }

    async fn ask(&mut self, command: &str) -> Result<Vec<String>> {
        self.reader.get_mut().write_all(format!("{command}\r\n").as_bytes()).await.map_err(|e| self.off(e))?;
        self.reader.get_mut().flush().await.map_err(|e| self.off(e))?;
        self.answer().await
    }

    fn learn(&mut self, said: &[String]) {
        if let Some(line) = said.iter().find(|l| l.to_ascii_uppercase().starts_with("\"SIEVE\"")) {
            self.knows = line[7..].trim().trim_matches('"').split_whitespace().map(str::to_lowercase).collect();
        }
    }

    fn knows(&self, what: &str) -> bool {
        self.knows.iter().any(|k| k == what)
    }

    /// The script that is at work.
    async fn active(&mut self) -> Result<(Vec<String>, Option<String>)> {
        let list = self.ask("LISTSCRIPTS").await?;
        let name = |l: &str| l.split('"').nth(1).unwrap_or_default().to_string();
        Ok((list.iter().map(|l| name(l)).collect(), list.iter().find(|l| l.trim_end().to_ascii_uppercase().ends_with("ACTIVE")).map(|l| name(l))))
    }
}

/// What is said before TLS: what the server can, up to its OK, and that TLS is to begin. Never the password.
async fn before_tls(tcp: Patient<TcpStream>, host: &str) -> Result<Patient<TcpStream>> {
    let mut reader = BufReader::new(tcp);
    for command in ["", "STARTTLS\r\n"] {
        reader.get_mut().write_all(command.as_bytes()).await.map_err(|e| super::line::off(host, true, &e))?;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).await.map_err(|e| super::line::off(host, true, &e))? == 0 {
                return Err(Error::Net(format!("{host} closed the connection.")));
            }
            match line.split_whitespace().next().unwrap_or_default().to_ascii_uppercase().as_str() {
                "OK" => break,
                "NO" | "BYE" => return Err(Error::Invalid(format!("{host} does not offer TLS for its filters, and Demido never signs in without it."))),
                _ => {}
            }
        }
    }
    if !reader.buffer().is_empty() {
        return Err(Error::Net(format!("{host} said more than its yes before TLS, which is not safe to go on with.")));
    }
    Ok(reader.into_inner())
}

/// Demido's script: what it answers, when, and the script that was at work before.
fn script(away: &Away, addresses: &[String], knows: impl Fn(&str) -> bool) -> Result<String> {
    let day = |d: &str| -> Result<Option<String>> {
        if d.trim().is_empty() {
            return Ok(None);
        }
        d.trim().parse::<jiff::civil::Date>().map(|d| Some(d.to_string())).map_err(|_| Error::Invalid(format!("\"{d}\" is not a day: write it as 2026-12-31.")))
    };
    let (from, until) = (day(&away.from)?, day(&away.until)?);
    if away.text.trim().is_empty() {
        return Err(Error::Invalid("Write what is answered.".into()));
    }
    if from.as_ref().zip(until.as_ref()).is_some_and(|(f, u)| f > u) {
        return Err(Error::Invalid("The last day is before the first.".into()));
    }
    if (from.is_some() || until.is_some()) && !(knows("date") && knows("relational")) {
        return Err(Error::Invalid("This mail server answers only until it is told to stop: leave the days out, and turn it off when you are back.".into()));
    }
    let mut needs = vec!["vacation"];
    let mut tests = Vec::new();
    for (day, how) in [(from, "ge"), (until, "le")] {
        if let Some(day) = day {
            tests.push(format!("currentdate :value \"{how}\" \"date\" \"{day}\""));
        }
    }
    if !tests.is_empty() {
        needs.extend(["date", "relational"]);
    }
    if away.before.is_some() {
        if !knows("include") {
            return Err(Error::Invalid("The mail server already sorts your mail by a script of its own, and this one cannot run two. Add the answer there.".into()));
        }
        needs.push("include");
    }
    let subject = if away.subject.trim().is_empty() { String::new() } else { format!(" :subject {}", string(away.subject.trim())) };
    // A line with a dot alone would end the text: dots at a line's start are doubled.
    let text: String = away.text.trim().lines().map(|l| if l.starts_with('.') { format!(".{l}\r\n") } else { format!("{l}\r\n") }).collect();
    let answer = format!("vacation :days 7{subject} :addresses [{}] text:\r\n{text}.\r\n;", addresses.iter().map(|a| string(a)).collect::<Vec<_>>().join(", "));
    let answer = if tests.is_empty() { answer } else { format!("if allof ({}) {{\r\n{answer}\r\n}}", tests.join(", ")) };
    let mut out = format!("require [{}];\r\n{MARK}{}\r\n{answer}\r\n", needs.iter().map(|n| string(n)).collect::<Vec<_>>().join(", "), serde_json::to_string(away)?);
    if let Some(before) = &away.before {
        out.push_str(&format!("include :personal {};\r\n", string(before)));
    }
    Ok(out)
}

impl Mail {
    async fn sieve(&self, account: &Account) -> Result<Sieve> {
        use base64::Engine as _;
        let host = account.imap_host.clone();
        #[cfg(any(test, debug_assertions))]
        let port = if self.plain { self.sieve_port.load(std::sync::atomic::Ordering::Relaxed) } else { PORT };
        #[cfg(not(any(test, debug_assertions)))]
        let port = PORT;
        let (tcp, _) = self.reach(&host, port).await?;
        let plain = self.wire(&host, 143, "imap")? != Wire::StartTls;
        // After TLS the server says anew what it knows.
        let stream: Box<dyn Stream> = if plain { Box::new(tcp) } else { Box::new(upgrade(before_tls(tcp, &host).await?, &host).await?) };
        let mut sieve = Sieve { reader: BufReader::new(stream), host: host.clone(), knows: Vec::new() };
        let said = sieve.answer().await?;
        sieve.learn(&said);
        let password = self.password(account).await?;
        let who = base64::engine::general_purpose::STANDARD.encode(format!("\0{}\0{password}", account.username));
        let said = sieve.ask(&format!("AUTHENTICATE \"PLAIN\" \"{who}\"")).await.map_err(|e| match e {
            Error::Invalid(_) => Error::Invalid(format!("{host} refused the sign-in to its filters.")),
            e => e,
        })?;
        sieve.learn(&said);
        Ok(sieve)
    }

    /// Whether an account's server answers while the person is away, and what it answers now.
    pub async fn away(&self, account_id: &str) -> Result<AwayNow> {
        let account = self.account(account_id)?;
        let not = |why: &str| Ok(AwayNow { offered: false, why: Some(why.into()), away: Away::default() });
        if super::is_gmail(&account) {
            return not("Gmail keeps this in its own settings: open Gmail in a browser, then Settings, General, \"Vacation responder\". Mail programs cannot reach it.");
        }
        let mut sieve = match self.sieve(&account).await {
            Ok(s) if s.knows("vacation") => s,
            Ok(_) => return not("This mail server cannot answer while you are away."),
            Err(e) => {
                tracing::debug!("No filters at the server of the account {}: {}", account.id, super::for_the_log(&account, &e));
                return not(
                    "This mail server does not let mail programs set it. Many providers have it in their webmail's settings. Demido does not answer by itself: it would only while this computer is on.",
                );
            }
        };
        let (scripts, active) = sieve.active().await?;
        let mut away = Away::default();
        if scripts.iter().any(|s| s == OURS) {
            let said = sieve.ask(&format!("GETSCRIPT {}", string(OURS))).await?.join("\n");
            if let Some(kept) = said.lines().find_map(|l| l.strip_prefix(MARK)).and_then(|l| serde_json::from_str::<Away>(l).ok()) {
                away = kept;
            }
        }
        away.on = active.as_deref() == Some(OURS);
        Ok(AwayNow { offered: true, why: None, away })
    }

    /// Has the server answer, or not any more.
    pub async fn set_away(&self, account_id: &str, away: &Away) -> Result<AwayNow> {
        let now = self.away(account_id).await?;
        if !now.offered {
            return Err(Error::Invalid(now.why.unwrap_or_default()));
        }
        let account = self.account(account_id)?;
        let mut sieve = self.sieve(&account).await?;
        let (_, active) = sieve.active().await?;
        // What was at work before Demido's: the one it is at work beside now, or the one that is.
        let before = if active.as_deref() == Some(OURS) { now.away.before } else { active };
        let kept = Away { before: before.clone(), ..away.clone() };
        if away.on {
            let text = script(&kept, &account.own(), |k| sieve.knows(k))?;
            sieve.ask(&format!("PUTSCRIPT {} {{{}+}}\r\n{text}", string(OURS), text.len())).await?;
            sieve.ask(&format!("SETACTIVE {}", string(OURS))).await?;
        } else {
            sieve.ask(&format!("SETACTIVE {}", string(before.as_deref().unwrap_or_default()))).await?;
        }
        let _ = sieve.ask("LOGOUT").await;
        self.events.append("email.away", Some(account_id), serde_json::json!({ "on": away.on, "from": away.from, "until": away.until }))?;
        self.away(account_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_is_written_as_a_server_reads_it() {
        let away = Away { on: true, subject: "Away \"until\" Monday".into(), text: "I am away.\n.\nAda".into(), from: "2026-12-31".into(), until: "2027-01-04".into(), before: Some("sorting".into()) };
        let said = script(&away, &["ada@x.example".into(), "shop@x.example".into()], |_| true).unwrap();
        assert!(said.starts_with("require [\"vacation\", \"date\", \"relational\", \"include\"];\r\n# demido: {"), "{said}");
        assert!(said.contains("if allof (currentdate :value \"ge\" \"date\" \"2026-12-31\", currentdate :value \"le\" \"date\" \"2027-01-04\") {"), "{said}");
        assert!(said.contains(":subject \"Away \\\"until\\\" Monday\"") && said.contains("text:\r\nI am away.\r\n..\r\nAda\r\n.\r\n;"), "a line with a dot alone does not end it: {said}");
        assert!(said.ends_with("include :personal \"sorting\";\r\n"));
        let read: Away = serde_json::from_str(said.lines().find_map(|l| l.strip_prefix(MARK)).unwrap()).unwrap();
        assert_eq!(read, away);
        assert!(
            script(&Away { text: "x".into(), until: "2026-12-31".into(), ..Away::default() }, &["a@x.example".into()], |k| k == "vacation").is_err(),
            "a server that knows no days is not told of them"
        );
        assert!(script(&away, &["a@x.example".into()], |k| k != "include").is_err(), "the person's own script is not put out of work");
        assert!(script(&Away { from: "2027-01-02".into(), until: "2027-01-01".into(), text: "x".into(), ..Away::default() }, &["a@x.example".into()], |_| true).is_err());
    }
}
