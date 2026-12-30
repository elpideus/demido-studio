//! Signing in from elsewhere (DECISIONS F24 to F27; research note 05, section 4.7).
//!
//! This computer needs none of it: its programs read the key, and its browser gets in through a one-time link
//! (`demido open`). From another device, so far, only a link made on this computer let a browser in. Now:
//!
//! - **Passkeys** (F24), where the server is reached by a name over HTTPS (a domain, a Tailscale name): WebAuthn,
//!   its relying party that name, the person's own device checking it is them. A passkey is made from a browser
//!   already signed in at that name, and works only there: a browser will not use one for an address by numbers.
//! - **A password with a code** (F25), where it is reached by numbers (a LAN address), where passkeys cannot work:
//!   both together, the password kept as Argon2id, the code from an authenticator app (TOTP, RFC 6238), each code
//!   good once.
//! - **Paired devices** (F26): the command line of another computer, with a token of its own the person can take
//!   back. A pairing code is made here, good once for ten minutes.
//! - **Guesses held back** (F27): five wrong tries from one address in fifteen minutes, and that address waits
//!   fifteen minutes, twice as long each time after. A try counts from the moment it is begun, so that many at once
//!   are no way round it, and an IPv6 address counts as the whole network it is of: whoever has one has them all.
//!
//! What changes how one signs in (a passkey, the password, the code, a pairing) needs a sign-in from the last
//! fifteen minutes, or the key: a browser left signed in cannot add a way back in for someone else.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::json;
use utoipa::ToSchema;
use webauthn_rs::prelude::*;

use crate::db::Db;
use crate::events::EventLog;
use crate::{Error, Result, now_ms};

/// How long a passkey's ceremony, a pairing code, and a code's setting up wait.
const CEREMONY: Duration = Duration::from_secs(5 * 60);
const PAIRING: Duration = Duration::from_secs(10 * 60);
/// Wrong tries allowed from one address in this long, before it waits.
const TRIES: usize = 5;
const TRIES_WITHIN: Duration = Duration::from_secs(15 * 60);
const WAITS: Duration = Duration::from_secs(15 * 60);
/// How long an address that tried is remembered, and how many are at most.
const TRIES_KEPT: Duration = Duration::from_secs(24 * 60 * 60);
const MOST_TRIED: usize = 2_000;
/// How many passwords are looked at at once, whoever asks: each takes memory and a moment of a processor.
const PASSWORDS_AT_ONCE: usize = 2;
/// How recent a sign-in must be to change how one signs in.
pub const FRESH: Duration = Duration::from_secs(15 * 60);
/// The shortest password taken.
const SHORTEST_PASSWORD: usize = 12;
/// What a device token starts with, so that it is told from the key at a glance.
pub const DEVICE_TOKEN: &str = "dmd_";

/// A passkey, as the person sees it.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct PasskeyFacts {
    pub id: String,
    pub name: String,
    /// The name it is for: the server's name it was made at.
    pub rp_id: String,
    pub created_at: i64,
    pub used_at: Option<i64>,
}

/// A paired device.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub used_at: Option<i64>,
}

/// How one can sign in at the address a browser is at.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Here {
    /// The address, as the browser used it.
    pub host: String,
    /// Whether this is this computer's own address (where `demido open` signs a browser in).
    pub this_computer: bool,
    /// Whether a passkey can work here at all: a name, over HTTPS.
    pub passkeys_possible: bool,
    /// Why not, in words.
    pub why_no_passkeys: Option<String>,
    /// Whether a passkey was made for this name.
    pub passkey: bool,
    /// Whether a password and a code are both set.
    pub password: bool,
}

