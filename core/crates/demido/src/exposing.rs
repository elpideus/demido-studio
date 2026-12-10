//! `demido server` (DECISIONS F30): how this server is reached, and the four ways of letting other devices reach it.
//! Each way sets the settings it needs, runs what another program must do when the person says so, starts the server
//! again so that it takes effect, and says what is left to do outside Demido.

use std::io::{IsTerminal, Write};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use demido_core::certificates::{self, Lan};
use demido_core::paths::Paths;
use serde_json::{Value, json};

use crate::Server;

/// The port beyond this computer, unless one is given.
const PORT: u16 = 7443;

/// The ways, as `demido server expose` takes them and as its question lists them.
const WAYS: [(&str, &str); 4] = [
    ("network", "Devices on the same network (Wi-Fi, at home or at work). Demido makes its own certificate; each device trusts it once."),
    ("tailscale", "Your devices anywhere, through your tailnet (Tailscale Serve). Nothing is open to the internet."),
    ("proxy", "A reverse proxy on this computer (Caddy, nginx) that already serves a domain of yours with its certificate."),
    ("internet", "A domain of yours that points at this computer, with a certificate from Let's Encrypt. Open to the internet."),
];

/// What the person gave on the command line.
pub(crate) struct Asked {
    pub how: Option<String>,
    pub names: Vec<String>,
    pub port: Option<u16>,
    pub email: Option<String>,
    pub yes: bool,
}

/// The settings, through the running server when there is one (it holds them, and tells every window), or on the
/// files when none runs.
struct Settings {
    server: Option<Server>,
    files: Option<Files>,
}

struct Files {
    db: Arc<demido_core::db::Db>,
    events: Arc<demido_core::events::EventLog>,
    settings: demido_core::settings::Settings,
}

impl Settings {
    fn open(paths: &Paths) -> Result<Self> {
        if let Some(server) = Server::find(paths) {
            return Ok(Self { server: Some(server), files: None });
        }
        let db = Arc::new(demido_core::db::Db::open(&paths.db())?);
        let events = Arc::new(demido_core::events::EventLog::new(db.clone()));
        let settings = demido_core::settings::Settings::load(db.clone(), events.clone())?;
        Ok(Self { server: None, files: Some(Files { db, events, settings }) })
    }

    fn text(&self, id: &str) -> Result<String> {
        let value = match (&self.server, &self.files) {
            (Some(s), _) => s.get(&format!("/api/v1/settings/{id}"))?["value"].clone(),
            (None, Some(f)) => f.settings.get(id)?.value,
            _ => unreachable!(),
        };
        Ok(value.as_str().unwrap_or_default().to_string())
    }

