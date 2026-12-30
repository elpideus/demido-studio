//! The certificate Demido shows beyond this computer (DECISIONS F28, F29; research note 05, section 3.5), by
//! `server.tls`:
//!
//! - **`files`**: the person's own certificate and key (`server.tlsCert`, `server.tlsKey`), as before (F15).
//! - **`lan`**: an authority of Demido's own for the local network, made once on this computer, which signs a
//!   certificate for this computer's network addresses, its `.local` name and `server.names`. A device trusts that
//!   authority once (its certificate is served at `/authority.pem`, its fingerprint shown in Settings), or a paired
//!   device trusts the certificate by its fingerprint (F26). The certificate is made again when it has a month left or
//!   the names change. Passkeys do not work at an address by numbers (F24): there, the password and a code (F25).
//! - **`acme`**: a certificate for `server.names` fetched from Let's Encrypt (ACME, TLS-ALPN-01, on the HTTPS listener
//!   itself, rustls-acme) and renewed before it runs out. The names must point at this computer, and port 443 there
//!   must reach the HTTPS listener.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio_rustls::rustls;

use crate::{Error, Result, now_ms};

/// How long the authority, and each certificate it signs, are good.
const AUTHORITY_DAYS: i64 = 3650;
const CERTIFICATE_DAYS: i64 = 397;
/// A certificate with less than this left is made again.
const RENEW_WITHIN_DAYS: i64 = 30;
const DAY_MS: i64 = 86_400_000;

/// What is kept beside the authority and the certificate: what they were made with, to sign again and to know when.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
struct Made {
    name: String,
    names: Vec<String>,
    addresses: Vec<IpAddr>,
    made_at: i64,
    until: i64,
}

/// Demido's own authority for the local network, and the certificate it signs for this computer.
pub struct Lan {
    dir: PathBuf,
}

/// The names Demido's own authority may sign for, and nothing else (F28): its certificate says so (name constraints),
/// so that a device that trusts it trusts it for nothing on the internet, whoever has its key.
const LOCAL_SUFFIXES: [&str; 6] = ["local", "lan", "home", "home.arpa", "internal", "localhost"];

/// The addresses it may sign for: private IPv4, loopback, and IPv6 unique local and loopback.
fn local_ranges() -> [(IpAddr, u8); 6] {
    use std::net::{Ipv4Addr, Ipv6Addr};
    [
        (Ipv4Addr::new(10, 0, 0, 0).into(), 8),
        (Ipv4Addr::new(172, 16, 0, 0).into(), 12),
        (Ipv4Addr::new(192, 168, 0, 0).into(), 16),
        (Ipv4Addr::new(127, 0, 0, 0).into(), 8),
        (Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 0).into(), 7),
        (Ipv6Addr::LOCALHOST.into(), 128),
    ]
}

fn local_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
    }
}

/// Whether Demido's own authority may sign for this name or address: one of a local network.
pub fn local_enough(name: &str) -> bool {
    let name = name.trim().trim_end_matches('.').to_ascii_lowercase();
    match name.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>() {
        Ok(ip) => local_address(ip),
        Err(_) => LOCAL_SUFFIXES.iter().any(|s| name == *s || name.ends_with(&format!(".{s}"))),
    }
}