/// How one signs in, as Settings shows it.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Security {
    pub here: Here,
    pub passkeys: Vec<PasskeyFacts>,
    pub password: bool,
    pub code: bool,
    pub devices: Vec<Device>,
    /// The browsers that are signed in: this one first, then the one used last.
    pub browsers: Vec<crate::auth::Browser>,
    /// Whether this sign-in is recent enough to change these.
    pub fresh: bool,
    /// The SHA-256 fingerprint of the certificate this server shows beyond this computer, if it has one: what a device
    /// compares when no authority it trusts signed it.
    pub certificate: Option<String>,
    /// The fingerprint of Demido's own authority for this network, when it makes the certificate (F28): what a device
    /// trusts once, downloaded from `/authority.crt` (or `.pem`).
    pub authority: Option<String>,
    /// Where this server is reached beyond this computer, as it started: none when only this computer reaches it
    /// (Tailscale Serve and a proxy on this computer send to its own address, and are not seen here).
    pub beyond: Option<String>,
    /// Where that certificate comes from (`server.tls`): `files`, `lan` or `acme`.
    pub tls: String,
}

/// Setting up the code: what an authenticator app takes.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct CodeSetUp {
    /// The `otpauth://` address, which the picture holds.
    pub address: String,
    /// The secret, to type in by hand.
    pub secret: String,
    /// The address as a QR code, an SVG picture.
    pub picture: String,
}

#[derive(Default)]
struct Pending {
    registrations: HashMap<String, (Instant, String, String, PasskeyRegistration)>,
    authentications: HashMap<String, (Instant, String, PasskeyAuthentication)>,
    code: Option<(Instant, Vec<u8>)>,
    /// When each code was made, and by which browser's sessions; by none, when it was made with the key.
    pairing: HashMap<String, (Instant, Vec<String>)>,
}

/// The tries of one address. Those not known to be right, which one being looked at is not yet.
struct Tries {
    begun: Vec<Instant>,
    last: Instant,
    until: Option<Instant>,
    /// How often it was made to wait, and whether the log says so of the last time.
    times: u32,
    told: bool,
}

/// What a request is counted under when it guesses: the address it came from, or the network of an IPv6 one, of which a
/// guesser has as many as it likes.
pub fn guesser(ip: std::net::IpAddr) -> String {
    match ip.to_canonical() {
        std::net::IpAddr::V6(v6) if !v6.is_loopback() => {
            let s = v6.segments();
            format!("{}/64", std::net::Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0))
        }
        ip => ip.to_string(),
    }
}

pub struct SignIn {
    db: Arc<Db>,
    events: Arc<EventLog>,
    pending: Mutex<Pending>,
    tries: Mutex<HashMap<String, Tries>>,
    /// Held while a code is looked at and its use written down: one code, used twice at the same moment, works once.
    codes: Mutex<()>,
    passwords: Arc<tokio::sync::Semaphore>,
}

fn random_text(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b).expect("the system gives random bytes");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn fingerprint(token: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// The name of an address, without its port: `demido.example.com:7443` is `demido.example.com`.
pub(crate) fn name_of(host: &str) -> &str {
    if host.starts_with('[') {
        return host.split(']').next().map_or(host, |h| &h[1..]);
    }
    host.rsplit_once(':').filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit())).map_or(host, |(name, _)| name)
}

/// Whether an address is this computer's own.
pub fn this_computer(host: &str) -> bool {
    matches!(name_of(host), "127.0.0.1" | "localhost" | "::1")
}

impl SignIn {
    pub fn new(db: Arc<Db>, events: Arc<EventLog>) -> Self {
        Self { db, events, pending: Mutex::default(), tries: Mutex::default(), codes: Mutex::default(), passwords: Arc::new(tokio::sync::Semaphore::new(PASSWORDS_AT_ONCE)) }
    }

    /// Room to look at a password, for as long as it is held.
    pub async fn room(&self) -> tokio::sync::OwnedSemaphorePermit {
        self.passwords.clone().acquire_owned().await.expect("never closed")
    }

