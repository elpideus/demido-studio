//! A Demido elsewhere, paired with this device (DECISIONS F26): what the command line keeps of each, and the HTTPS it
//! reaches them over.
//!
//! Each is kept by the name the person gave it, in `remotes.json` in Demido's folder, which only they can read: its
//! address, the token it gave this device when they paired it with a code made there, and, for a server whose
//! certificate no authority this system trusts signed (its own, or one from a LAN authority), the fingerprint of the
//! certificate the person said to trust. That certificate, and no other, is then taken for that server.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tokio_rustls::rustls;
pub use url::Url;

use crate::{Error, Result};

/// A paired Demido elsewhere.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Remote {
    /// Its address: `https://demido.example.org:7443`.
    pub address: String,
    /// The token it gave this device (`dmd_…`).
    pub token: String,
    /// The SHA-256 of the certificate the person said to trust, when no authority this system trusts signed it.
    #[serde(default)]
    pub pinned: Option<String>,
    pub paired_at: i64,
}

fn file(home: &Path) -> PathBuf {
    home.join("remotes.json")
}

pub fn all(home: &Path) -> BTreeMap<String, Remote> {
    std::fs::read_to_string(file(home)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn keep(home: &Path, remotes: &BTreeMap<String, Remote>) -> Result<()> {
    crate::auth::write_private(&file(home), &serde_json::to_string_pretty(remotes)?)
}

/// An address as given, made whole: `demido.example.org:7443` is `https://demido.example.org:7443`. Only HTTPS: a
/// server beyond its own computer answers nothing else (F14, F15).
pub fn address_of(written: &str) -> Result<url::Url> {
    let written = written.trim().trim_end_matches('/');
    let url = url::Url::parse(&if written.contains("://") { written.to_string() } else { format!("https://{written}") }).map_err(|_| Error::Invalid(format!("\"{written}\" is not an address.")))?;
    if url.scheme() != "https" || url.host_str().is_none() {
        return Err(Error::Invalid("A Demido elsewhere is reached over HTTPS only: https://name:port.".into()));
    }
    Ok(url)
}

/// The SHA-256 of a certificate, as people compare it: pairs of hex digits.
pub fn fingerprint(cert: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(cert).iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// Takes the system's authorities, or one certificate the person trusts; and notes the certificate it was shown, so
/// that it can be shown to the person when it is not trusted.
#[derive(Debug)]
struct Checked {
    system: Arc<rustls_platform_verifier::Verifier>,
    pinned: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
}

impl rustls::client::danger::ServerCertVerifier for Checked {
    fn verify_server_cert(
        &self,
        end_entity: &rustls::pki_types::CertificateDer<'_>,
        intermediates: &[rustls::pki_types::CertificateDer<'_>],
        server_name: &rustls::pki_types::ServerName<'_>,
        ocsp: &[u8],
        now: rustls::pki_types::UnixTime,
    ) -> std::result::Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        let print = fingerprint(end_entity);
        *self.seen.lock().unwrap_or_else(|e| e.into_inner()) = Some(print.clone());
        if self.pinned.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(&print)) {
            return Ok(rustls::client::danger::ServerCertVerified::assertion());
        }
        self.system.verify_server_cert(end_entity, intermediates, server_name, ocsp, now)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        self.system.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        self.system.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.system.supported_verify_schemes()
    }
}

/// Something read and written: a TLS connection.
pub trait Connection: Read + Write + Send {}
impl<T: Read + Write + Send> Connection for T {}

/// Why a connection was not made: the certificate is not trusted (and which it was), or something else.
#[derive(Debug)]
pub enum Refused {
    /// No authority this system trusts signed it, and it is not the one pinned: its fingerprint.
    Untrusted(String),
    Other(String),
}

/// This device's name, as a server it pairs with lists it: the computer's own name.
pub fn this_device() -> String {
    sysinfo::System::host_name().ok().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "A device".into())
}

/// A TLS connection to a server elsewhere, its certificate checked; with nothing sent yet. `patience`: how long an
/// answer may take.
pub fn connect(url: &url::Url, pinned: Option<&str>, patience: std::time::Duration) -> std::result::Result<Box<dyn Connection>, Refused> {
    let host = url.host_str().unwrap_or_default().trim_start_matches('[').trim_end_matches(']').to_string();
    let port = url.port_or_known_default().unwrap_or(443);
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let system = Arc::new(rustls_platform_verifier::Verifier::new(provider.clone()).map_err(|e| Refused::Other(format!("TLS could not be set up ({e})")))?);
    let seen = Arc::new(Mutex::new(None));
    let checked = Arc::new(Checked { system, pinned: pinned.map(str::to_string), seen: seen.clone() });
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| Refused::Other(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(checked)
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(host.clone()).map_err(|_| Refused::Other(format!("\"{host}\" is not a server's name")))?;
    let tcp = std::net::TcpStream::connect((host.as_str(), port)).map_err(|e| Refused::Other(format!("{host}:{port} could not be reached ({e})")))?;
    tcp.set_read_timeout(Some(patience)).ok();
    let mut tls = rustls::StreamOwned::new(rustls::ClientConnection::new(Arc::new(config), name).map_err(|e| Refused::Other(e.to_string()))?, tcp);
    // The handshake now, so that a certificate refused is known before anything is sent.
    while tls.conn.is_handshaking() {
        if let Err(e) = tls.conn.complete_io(&mut tls.sock) {
            let shown = seen.lock().unwrap_or_else(|e| e.into_inner()).clone();
            return Err(match (shown, e.get_ref().and_then(|e| e.downcast_ref::<rustls::Error>())) {
                (Some(print), Some(rustls::Error::InvalidCertificate(_))) => Refused::Untrusted(print),
                _ => Refused::Other(format!("{host}:{port} could not be reached over TLS ({e})")),
            });
        }
    }
    Ok(Box::new(tls))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_elsewhere_is_https_and_kept_privately() {
        assert_eq!(address_of("demido.example.org:7443").unwrap().as_str(), "https://demido.example.org:7443/");
        assert!(address_of("http://demido.example.org:7443").is_err());
        let home = crate::testing::TempDir::new("demido-remotes");
        let mut kept = BTreeMap::new();
        kept.insert("home".to_string(), Remote { address: "https://demido.example.org:7443".into(), token: "dmd_x".into(), pinned: None, paired_at: 1 });
        keep(&home, &kept).unwrap();
        assert_eq!(all(&home)["home"].token, "dmd_x");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(home.join("remotes.json")).unwrap().permissions().mode() & 0o077, 0, "only the person reads it");
        }
    }
}