/// This computer's addresses on its networks: the private ones (IPv4 private, IPv6 unique local), which a device on
/// the same network reaches it by.
pub fn network_addresses() -> Vec<IpAddr> {
    // A computer's own virtual networks (containers', virtual machines', VPNs') are no network a device is on.
    const VIRTUAL: [&str; 14] = ["docker", "br-", "veth", "virbr", "vmnet", "vboxnet", "cni", "flannel", "podman", "lxcbr", "lxdbr", "tailscale", "utun", "zt"];
    let Ok(networks) = sysinfo::Networks::new_with_refreshed_list() else { return Vec::new() };
    let mut found: Vec<IpAddr> = networks
        .iter()
        .filter(|(name, _)| {
            let name = name.to_string_lossy();
            !VIRTUAL.iter().any(|v| name.to_ascii_lowercase().starts_with(v)) && !name.contains("vEthernet")
        })
        .flat_map(|(_, n)| n.ip_networks().iter().map(|ip| ip.addr))
        .filter(|ip| match ip {
            IpAddr::V4(v4) => v4.is_private(),
            IpAddr::V6(v6) => (v6.segments()[0] & 0xfe00) == 0xfc00,
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

/// This computer's name on the local network, as mDNS gives it: `<host>.local`.
pub fn local_name() -> Option<String> {
    let host = sysinfo::System::host_name().ok()?.trim().to_ascii_lowercase();
    (!host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| format!("{host}.local"))
}

/// A day, as a certificate's dates are written: the day of a moment, in UTC.
fn ymd(ms: i64) -> (i32, u8, u8) {
    let day = jiff::tz::TimeZone::UTC.to_datetime(jiff::Timestamp::from_millisecond(ms).unwrap_or(jiff::Timestamp::UNIX_EPOCH)).date();
    (i32::from(day.year()), day.month() as u8, day.day() as u8)
}

macro_rules! date {
    ($ms:expr) => {{
        let (y, m, d) = ymd($ms);
        rcgen::date_time_ymd(y, m, d)
    }};
}

impl Lan {
    pub fn new(home: &Path) -> Self {
        Self { dir: home.join("tls") }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn read_made(&self, name: &str) -> Option<Made> {
        serde_json::from_str(&std::fs::read_to_string(self.path(name)).ok()?).ok()
    }

    /// The authority's parameters, as it was made: what signs with it again.
    fn authority_params(made: &Made) -> Result<rcgen::CertificateParams> {
        let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).map_err(|e| Error::Other(e.to_string()))?;
        params.distinguished_name = rcgen::DistinguishedName::new();
        params.distinguished_name.push(rcgen::DnType::CommonName, made.name.clone());
        params.distinguished_name.push(rcgen::DnType::OrganizationName, "Demido Studio");
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Constrained(0));
        params.name_constraints = Some(rcgen::NameConstraints {
            permitted_subtrees: LOCAL_SUFFIXES
                .iter()
                .map(|s| rcgen::GeneralSubtree::DnsName((*s).to_string()))
                .chain(local_ranges().into_iter().map(|(ip, prefix)| rcgen::GeneralSubtree::IpAddress(rcgen::CidrSubnet::from_addr_prefix(ip, prefix))))
                .collect(),
            excluded_subtrees: Vec::new(),
        });
        params.key_usages = vec![rcgen::KeyUsagePurpose::KeyCertSign, rcgen::KeyUsagePurpose::CrlSign, rcgen::KeyUsagePurpose::DigitalSignature];
        params.not_before = date!(made.made_at - DAY_MS);
        params.not_after = date!(made.until);
        Ok(params)
    }

    /// The authority, made the first time it is needed.
    fn authority(&self) -> Result<(rcgen::CertificateParams, rcgen::KeyPair)> {
        // Another authority would have to be trusted again on every device, so one is made only when there is none: an
        // authority that is there and cannot be read is said to be so.
        if let (Some(made), Some(key)) = (crate::files::read_json::<Made>(&self.path("authority.json"))?, crate::files::read_text(&self.path("authority-key.pem"))?) {
            let key = rcgen::KeyPair::from_pem(&key).map_err(|e| Error::Other(crate::refused::logged("Demido's authority's key cannot be read: its file is damaged.", &e)))?;
            return Ok((Self::authority_params(&made)?, key));
        }
        std::fs::create_dir_all(&self.dir)?;
        let host = sysinfo::System::host_name().ok().filter(|h| !h.trim().is_empty()).unwrap_or_else(|| "this computer".into());
        let now = now_ms();
        let made = Made { name: format!("Demido Studio on {host}"), names: Vec::new(), addresses: Vec::new(), made_at: now, until: now + AUTHORITY_DAYS * DAY_MS };
        let params = Self::authority_params(&made)?;
        let key = rcgen::KeyPair::generate().map_err(|e| Error::Other(e.to_string()))?;
        let cert = params.self_signed(&key).map_err(|e| Error::Other(crate::refused::logged("Demido's authority could not be made.", &e)))?;
        crate::files::write_private(&self.path("authority-key.pem"), key.serialize_pem())?;
        crate::files::write(&self.path("authority.pem"), cert.pem())?;
        crate::files::write(&self.path("authority.json"), serde_json::to_string_pretty(&made)?)?;
        Ok((params, key))
    }

    /// The authority's certificate, for a device to trust, once it was made.
    pub fn authority_pem(&self) -> Option<String> {
        std::fs::read_to_string(self.path("authority.pem")).ok()
    }

    pub fn authority_fingerprint(&self) -> Option<String> {
        use rustls::pki_types::CertificateDer;
        use rustls::pki_types::pem::PemObject;
        let der = CertificateDer::from_pem_slice(self.authority_pem()?.as_bytes()).ok()?;
        Some(crate::remote::fingerprint(&der))
    }

    /// The names a server with Demido's own certificate answers to: those given (`server.names`), this computer's
    /// `.local` name, and its addresses on its networks (IPv6 in brackets, as a `Host` writes it). Comma-separated, as
    /// `server.names` is.
    ///
    /// The local names given come first (the first is the address shown), then the `.local` name and the addresses, then
    /// the other names given (a Tailscale name, a proxy's), which the certificate is not for but the server still
    /// answers to on this computer's own address.
    pub fn names(given: &str) -> String {
        let (local, other): (Vec<String>, Vec<String>) = given.split([',', ' ']).map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).partition(|n| local_enough(n));
        let mut all = local;
        all.extend(local_name());
        all.extend(network_addresses().into_iter().map(|ip| match ip {
            IpAddr::V4(v4) => v4.to_string(),
            IpAddr::V6(v6) => format!("[{v6}]"),
        }));
        all.extend(other);
        all.join(",")
    }

    /// The authority's fingerprint, the authority made first if it was not: what `demido server expose` shows before the
    /// server has started with it (F30).
    pub fn authority_made(&self) -> Result<String> {
        self.authority()?;
        self.authority_fingerprint().ok_or_else(|| Error::Other("Demido's authority's certificate is missing.".into()))
    }

    /// The certificate for these names and addresses, signed by the authority: made, or made again when it has less
    /// than a month left or was made for others. Its file (with the authority after it) and its key's.
    pub fn certificate(&self, names: &[String], addresses: &[IpAddr]) -> Result<(PathBuf, PathBuf)> {
        let (cert_at, key_at) = (self.path("server.pem"), self.path("server-key.pem"));
        // Only local names and addresses: the authority signs for nothing else, and a device would refuse it.
        let mut names: Vec<String> = names.iter().map(|n| n.trim().trim_end_matches('.').to_ascii_lowercase()).filter(|n| !n.is_empty() && local_enough(n)).collect();
        names.sort();
        names.dedup();
        let mut addresses: Vec<IpAddr> = addresses.iter().copied().filter(|ip| local_address(*ip)).collect();
        if names.is_empty() && addresses.is_empty() {
            return Err(Error::Invalid(
                "Demido's own certificate is for this computer's names and addresses on a local network, and it has none (a name ending in .local, .lan, .home or .internal, or a private address). For a domain: a certificate from Let's Encrypt, or your own.".into(),
            ));
        }
        addresses.sort();
        addresses.dedup();
        let now = now_ms();
        if let Some(made) = self.read_made("server.json")
            && made.names == names
            && made.addresses == addresses
            && made.until - now > RENEW_WITHIN_DAYS * DAY_MS
            && cert_at.is_file()
            && key_at.is_file()
        {
            return Ok((cert_at, key_at));
        }
        let (authority, authority_key) = self.authority()?;
        let authority_pem = self.authority_pem().ok_or_else(|| Error::Other("Demido's authority's certificate is missing.".into()))?;
        let issuer = rcgen::Issuer::new(authority, authority_key);
        let mut params = rcgen::CertificateParams::new(names.clone()).map_err(|e| {
            crate::refused::logged("A name cannot be in a certificate.", &e);
            Error::Invalid(format!("One of these names cannot be in a certificate: {}.", names.join(", ")))
        })?;
        params.subject_alt_names.extend(addresses.iter().map(|a| rcgen::SanType::IpAddress(*a)));
        params.distinguished_name = rcgen::DistinguishedName::new();
        params.distinguished_name.push(rcgen::DnType::CommonName, names.first().cloned().or_else(|| addresses.first().map(ToString::to_string)).unwrap_or_else(|| "Demido Studio".into()));
        params.is_ca = rcgen::IsCa::ExplicitNoCa;
        params.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature, rcgen::KeyUsagePurpose::KeyEncipherment];
        params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
        params.not_before = date!(now - DAY_MS);
        let until = now + CERTIFICATE_DAYS * DAY_MS;
        params.not_after = date!(until);
        let key = rcgen::KeyPair::generate().map_err(|e| Error::Other(e.to_string()))?;
        let cert = params.signed_by(&key, &issuer).map_err(|e| Error::Other(crate::refused::logged("The certificate could not be made.", &e)))?;
        // What says that the two files belong together goes first and comes back last: stopped in between, they are made
        // again instead of used as a pair.
        let _ = std::fs::remove_file(self.path("server.json"));
        crate::files::write_private(&key_at, key.serialize_pem())?;
        crate::files::write(&cert_at, format!("{}{authority_pem}", cert.pem()))?;
        crate::files::write(&self.path("server.json"), serde_json::to_string_pretty(&Made { name: String::new(), names, addresses, made_at: now, until })?)?;
        Ok((cert_at, key_at))
    }
}