    fn set(&self, id: &str, value: &str) -> Result<()> {
        match (&self.server, &self.files) {
            (Some(s), _) => {
                s.send("PUT", &format!("/api/v1/settings/{id}"), Some(&json!({ "value": value })))?;
            }
            (None, Some(f)) => {
                f.settings.set(id, json!(value))?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    /// Whether anyone can sign in from elsewhere yet: a passkey, a password with its code, or a paired device.
    fn ways_to_sign_in(&self) -> Result<(usize, bool, usize)> {
        Ok(match (&self.server, &self.files) {
            (Some(s), _) => {
                let security = s.get("/api/v1/security")?;
                let count = |k: &str| security[k].as_array().map_or(0, Vec::len);
                (count("passkeys"), security["password"].as_bool() == Some(true) && security["code"].as_bool() == Some(true), count("devices"))
            }
            (None, Some(f)) => {
                let signin = demido_core::signin::SignIn::new(f.db.clone(), f.events.clone());
                (signin.passkeys()?.len(), signin.password_set()? && signin.code_set()?, signin.devices()?.len())
            }
            _ => unreachable!(),
        })
    }
}

/// The names in `server.names`, with these added after them: each once, as a `Host` writes it.
fn with_names(now: &str, more: &[String]) -> String {
    let mut all: Vec<String> = Vec::new();
    for name in now.split([',', ' ']).map(str::to_string).chain(more.iter().cloned()) {
        let name = name.trim().trim_end_matches('.').to_ascii_lowercase();
        if !name.is_empty() && !all.contains(&name) {
            all.push(name);
        }
    }
    all.join(", ")
}

fn port_of(address: &str) -> Option<u16> {
    address.trim().rsplit_once(':').and_then(|(_, p)| p.parse().ok())
}

fn url(host: &str, port: u16) -> String {
    if port == 443 { format!("https://{host}") } else { format!("https://{host}:{port}") }
}

/// Asks a question with yes for an answer when Enter is pressed. Nobody to ask: the person says so with --yes.
fn confirm(question: &str) -> Result<bool> {
    if !std::io::stdin().is_terminal() {
        bail!("\"{question}\" needs an answer, and there is nobody at this terminal to give it: add --yes.");
    }
    print!("{question} [Y/n] ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    Ok(matches!(answer.trim().to_ascii_lowercase().as_str(), "" | "y" | "yes"))
}

/// Asks for a line of text; empty when the person only pressed Enter.
fn ask_text(question: &str) -> Result<String> {
    print!("{question} ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    Ok(answer.trim().to_string())
}

/// What a way changes, and what is left after.
struct Change {
    settings: Vec<(&'static str, String)>,
    /// A command of another program that does its part, run when the person says so.
    run: Option<Vec<String>>,
    /// What to say once it is done.
    after: Vec<String>,
}

// ───────── how it is ─────────

/// `demido server`: where this server answers, with what certificate, and to which names.
pub(crate) fn show(paths: &Paths, as_json: bool) -> Result<()> {
    let settings = Settings::open(paths)?;
    let (address, remote, tls, names) = (settings.text("server.address")?, settings.text("server.remote")?, settings.text("server.tls")?, settings.text("server.names")?);
    let lan = Lan::new(paths.home());
    let answers_to: Vec<String> = (if tls == "lan" { Lan::names(&names) } else { names.clone() }).split([',', ' ']).map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).collect();
    // Where the running server says it is reached; or, with none running, where it would be.
    let running: Option<Value> = settings.server.as_ref().and_then(|_| serde_json::from_str(&std::fs::read_to_string(paths.running()).ok()?).ok());
    let beyond = match &running {
        Some(note) => note["remote"].as_str().map(str::to_string),
        None => remote.trim().to_socket_addrs().ok().and_then(|mut a| a.next()).map(|at| demido_core::listening::remote_url(at, &answers_to)),
    };
    let certificate = match tls.as_str() {
        "lan" => demido_core::listening::certificate_fingerprint(&paths.home().join("tls").join("server.pem").to_string_lossy()),
        "acme" => None,
        _ => demido_core::listening::certificate_fingerprint(&settings.text("server.tlsCert")?),
    };
    let authority = if tls == "lan" { lan.authority_fingerprint() } else { None };
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "running": settings.server.is_some(),
                "address": format!("http://{}", running.as_ref().and_then(|n| n["address"].as_str()).unwrap_or(address.as_str())),
                "remote": beyond,
                "tls": tls,
                "names": answers_to,
                "certificate": certificate,
                "authority": authority,
            }))?
        );
        return Ok(());
    }
    if settings.server.is_none() {
        println!("No server is running: this is how it starts.\n");
    }
    println!("On this computer:  http://{}", running.as_ref().and_then(|n| n["address"].as_str()).unwrap_or(address.as_str()));
    match &beyond {
        None => {
            println!("Beyond it:         nowhere. Only this computer reaches it, unless Tailscale Serve or a proxy on this computer sends to it.");
        }
        Some(at) => {
            println!("Beyond it:         {at}");
            println!(
                "Certificate:       {}",
                match tls.as_str() {
                    "lan" => "Demido's own, for this network".to_string(),
                    "acme" => "from Let's Encrypt (`demido events` shows how getting it went)".to_string(),
                    _ => format!("your own, {}", settings.text("server.tlsCert")?),
                }
            );
            if let Some(print) = &certificate {
                println!("  its fingerprint: {print}");
            }
            if let Some(print) = &authority {
                println!("Demido's authority, which a device trusts once: {at}/authority.crt");
                println!("  its fingerprint: {print}");
            }
        }
    }
    if !answers_to.is_empty() {
        println!("Names it answers to: {}", answers_to.join(", "));
    }
    println!("\n`demido server expose` lets other devices reach it; `demido server close` keeps it to this computer.");
    Ok(())
}

