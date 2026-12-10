//! The certificate beyond this computer (DECISIONS F28, F29).

use super::*;

/// A TLS client that trusts only the authority given, connecting to a server with this configuration under `name`.
async fn handshake(server: rustls::ServerConfig, authority: &str, name: &str) -> std::result::Result<(), String> {
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, ServerName};
    let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = door.local_addr().unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server));
    tokio::spawn(async move {
        if let Ok((tcp, _)) = door.accept().await {
            let _ = acceptor.accept(tcp).await;
        }
    });
    let mut roots = rustls::RootCertStore::empty();
    roots.add(CertificateDer::from_pem_slice(authority.as_bytes()).unwrap()).unwrap();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let client = rustls::ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().unwrap().with_root_certificates(roots).with_no_client_auth();
    let tcp = tokio::net::TcpStream::connect(at).await.unwrap();
    tokio_rustls::TlsConnector::from(Arc::new(client)).connect(ServerName::try_from(name.to_string()).unwrap(), tcp).await.map(|_| ()).map_err(|e| e.to_string())
}

#[tokio::test]
async fn demidos_own_authority_signs_a_certificate_a_device_trusts_by_name_and_by_address() {
    let home = crate::testing::TempDir::new("demido-lan-authority");
    let lan = Lan::new(&home);
    assert!(lan.authority_pem().is_none(), "made only when needed");
    let addresses: Vec<IpAddr> = vec!["127.0.0.1".parse().unwrap(), "192.168.1.20".parse().unwrap()];
    let (cert, key) = lan.certificate(&["Demido.Local".into(), "demido.example.org".into()], &addresses).unwrap();
    let authority = lan.authority_pem().unwrap();
    let print = lan.authority_fingerprint().unwrap();
    assert_eq!(print.len(), 95);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for private in ["authority-key.pem", "server-key.pem"] {
            assert_eq!(std::fs::metadata(home.join("tls").join(private)).unwrap().permissions().mode() & 0o077, 0, "{private} is the person's alone");
        }
    }
    // Trusted by its names and its addresses, by a client that trusts the authority; not under another name.
    let config = || crate::listening::tls_config(&cert, &key).unwrap();
    handshake(config(), &authority, "demido.local").await.unwrap();
    handshake(config(), &authority, "192.168.1.20").await.unwrap();
    // A name on the internet is left out of it: the authority signs for local ones only.
    let refused = handshake(config(), &authority, "demido.example.org").await.unwrap_err();
    assert!(refused.to_lowercase().contains("not valid for name"), "{refused}");
    // Asked again for the same: the same certificate. For other names: made again, by the same authority.
    let made = std::fs::read_to_string(home.join("tls/server.json")).unwrap();
    lan.certificate(&["demido.local".into(), "demido.example.org".into()], &addresses).unwrap();
    assert_eq!(std::fs::read_to_string(home.join("tls/server.json")).unwrap(), made);
    let (cert, key) = lan.certificate(&["kitchen.local".into()], &addresses).unwrap();
    assert_ne!(std::fs::read_to_string(home.join("tls/server.json")).unwrap(), made);
    assert_eq!(lan.authority_fingerprint().unwrap(), print, "the authority stays");
    handshake(crate::listening::tls_config(&cert, &key).unwrap(), &authority, "kitchen.local").await.unwrap();
    // A new Lan over the same folder signs with the same authority.
    let (cert, key) = Lan::new(&home).certificate(&["hall.local".into()], &[]).unwrap();
    handshake(crate::listening::tls_config(&cert, &key).unwrap(), &authority, "hall.local").await.unwrap();
}

/// Whoever has the authority's key cannot make a certificate a device that trusts it accepts for a name on the
/// internet: the authority's own certificate permits local names and addresses only (F28).
#[tokio::test]
async fn a_device_that_trusts_demidos_authority_trusts_it_for_nothing_on_the_internet() {
    let home = crate::testing::TempDir::new("demido-lan-constraints");
    let lan = Lan::new(&home);
    assert!(lan.certificate(&["demido.example.org".into()], &["8.8.8.8".parse().unwrap()]).is_err(), "nothing local to make it for");
    let (params, key) = lan.authority().unwrap();
    let authority = lan.authority_pem().unwrap();
    let issuer = rcgen::Issuer::new(params, key);
    let mint = |names: Vec<String>, addresses: Vec<IpAddr>| {
        let mut p = rcgen::CertificateParams::new(names).unwrap();
        p.subject_alt_names.extend(addresses.into_iter().map(rcgen::SanType::IpAddress));
        p.is_ca = rcgen::IsCa::ExplicitNoCa;
        let k = rcgen::KeyPair::generate().unwrap();
        let c = p.signed_by(&k, &issuer).unwrap();
        let dir = home.join(format!("minted-{}", rand_suffix()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("c.pem"), format!("{}{authority}", c.pem())).unwrap();
        std::fs::write(dir.join("k.pem"), k.serialize_pem()).unwrap();
        crate::listening::tls_config(&dir.join("c.pem"), &dir.join("k.pem")).unwrap()
    };
    handshake(mint(vec!["nas.lan".into()], vec![]), &authority, "nas.lan").await.unwrap();
    let refused = handshake(mint(vec!["bank.example.org".into()], vec![]), &authority, "bank.example.org").await.unwrap_err();
    assert!(refused.to_lowercase().contains("constraint"), "{refused}");
    let refused = handshake(mint(vec![], vec!["8.8.8.8".parse().unwrap()]), &authority, "8.8.8.8").await.unwrap_err();
    assert!(refused.to_lowercase().contains("constraint"), "{refused}");
    // The names a server with it answers to: the local ones first, the others after.
    let names = Lan::names("demido.example.org, nas.lan");
    assert!(names.starts_with("nas.lan,") && names.ends_with(",demido.example.org"), "{names}");
}

fn rand_suffix() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
}

#[test]
fn acme_needs_a_domain_that_points_here() {
    let home = crate::testing::TempDir::new("demido-acme-names");
    let events = Arc::new(crate::events::EventLog::new(Arc::new(crate::db::Db::memory().unwrap())));
    let said = acme(&home, &["192.168.1.20".into(), "demido.local".into(), "demido.localhost".into()], "", events).unwrap_err().to_string();
    assert!(said.contains("needs a domain"), "{said}");
}