/// The resolver and configuration for ACME (F29): a certificate for `names` from the directory (Let's Encrypt, or
/// a development stand-in), kept in Demido's folder and renewed; and the task that keeps it so, which logs what it
/// does.
pub fn acme(home: &Path, names: &[String], contact: &str, events: Arc<crate::events::EventLog>) -> Result<rustls::ServerConfig> {
    use futures_util::StreamExt;
    let names = acme_names(names)?;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let client = acme_client(provider.clone())?;
    let mut config = rustls_acme::AcmeConfig::new_with_client_config(names.clone(), client).cache(rustls_acme::caches::DirCache::new(home.join("tls").join("acme")));
    let contact = contact.trim();
    if !contact.is_empty() {
        config = config.contact_push(format!("mailto:{contact}"));
    }
    config = match acme_directory() {
        Some(at) => config.directory(at),
        None => config.directory_lets_encrypt(true),
    };
    let mut state = config.state();
    let resolver = state.resolver();
    tokio::spawn(async move {
        while let Some(happened) = state.next().await {
            match happened {
                Ok(ok) => {
                    tracing::info!("ACME: {ok:?}");
                    let _ = events.append("server.certificate", None, serde_json::json!({ "by": "acme", "names": names, "what": format!("{ok:?}") }));
                }
                Err(e) => {
                    tracing::warn!("ACME: {e:?}");
                    let _ = events.append("server.certificate_failed", None, serde_json::json!({ "by": "acme", "names": names, "problem": format!("{e:?}") }));
                }
            }
        }
    });
    let mut tls =
        rustls::ServerConfig::builder_with_provider(provider).with_safe_default_protocol_versions().map_err(|e| Error::Other(e.to_string()))?.with_no_client_auth().with_cert_resolver(resolver);
    // The challenge is answered on the listener itself (TLS-ALPN-01).
    tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec(), b"acme-tls/1".to_vec()];
    Ok(tls)
}