// ───────── opening it ─────────

/// `demido server expose`: one of the four ways, asked when not given.
pub(crate) fn expose(paths: &Paths, asked: Asked) -> Result<()> {
    let settings = Settings::open(paths)?;
    let how = match &asked.how {
        Some(how) => how.trim().to_ascii_lowercase(),
        None if std::io::stdin().is_terminal() => {
            println!("How should other devices reach this Demido?\n");
            for (i, (way, said)) in WAYS.iter().enumerate() {
                println!("  {}. {way:<10} {said}", i + 1);
            }
            let chosen = ask_text("\nWhich? [1-4]")?;
            match chosen.parse::<usize>().ok().and_then(|n| WAYS.get(n.wrapping_sub(1))).map(|(w, _)| *w).or_else(|| WAYS.iter().map(|(w, _)| *w).find(|w| *w == chosen)) {
                Some(way) => way.to_string(),
                None => bail!("Nothing was changed."),
            }
        }
        None => bail!("Say how: demido server expose network | tailscale | proxy | internet."),
    };
    let change = match how.as_str() {
        "network" | "lan" => network(paths, &settings, &asked)?,
        "tailscale" => tailscale(&settings, &asked)?,
        "proxy" => proxy(&settings, &asked)?,
        "internet" | "domain" => internet(&settings, &asked)?,
        other => bail!("\"{other}\" is not one of the ways: network, tailscale, proxy or internet."),
    };
    apply(paths, &settings, change, asked.yes)
}

/// Devices on the same network (F28): HTTPS on every address, with a certificate of Demido's own authority.
fn network(paths: &Paths, settings: &Settings, asked: &Asked) -> Result<Change> {
    let port = asked.port.or_else(|| settings.text("server.remote").ok().as_deref().and_then(port_of)).unwrap_or(PORT);
    let names = with_names(&settings.text("server.names")?, &asked.names);
    // Made now, so that its fingerprint can be compared before the server has even started with it.
    let authority = Lan::new(paths.home()).authority_made()?;
    let mut reach: Vec<String> = certificates::local_name().map(|n| url(&n, port)).into_iter().collect();
    reach.extend(certificates::network_addresses().into_iter().map(|ip| match ip {
        IpAddr::V4(v4) => url(&v4.to_string(), port),
        IpAddr::V6(v6) => url(&format!("[{v6}]"), port),
    }));
    let first = reach.first().cloned().unwrap_or_else(|| url("<this computer's address>", port));
    let mut after = vec![String::new()];
    if reach.is_empty() {
        after.push("This computer has no address on a private network right now: connect it to one, and it answers there.".into());
    } else {
        after.push("Devices on this network reach it at:".into());
        after.extend(reach.iter().map(|r| format!("    {r}")));
    }
    after.extend([
        String::new(),
        "The first time, a device does not know Demido's authority. Either trust it once on the device: open".into(),
        format!("    {first}/authority.crt"),
        "and install what it downloads as a trusted authority (on a phone: from Settings, as a CA certificate). Before you".into(),
        format!("trust it, compare its fingerprint with this one:\n    {authority}"),
        "Or pair a computer from its command line, which compares the certificate's own fingerprint with you instead:".into(),
        format!("    demido remote add <name> {first} <code>   (the code: Settings, Signing in, Pair a device)"),
        String::new(),
        format!("Passkeys work at a name (such as the .local one), not at an address by numbers. A firewall here must let TCP {port} in."),
    ]);
    Ok(Change { settings: vec![("server.remote", format!("0.0.0.0:{port}")), ("server.tls", "lan".into()), ("server.names", names)], run: None, after })
}