    fn pending(&self) -> std::sync::MutexGuard<'_, Pending> {
        let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        p.registrations.retain(|_, (made, ..)| made.elapsed() < CEREMONY);
        p.authentications.retain(|_, (made, ..)| made.elapsed() < CEREMONY);
        p.pairing.retain(|_, (made, _)| made.elapsed() < PAIRING);
        if p.code.as_ref().is_some_and(|(made, _)| made.elapsed() >= CEREMONY) {
            p.code = None;
        }
        p
    }

    fn secret(&self, what: &str) -> Result<Option<String>> {
        self.db.with(|c| {
            c.query_row("SELECT value FROM sign_in_secrets WHERE what = ?1", [what], |r| r.get(0))
                .map(Some)
                .or_else(|e| if matches!(e, rusqlite::Error::QueryReturnedNoRows) { Ok(None) } else { Err(e) })
        })
    }

    fn keep_secret(&self, what: &str, value: Option<&str>) -> Result<()> {
        self.db.with(|c| match value {
            Some(v) => c.execute(
                "INSERT INTO sign_in_secrets (what, value, created_at) VALUES (?1, ?2, ?3) ON CONFLICT (what) DO UPDATE SET value = excluded.value, created_at = excluded.created_at",
                rusqlite::params![what, v, now_ms()],
            ),
            None => c.execute("DELETE FROM sign_in_secrets WHERE what = ?1", [what]),
        })?;
        Ok(())
    }

    /// The person's own id for passkeys: made once.
    fn person(&self) -> Result<Uuid> {
        if let Some(id) = self.secret("person")?.and_then(|s| Uuid::parse_str(&s).ok()) {
            return Ok(id);
        }
        let id = Uuid::new_v4();
        self.keep_secret("person", Some(&id.to_string()))?;
        Ok(id)
    }

    // ───────── guesses held back (F27) ─────────

    fn tries(&self) -> std::sync::MutexGuard<'_, HashMap<String, Tries>> {
        self.tries.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn held(tries: Option<&Tries>) -> Result<()> {
        let Some(wait) = tries.and_then(|t| t.until).and_then(|until| until.checked_duration_since(Instant::now())).filter(|w| !w.is_zero()) else { return Ok(()) };
        let minutes = wait.as_secs().div_ceil(60).max(1);
        Err(Error::TooFast { why: format!("Too many wrong tries from here: try again in {minutes} minute{}.", if minutes == 1 { "" } else { "s" }), wait })
    }

    /// Whether `who` (`guesser`) may try now; `Err` says how long it waits.
    pub fn may_try(&self, who: &str) -> Result<()> {
        Self::held(self.tries().get(who))
    }

    /// Begins a try of `who`, which counts as a wrong one until `right` is said: asked and counted in one step, before
    /// it is looked at.
    pub fn begin_try(&self, who: &str) -> Result<()> {
        let mut all = self.tries();
        Self::held(all.get(who))?;
        let now = Instant::now();
        all.retain(|_, t| t.last.elapsed() < TRIES_KEPT);
        if all.len() >= MOST_TRIED && !all.contains_key(who) {
            // Those that wait go last: forgotten, they could go on.
            let longest_ago = all.iter().min_by_key(|(_, t)| (t.until.is_some_and(|until| until > now), t.last)).map(|(who, _)| who.clone()).expect("not empty");
            all.remove(&longest_ago);
        }
        let t = all.entry(who.to_string()).or_insert(Tries { begun: Vec::new(), last: now, until: None, times: 0, told: false });
        t.last = now;
        t.begun.retain(|at| at.elapsed() < TRIES_WITHIN);
        t.begun.push(now);
        if t.begun.len() >= TRIES {
            t.begun.clear();
            (t.until, t.told) = (Some(now + WAITS * 2u32.pow(t.times.min(6))), false);
            t.times += 1;
        }
        Ok(())
    }

    /// The try was wrong: the log says it when `who` now waits.
    pub(crate) fn wrong(&self, who: &str, what: &str) {
        let waits = self.tries().get_mut(who).is_some_and(|t| t.until.is_some() && !std::mem::replace(&mut t.told, true));
        if waits {
            let _ = self.events.append("signin.held_back", None, json!({ "from": who, "what": what }));
        }
    }

    /// It is the person: what was counted against `who` is forgotten.
    pub(crate) fn right(&self, who: &str) {
        self.tries().remove(who);
    }

    // ───────── passkeys (F24) ─────────

    /// The relying party for an address a browser is at: its name, over HTTPS. `Err`: why a passkey cannot work there.
    fn party(host: &str, secure: bool) -> std::result::Result<Webauthn, String> {
        let name = name_of(host);
        if this_computer(host) {
            return Err("This computer signs in with `demido open`: passkeys are for reaching Demido from elsewhere.".into());
        }
        if name.parse::<std::net::IpAddr>().is_ok() {
            return Err("Passkeys work only at a name (a domain, a Tailscale name), not at an address by numbers: sign in with the password and the code here.".into());
        }
        // Over HTTPS; or at a name under `localhost`, which browsers treat as secure over plain HTTP too.
        let local_name = name.ends_with(".localhost");
        if !secure && !local_name {
            return Err("Passkeys need HTTPS.".into());
        }
        let origin = Url::parse(&format!("{}://{host}", if secure { "https" } else { "http" })).map_err(|_| format!("\"{host}\" is not an address"))?;
        WebauthnBuilder::new(name, &origin).and_then(|b| b.rp_name("Demido Studio").build()).map_err(|e| {
            crate::refused::logged("Passkeys cannot work at this address.", &e);
            format!("Passkeys cannot work at {name}.")
        })
    }

    fn passkeys_for(&self, rp_id: &str) -> Result<Vec<(String, Passkey)>> {
        self.db
            .with(|c| {
                c.prepare("SELECT id, passkey FROM passkeys WHERE rp_id = ?1")?.query_map([rp_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()
            })
            .map(|all| all.into_iter().filter_map(|(id, p)| serde_json::from_str(&p).ok().map(|p| (id, p))).collect())
    }

    pub fn passkeys(&self) -> Result<Vec<PasskeyFacts>> {
        self.db.with(|c| {
            c.prepare("SELECT id, name, rp_id, created_at, used_at FROM passkeys ORDER BY created_at")?
                .query_map([], |r| Ok(PasskeyFacts { id: r.get(0)?, name: r.get(1)?, rp_id: r.get(2)?, created_at: r.get(3)?, used_at: r.get(4)? }))?
                .collect()
        })
    }

    /// Starts making a passkey at the address the browser is at: what the browser is asked for, and the ceremony's id.
    pub fn passkey_start(&self, host: &str, secure: bool, name: &str) -> Result<(String, CreationChallengeResponse)> {
        let party = Self::party(host, secure).map_err(Error::Invalid)?;
        let name = name.trim();
        let name = if name.is_empty() { "A passkey".to_string() } else { name.chars().take(60).collect() };
        let existing: Vec<CredentialID> = self.passkeys_for(name_of(host))?.iter().map(|(_, p)| p.cred_id().clone()).collect();
        let (asked, state) =
            party.start_passkey_registration(self.person()?, "demido", "Demido Studio", Some(existing)).map_err(|e| Error::Invalid(crate::refused::logged("The passkey could not be started.", &e)))?;
        let id = random_text(16);
        self.pending().registrations.insert(id.clone(), (Instant::now(), host.to_string(), name, state));
        Ok((id, asked))
    }

    /// Keeps the passkey the browser made.
    pub fn passkey_finish(&self, id: &str, made: &RegisterPublicKeyCredential, secure: bool) -> Result<PasskeyFacts> {
        let (_, host, name, state) = self.pending().registrations.remove(id).ok_or_else(|| Error::Invalid("That passkey was not being made, or took too long: start again.".into()))?;
        let party = Self::party(&host, secure).map_err(Error::Invalid)?;
        let passkey = party.finish_passkey_registration(made, &state).map_err(|e| Error::Invalid(crate::refused::logged("The passkey was not taken. Start again.", &e)))?;
        let facts = PasskeyFacts { id: random_text(8), name, rp_id: name_of(&host).to_string(), created_at: now_ms(), used_at: None };
        let kept = serde_json::to_string(&passkey)?;
        self.db.with(|c| {
            c.execute("INSERT INTO passkeys (id, name, rp_id, passkey, created_at) VALUES (?1, ?2, ?3, ?4, ?5)", rusqlite::params![facts.id, facts.name, facts.rp_id, kept, facts.created_at])
        })?;
        self.events.append("signin.passkey_added", None, json!({ "name": facts.name, "for": facts.rp_id }))?;
        Ok(facts)
    }

    pub fn forget_passkey(&self, id: &str) -> Result<bool> {
        let gone = self.db.with(|c| c.execute("DELETE FROM passkeys WHERE id = ?1", [id]))? > 0;
        if gone {
            self.events.append("signin.passkey_removed", None, json!({ "id": id }))?;
        }
        Ok(gone)
    }

    /// Starts signing in with a passkey at the address the browser is at.
    pub fn sign_in_start(&self, host: &str, secure: bool, who: &str) -> Result<(String, RequestChallengeResponse)> {
        self.may_try(who)?;
        let party = Self::party(host, secure).map_err(Error::Invalid)?;
        let keys: Vec<Passkey> = self.passkeys_for(name_of(host))?.into_iter().map(|(_, p)| p).collect();
        if keys.is_empty() {
            return Err(Error::Invalid(format!("No passkey was made for {}: make one in Settings, from a browser signed in here.", name_of(host))));
        }
        let (asked, state) = party.start_passkey_authentication(&keys).map_err(|e| Error::Invalid(crate::refused::logged("The sign-in could not be started.", &e)))?;
        let id = random_text(16);
        self.pending().authentications.insert(id.clone(), (Instant::now(), host.to_string(), state));
        Ok((id, asked))
    }

    /// Checks what the browser's passkey signed. `Ok`: it is the person.
    pub fn sign_in_finish(&self, id: &str, signed: &PublicKeyCredential, secure: bool, who: &str) -> Result<()> {
        self.may_try(who)?;
        let (_, host, state) = self.pending().authentications.remove(id).ok_or_else(|| Error::Invalid("That sign-in was not started, or took too long: start again.".into()))?;
        let party = Self::party(&host, secure).map_err(Error::Invalid)?;
        self.begin_try(who)?;
        let checked = match party.finish_passkey_authentication(signed, &state) {
            Ok(c) => c,
            Err(e) => {
                self.wrong(who, "passkey");
                return Err(Error::Invalid(crate::refused::logged("The passkey was not accepted. Try again, or sign in another way.", &e)));
            }
        };
        // Its counter and backup state, kept for the next time.
        for (pid, mut passkey) in self.passkeys_for(name_of(&host))? {
            if passkey.cred_id() == checked.cred_id() {
                passkey.update_credential(&checked);
                let kept = serde_json::to_string(&passkey)?;
                self.db.with(|c| c.execute("UPDATE passkeys SET passkey = ?2, used_at = ?3 WHERE id = ?1", rusqlite::params![pid, kept, now_ms()]))?;
            }
        }
        self.right(who);
        self.events.append("signin.passkey", None, json!({ "at": name_of(&host), "from": who }))?;
        Ok(())
    }

    // ───────── a password with a code (F25) ─────────

    pub fn password_set(&self) -> Result<bool> {
        Ok(self.secret("password")?.is_some())
    }

    pub fn code_set(&self) -> Result<bool> {
        Ok(self.secret("code")?.is_some())
    }

    /// Sets the password (`None`: takes it away).
    pub fn set_password(&self, password: Option<&str>) -> Result<()> {
        match password {
            Some(p) => {
                if p.chars().count() < SHORTEST_PASSWORD {
                    return Err(Error::Invalid(format!("A password of at least {SHORTEST_PASSWORD} characters.")));
                }
                use argon2::password_hash::PasswordHasher;
                let hash = argon2::Argon2::default().hash_password(p.as_bytes()).map_err(|e| Error::Other(crate::refused::logged("The password could not be kept.", &e)))?.to_string();
                self.keep_secret("password", Some(&hash))?;
                self.events.append("signin.password_set", None, json!({}))?;
            }
            None => {
                self.keep_secret("password", None)?;
                self.events.append("signin.password_removed", None, json!({}))?;
            }
        }
        Ok(())
    }

    fn totp(secret: &[u8], host: &str) -> Result<totp_rs::Totp> {
        totp_rs::Builder::new()
            .with_secret(secret.to_vec())
            .with_account_name(name_of(host).replace(':', "-"))
            .with_issuer(Some("Demido Studio"))
            .build()
            .map_err(|e| Error::Other(crate::refused::logged("The code could not be set up.", &e)))
    }

    /// Starts setting up the code: a new secret, for the person's authenticator app.
    pub fn code_start(&self, host: &str) -> Result<CodeSetUp> {
        let mut secret = vec![0u8; 20];
        getrandom::fill(&mut secret).expect("the system gives random bytes");
        let totp = Self::totp(&secret, host)?;
        let address = totp.to_url().map_err(|e| Error::Other(e.to_string()))?;
        let written = url::Url::parse(&address).ok().and_then(|u| u.query_pairs().find(|(k, _)| k == "secret").map(|(_, v)| v.into_owned())).unwrap_or_default();
        let picture = qrcode::QrCode::new(address.as_bytes()).map_err(|e| Error::Other(e.to_string()))?.render::<qrcode::render::svg::Color>().min_dimensions(200, 200).build();
        self.pending().code = Some((Instant::now(), secret));
        Ok(CodeSetUp { address, secret: written, picture })
    }

    /// Keeps the code set up, once the person's app gave one that matches.
    pub fn code_finish(&self, code: &str, host: &str) -> Result<()> {
        let secret = self.pending().code.clone().map(|(_, s)| s).ok_or_else(|| Error::Invalid("The code was not being set up, or that took too long: start again.".into()))?;
        let totp = Self::totp(&secret, host)?;
        let step = totp.check(code.trim(), now_ms() as u64 / 1000).ok_or_else(|| Error::Invalid("That code does not match: look at the app again, and type the code it shows now.".into()))?;
        use base64::Engine as _;
        self.keep_secret("code", Some(&base64::engine::general_purpose::STANDARD.encode(&secret)))?;
        self.keep_secret("code_step", Some(&step.to_string()))?;
        self.pending().code = None;
        self.events.append("signin.code_set", None, json!({}))?;
        Ok(())
    }

    pub fn forget_code(&self) -> Result<()> {
        self.keep_secret("code", None)?;
        self.keep_secret("code_step", None)?;
        self.events.append("signin.code_removed", None, json!({}))?;
        Ok(())
    }

    /// Checks the password and the code together. Each code works once.
    pub fn sign_in_with_password(&self, password: &str, code: &str, host: &str, who: &str) -> Result<()> {
        self.may_try(who)?;
        let (Some(hash), Some(secret)) = (self.secret("password")?, self.secret("code")?) else {
            return Err(Error::Invalid("Signing in with a password needs a password and a code, both set in Settings.".into()));
        };
        self.begin_try(who)?;
        use argon2::password_hash::PasswordVerifier;
        let hash = argon2::password_hash::phc::PasswordHash::new(&hash).map_err(|e| Error::Other(e.to_string()))?;
        let password_right = argon2::Argon2::default().verify_password(password.as_bytes(), &hash).is_ok();
        use base64::Engine as _;
        let secret = base64::engine::general_purpose::STANDARD.decode(secret).map_err(|e| Error::Other(e.to_string()))?;
        let code_right = {
            let _one_at_a_time = self.codes.lock().unwrap_or_else(|e| e.into_inner());
            let last: u64 = self.secret("code_step")?.and_then(|s| s.parse().ok()).unwrap_or(0);
            let step = Self::totp(&secret, host)?.check(code.trim(), now_ms() as u64 / 1000).filter(|s| *s > last);
            if let Some(step) = step.filter(|_| password_right) {
                self.keep_secret("code_step", Some(&step.to_string()))?;
            }
            step.is_some()
        };
        match (password_right, code_right) {
            (true, true) => {
                self.right(who);
                self.events.append("signin.password", None, json!({ "at": name_of(host), "from": who }))?;
                Ok(())
            }
            _ => {
                self.wrong(who, "password");
                Err(Error::Invalid("The password or the code is not right (a code works once: wait for the next).".into()))
            }
        }
    }

    // ───────── paired devices (F26) ─────────

    /// A code a device pairs with, good once for ten minutes: three groups of four letters and digits.
    pub fn pairing_code(&self, maker: Vec<String>) -> String {
        const LETTERS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
        let mut b = [0u8; 12];
        getrandom::fill(&mut b).expect("the system gives random bytes");
        let raw: String = b.iter().map(|x| LETTERS[*x as usize % LETTERS.len()] as char).collect();
        let code = format!("{}-{}-{}", &raw[..4], &raw[4..8], &raw[8..]);
        self.pending().pairing.insert(code.clone(), (Instant::now(), maker));
        code
    }

    /// The codes made by a browser that is not signed in any more go: a device paired with one would be a way back in.
    pub fn forget_codes(&self, signed_in: impl Fn(&[String]) -> bool) {
        self.pending().pairing.retain(|_, (_, maker)| maker.is_empty() || signed_in(maker));
    }

    /// Pairs a device with a code: its token, which is kept only as a fingerprint here.
    pub fn pair(&self, code: &str, name: &str, who: &str) -> Result<(Device, String)> {
        self.begin_try(who)?;
        let code = code.trim().to_uppercase();
        if self.pending().pairing.remove(&code).is_none() {
            self.wrong(who, "pairing");
            return Err(Error::Invalid("That pairing code is not right, was used, or is older than ten minutes: make one in Settings.".into()));
        }
        let token = format!("{DEVICE_TOKEN}{}", random_text(32));
        let name = name.trim();
        let device = Device { id: random_text(8), name: if name.is_empty() { "A device".into() } else { name.chars().take(60).collect() }, created_at: now_ms(), used_at: None };
        self.db.with(|c| c.execute("INSERT INTO devices (id, name, token, created_at) VALUES (?1, ?2, ?3, ?4)", rusqlite::params![device.id, device.name, fingerprint(&token), device.created_at]))?;
        self.right(who);
        self.events.append("signin.device_paired", None, json!({ "name": device.name, "from": who }))?;
        Ok((device, token))
    }

    /// The paired device a token is, if any.
    pub fn device(&self, token: &str) -> Option<String> {
        if !token.starts_with(DEVICE_TOKEN) {
            return None;
        }
        let print = fingerprint(token);
        let id: String = self.db.with(|c| c.query_row("SELECT id FROM devices WHERE token = ?1", [&print], |r| r.get(0))).ok()?;
        let _ = self.db.with(|c| c.execute("UPDATE devices SET used_at = ?2 WHERE id = ?1", rusqlite::params![id, now_ms()]));
        Some(id)
    }

    /// Whether a device is still paired.
    pub fn is_paired(&self, id: &str) -> bool {
        self.db.with(|c| c.query_row("SELECT count(*) FROM devices WHERE id = ?1", [id], |r| r.get::<_, i64>(0))).is_ok_and(|n| n > 0)
    }

    pub fn devices(&self) -> Result<Vec<Device>> {
        self.db.with(|c| {
            c.prepare("SELECT id, name, created_at, used_at FROM devices ORDER BY created_at")?
                .query_map([], |r| Ok(Device { id: r.get(0)?, name: r.get(1)?, created_at: r.get(2)?, used_at: r.get(3)? }))?
                .collect()
        })
    }

    pub fn forget_device(&self, id: &str) -> Result<bool> {
        let gone = self.db.with(|c| c.execute("DELETE FROM devices WHERE id = ?1", [id]))? > 0;
        if gone {
            self.events.append("signin.device_removed", None, json!({ "id": id }))?;
        }
        Ok(gone)
    }

    // ───────── what the window shows ─────────

    pub fn here(&self, host: &str, secure: bool) -> Result<Here> {
        let party = Self::party(host, secure);
        let passkey = party.is_ok() && !self.passkeys_for(name_of(host))?.is_empty();
        Ok(Here {
            host: host.to_string(),
            this_computer: this_computer(host),
            passkeys_possible: party.is_ok(),
            why_no_passkeys: party.err(),
            passkey,
            password: self.password_set()? && self.code_set()?,
        })
    }
}

#[cfg(test)]
mod tests;