/// The names Let's Encrypt can give a certificate for: domains, not addresses by numbers, not `.local` names. At least
/// one, or it is refused.
pub fn acme_names(names: &[String]) -> Result<Vec<String>> {
    let names: Vec<String> = names
        .iter()
        .filter(|n| n.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>().is_err() && n.contains('.') && !n.ends_with(".local") && !n.ends_with(".localhost"))
        .cloned()
        .collect();
    if names.is_empty() {
        return Err(Error::Invalid("A certificate from Let's Encrypt needs a domain among server.names that points at this computer (not an address by numbers, not a .local name).".into()));
    }
    Ok(names)
}

/// A configuration that shows no certificate at all: what checking `server.tls: acme` makes, without asking Let's
/// Encrypt anything (F30).
pub fn nothing_yet() -> Result<rustls::ServerConfig> {
    #[derive(Debug)]
    struct Nothing;
    impl rustls::server::ResolvesServerCert for Nothing {
        fn resolve(&self, _: rustls::server::ClientHello<'_>) -> Option<Arc<rustls::sign::CertifiedKey>> {
            None
        }
    }
    Ok(rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| Error::Other(e.to_string()))?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(Nothing)))
}

/// The directory to ask: Let's Encrypt's, or a development build's stand-in (`DEMIDO_DEV_ACME_DIRECTORY`).
fn acme_directory() -> Option<String> {
    #[cfg(debug_assertions)]
    if let Ok(at) = std::env::var("DEMIDO_DEV_ACME_DIRECTORY") {
        return Some(at);
    }
    None
}

/// How Demido reaches the directory: the system's authorities; a development build may add the stand-in's own
/// (`DEMIDO_DEV_ACME_ROOT`, a PEM file).
fn acme_client(provider: Arc<rustls::crypto::CryptoProvider>) -> Result<Arc<rustls::ClientConfig>> {
    use rustls_platform_verifier::BuilderVerifierExt;
    #[cfg(debug_assertions)]
    if let Ok(root) = std::env::var("DEMIDO_DEV_ACME_ROOT") {
        use rustls::pki_types::CertificateDer;
        use rustls::pki_types::pem::PemObject;
        let mut roots = rustls::RootCertStore::empty();
        for cert in CertificateDer::pem_file_iter(&root).map_err(|e| Error::Other(e.to_string()))? {
            roots.add(cert.map_err(|e| Error::Other(e.to_string()))?).map_err(|e| Error::Other(e.to_string()))?;
        }
        let config =
            rustls::ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().map_err(|e| Error::Other(e.to_string()))?.with_root_certificates(roots).with_no_client_auth();
        return Ok(Arc::new(config));
    }
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|b| b.with_platform_verifier())
        .map_err(|e| Error::Other(e.to_string()))?
        .with_no_client_auth();
    Ok(Arc::new(config))
}

#[cfg(test)]
mod tests;