/// Your tailnet (F30): Tailscale Serve, in front of this computer's own address, with Tailscale's certificate. Demido
/// answers to the tailnet's name for this computer; Tailscale Serve keeps that name in `Host`.
fn tailscale(settings: &Settings, asked: &Asked) -> Result<Change> {
    let out = std::process::Command::new("tailscale").args(["status", "--json"]).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound { anyhow!("Tailscale is not installed on this computer: https://tailscale.com/download") } else { anyhow!("Tailscale could not be asked ({e}).") }
    })?;
    let status: Value = serde_json::from_slice(&out.stdout).map_err(|_| anyhow!("Tailscale did not say how it is: {}", String::from_utf8_lossy(&out.stderr).trim()))?;
    if status["BackendState"].as_str() != Some("Running") {
        bail!("Tailscale is not connected here (it says \"{}\"): `tailscale up` first.", status["BackendState"].as_str().unwrap_or("?"));
    }
    let name = status["Self"]["DNSName"]
        .as_str()
        .map(|n| n.trim_end_matches('.').to_ascii_lowercase())
        .filter(|n| !n.is_empty())
        .context("Tailscale gave this computer no name: turn on MagicDNS for the tailnet.")?;
    let address = settings.text("server.address")?;
    let mut more = asked.names.clone();
    more.push(name.clone());
    Ok(Change {
        settings: vec![("server.names", with_names(&settings.text("server.names")?, &more))],
        // Its own HTTPS on 443, to the plain address on this computer.
        run: Some(vec!["tailscale".into(), "serve".into(), "--bg".into(), format!("http://{address}")]),
        after: vec![
            String::new(),
            format!("Your devices on the tailnet reach it at https://{name} (passkeys work there)."),
            "If Tailscale asks, let the tailnet have HTTPS certificates: its link says where.".into(),
            "`demido server close` stops it (tailscale serve --https=443 off).".into(),
        ],
    })
}

/// A reverse proxy on this computer (F30): it keeps the name in `Host` and sends to this computer's own address, so
/// Demido knows the request came over HTTPS; it never reads X-Forwarded headers.
fn proxy(settings: &Settings, asked: &Asked) -> Result<Change> {
    let mut names = asked.names.clone();
    if names.is_empty() && std::io::stdin().is_terminal() {
        names.extend(ask_text("The domain the proxy serves Demido at (such as demido.example.org):")?.split([',', ' ']).filter(|n| !n.is_empty()).map(str::to_string));
    }
    let Some(name) = names.first().map(|n| n.trim().trim_end_matches('.').to_ascii_lowercase()) else {
        bail!("Say the domain the proxy serves Demido at: --name demido.example.org.");
    };
    let address = settings.text("server.address")?;
    Ok(Change {
        settings: vec![("server.names", with_names(&settings.text("server.names")?, &names))],
        run: None,
        after: vec![
            String::new(),
            "Have the proxy send to Demido on this computer's own address, with the name as it came. For Caddy:".into(),
            String::new(),
            format!("    {name} {{\n        reverse_proxy {address}\n    }}"),
            String::new(),
            "For nginx, inside the server block of the name, with its certificate (Demido streams and uses WebSockets):".into(),
            String::new(),
            format!(
                "    location / {{\n        proxy_pass http://{address};\n        proxy_http_version 1.1;\n        proxy_set_header Host $host;\n        proxy_set_header Upgrade $http_upgrade;\n        proxy_set_header Connection $connection_upgrade;\n        proxy_buffering off;\n        proxy_read_timeout 1d;\n        client_max_body_size 0;\n    }}"
            ),
            "    (with `map $http_upgrade $connection_upgrade { default upgrade; '' close; }` in the http block)".into(),
            String::new(),
            format!("Then open https://{name}. The proxy must be on this computer: one elsewhere cannot reach {address}."),
        ],
    })
}

/// A domain that points here, with Let's Encrypt's certificate (F29), fetched and renewed by Demido on its own HTTPS
/// listener (TLS-ALPN-01): port 443 of the domain must reach it.
fn internet(settings: &Settings, asked: &Asked) -> Result<Change> {
    let terminal = std::io::stdin().is_terminal();
    let mut names = asked.names.clone();
    if names.is_empty() && terminal {
        names.extend(ask_text("The domain that points at this computer (such as demido.example.org):")?.split([',', ' ']).filter(|n| !n.is_empty()).map(str::to_string));
    }
    let names: Vec<String> = names.iter().map(|n| n.trim().trim_end_matches('.').to_ascii_lowercase()).collect();
    let domains = certificates::acme_names(&names).map_err(|_| anyhow!("Say the domain that points at this computer: --name demido.example.org (not an address by numbers, not a .local name)."))?;
    let email = match &asked.email {
        Some(e) => e.trim().to_string(),
        None if terminal => ask_text("An address Let's Encrypt may write to about the certificate (Enter for none):")?,
        None => settings.text("server.acmeEmail")?,
    };
    let port = asked.port.unwrap_or_else(port_for_internet);
    // Where the domain points now: said, so that a mistake shows before Let's Encrypt is asked.
    let mut after = vec![String::new()];
    for domain in &domains {
        match (domain.as_str(), 443).to_socket_addrs() {
            Ok(found) => {
                let found: Vec<IpAddr> = found.map(|a: SocketAddr| a.ip()).collect();
                let private = found.iter().all(|ip| match ip {
                    IpAddr::V4(v4) => v4.is_private() || v4.is_loopback(),
                    IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
                });
                after.push(format!("{domain} points at {}.", found.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")));
                if private {
                    after.push("That is an address on a private network: Let's Encrypt cannot reach it. Point the domain at this network's public address.".into());
                }
            }
            Err(_) => after.push(format!("{domain} does not point anywhere yet: give it an A (or AAAA) record with this network's public address.")),
        }
    }
    let here = certificates::network_addresses().into_iter().find(IpAddr::is_ipv4).map_or_else(|| "this computer".to_string(), |ip| ip.to_string());
    after.extend([
        if port == 443 { format!("On the router, forward TCP 443 to {here}.") } else { format!("On the router, forward TCP 443 to {here}, port {port}.") },
        format!("Then open https://{}. The first certificate comes a few seconds after the server starts:", domains[0]),
        "`demido events` says server.certificate, or server.certificate_failed and why.".into(),
        String::new(),
        "Demido is then on the internet: anyone can try to sign in. Only a passkey, or a password with its code, gets in,".into(),
        "and wrong guesses are held back.".into(),
    ]);
    let mut changes = vec![("server.remote", format!("0.0.0.0:{port}")), ("server.tls", "acme".to_string()), ("server.names", with_names(&settings.text("server.names")?, &names))];
    if !email.is_empty() {
        changes.push(("server.acmeEmail", email));
    }
    Ok(Change { settings: changes, run: None, after })
}

/// The port to listen on for the internet: 443 where an ordinary user may, otherwise 7443 with the router forwarding
/// 443 to it.
fn port_for_internet() -> u16 {
    #[cfg(target_os = "linux")]
    {
        let lowest = std::fs::read_to_string("/proc/sys/net/ipv4/ip_unprivileged_port_start").ok().and_then(|s| s.trim().parse::<u16>().ok()).unwrap_or(1024);
        if lowest <= 443 { 443 } else { PORT }
    }
    // macOS lets an ordinary user listen on 443 on every address; so does Windows.
    #[cfg(not(target_os = "linux"))]
    {
        443
    }
}

// ───────── closing it ─────────

/// `demido server close`: answered on this computer only again. It stops listening beyond it and forgets the names it
/// answered to, so that a proxy or Tailscale Serve still sending to it is refused.
pub(crate) fn close(paths: &Paths, yes: bool) -> Result<()> {
    let settings = Settings::open(paths)?;
    let names = settings.text("server.names")?;
    let tailnet = names.split([',', ' ']).any(|n| n.trim().trim_end_matches('.').ends_with(".ts.net"));
    let change = Change {
        settings: vec![("server.remote", String::new()), ("server.names", String::new())],
        run: tailnet.then(|| vec!["tailscale".into(), "serve".into(), "--https=443".into(), "off".into()]),
        after: vec![String::new(), "Only this computer reaches it now. Browsers signed in elsewhere stay signed in, for when it opens again; Settings, under Signing in, signs them out.".into()],
    };
    apply(paths, &settings, change, yes)
}

/// Changes the settings, runs the other program's part, and starts the server again.
fn apply(paths: &Paths, settings: &Settings, change: Change, yes: bool) -> Result<()> {
    let mut changing = Vec::new();
    for (id, value) in &change.settings {
        let now = settings.text(id)?;
        if now.trim() != value.trim() {
            changing.push((*id, now, value.clone()));
        }
    }
    if changing.is_empty() {
        println!("The settings are already so.");
    } else {
        println!("These settings change:");
        let shown = |v: &str| if v.is_empty() { "(none)".to_string() } else { v.to_string() };
        for (id, was, will) in &changing {
            println!("    {id:<17} {} → {}", shown(was), shown(will));
        }
        if !yes && !confirm("Change them?")? {
            bail!("Nothing was changed.");
        }
        for (id, _, will) in &changing {
            settings.set(id, will)?;
        }
    }
    if let Some(command) = &change.run {
        println!("\nThe rest is {}'s: {}", command[0], command.join(" "));
        if yes || confirm("Run it now?")? {
            match std::process::Command::new(&command[0]).args(&command[1..]).status() {
                Ok(s) if s.success() => {}
                Ok(s) => eprintln!("It ended with {s}: run it again when what it said is done."),
                Err(e) => eprintln!("It could not be run ({e})."),
            }
        }
    }
    if !changing.is_empty() {
        start_again(paths, settings, yes)?;
    }
    for line in &change.after {
        println!("{line}");
    }
    if !change.settings.iter().any(|(id, v)| *id == "server.remote" && v.is_empty()) {
        let (passkeys, password, devices) = settings.ways_to_sign_in()?;
        if passkeys == 0 && !password && devices == 0 {
            println!("\nNobody can sign in from elsewhere yet. On this computer, in Settings, under Signing in: make a passkey, or set a");
            println!("password with a code, or pair a device. `demido open` opens Demido here, signed in.");
        }
    }
    Ok(())
}

/// The server takes where it listens when it starts: asked to start again, and waited for.
fn start_again(paths: &Paths, settings: &Settings, yes: bool) -> Result<()> {
    let Some(server) = &settings.server else {
        println!("\nIt takes effect when the server starts (demido serve, or the desktop app).");
        return Ok(());
    };
    if !yes && !confirm("\nThe server takes this when it starts again. Start it again now?")? {
        println!("It takes effect the next time the server starts.");
        return Ok(());
    }
    let pid = |note: Option<String>| note.and_then(|n| serde_json::from_str::<Value>(&n).ok()).and_then(|n| n["pid"].as_u64());
    let before = pid(std::fs::read_to_string(paths.running()).ok());
    server.send("POST", "/api/v1/server/restart", None)?;
    let asked = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(300));
        if Server::find(paths).is_some() && pid(std::fs::read_to_string(paths.running()).ok()) != before {
            println!("Started again.");
            return Ok(());
        }
        if asked.elapsed() > Duration::from_secs(90) {
            bail!("The server was asked to start again, and has not after 90 seconds: `demido status` and `demido events` say more.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_added_once_as_a_host_writes_them() {
        assert_eq!(with_names("demido.example.org, Laptop.tail1.ts.net.", &["laptop.tail1.ts.net".into(), "Other.Example.org".into()]), "demido.example.org, laptop.tail1.ts.net, other.example.org");
        assert_eq!(with_names("", &[]), "");
        assert_eq!((port_of("0.0.0.0:7443"), port_of("[::]:443"), port_of("")), (Some(7443), Some(443), None));
        assert_eq!((url("demido.example.org", 443), url("192.168.1.20", 7443)), ("https://demido.example.org".to_string(), "https://192.168.1.20:7443".to_string()));
    }
}
