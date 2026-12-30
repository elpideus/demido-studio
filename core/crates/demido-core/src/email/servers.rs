//! Where an address's mail is read and sent, found from what stands after its @ (DECISIONS Y34), so that nobody has to
//! know the names of their servers.
//!
//! Asked in this order, the next only when the one before says nothing: the provider's own page for mail programs, in the
//! form Thunderbird made and many keep; Thunderbird's list of providers; the usual names (`imap.`, `mail.`, `smtp.`), which
//! for reading count only with a right certificate. The address itself is told to nobody, only its domain. Nothing is
//! signed in to here, and the person sees what was found before their password goes there.

use std::time::Duration;

use dom_smoothie::dom_query::Selection;
use serde::Serialize;
use utoipa::ToSchema;

use super::{Mail, layout, line};
use crate::{Error, Result};

/// How long all of it may take, for a person who waits; and how long one name is tried.
const ASKED_IN: Duration = Duration::from_secs(6);
const TRIED_IN: Duration = Duration::from_secs(5);
/// Such a page is a few hundred words.
const MOST_READ: usize = 200_000;

/// The servers of a domain's mail, each as `name:port`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, ToSchema)]
pub struct Servers {
    pub imap: Option<String>,
    pub pop3: Option<String>,
    pub smtp: Option<String>,
    /// What is signed in with: `address`, or `name`, what stands before the @.
    pub username: Option<String>,
    /// Where it was found: `provider`, `list` (Thunderbird's), `tried`.
    pub from: Option<String>,
    /// It lets other programs in only through its own sign-in page, which Demido cannot do.
    pub own_sign_in: bool,
}

/// What stands after the @, as a name to ask by; `None` for what is no name on the internet.
fn domain_of(asked: &str) -> Option<String> {
    let name = asked.rsplit('@').next()?.trim().trim_end_matches('.').to_lowercase();
    // A name in other letters is asked for in the form the internet has for it.
    let name = url::Host::parse(&name).ok()?;
    let url::Host::Domain(name) = name else { return None };
    (name.contains('.') && name.len() <= 253 && is_name(&name)).then_some(name)
}

fn is_name(host: &str) -> bool {
    !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')) && !host.starts_with(['.', '-'])
}

/// The first server of a kind that Demido can speak to, over TLS, as `name:port`. The bool: one is there, but only for
/// those who come through its own sign-in page.
fn first(of: &Selection<'_>, tls: u16, start_tls: u16) -> (Option<String>, Option<String>, bool) {
    let mut own = false;
    for node in of.iter() {
        let word = |name: &str| node.select(name).iter().next().map(|s| s.text().trim().to_string()).unwrap_or_default();
        let (host, port, how) = (word("hostname").to_lowercase(), word("port"), word("sockettype").to_uppercase());
        let right = match how.as_str() {
            "SSL" | "TLS" => tls,
            "STARTTLS" => start_tls,
            _ => continue,
        };
        if !is_name(&host) || port != right.to_string() {
            continue;
        }
        let ways: Vec<String> = node.select("authentication").iter().map(|a| a.text().trim().to_lowercase()).collect();
        if !ways.is_empty() && !ways.iter().any(|w| w.starts_with("password") || w == "plain") {
            own = true;
            continue;
        }
        return (Some(format!("{host}:{right}")), Some(word("username")), false);
    }
    (None, None, own)
}

/// Reads such a page. `None` when it names no server Demido can speak to, nor says why.
fn read(page: &str, from: &str) -> Option<Servers> {
    let doc = crate::web::page::taken_apart(page);
    let (imap, name, own_imap) = first(&doc.select("incomingserver[type=imap]"), 993, 143);
    let (pop3, pop_name, _) = first(&doc.select("incomingserver[type=pop3]"), 995, 110);
    let (smtp, _, own_smtp) = first(&doc.select("outgoingserver[type=smtp]"), 465, 587);
    let own_sign_in = imap.is_none() && pop3.is_none() && (own_imap || own_smtp);
    let username = name.or(pop_name).and_then(|n| match n.to_uppercase().as_str() {
        "%EMAILADDRESS%" => Some("address".to_string()),
        "%EMAILLOCALPART%" => Some("name".to_string()),
        _ => None,
    });
    ((imap.is_some() || pop3.is_some()) && smtp.is_some() || own_sign_in).then(|| Servers { imap, pop3, smtp, username, from: Some(from.into()), own_sign_in })
}

async fn page(address: &str) -> Option<String> {
    let url = layout::outside(address).ok()?;
    // Where the password will go is not taken from a page that others on the way could have written.
    let mut res = layout::http().get(url).send().await.ok().filter(|r| r.status().is_success() && (r.url().scheme() == "https" || cfg!(test)))?;
    let mut read = Vec::new();
    while let Some(some) = res.chunk().await.ok()? {
        read.extend_from_slice(&some);
        if read.len() > MOST_READ {
            return None;
        }
    }
    String::from_utf8(read).ok()
}

impl Mail {
    /// The servers of an address, or of a domain. Nothing found is an answer with nothing in it.
    pub async fn servers(&self, asked: &str) -> Result<Servers> {
        let domain = domain_of(asked).ok_or_else(|| Error::Invalid("That is not the end of an email address.".into()))?;
        let own = [format!("https://autoconfig.{domain}/mail/config-v1.1.xml"), format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml")];
        if let Some(found) = said_by(&own, "provider").await {
            return Ok(found);
        }
        if let Some(found) = said_by(&[format!("https://autoconfig.thunderbird.net/v1.1/{domain}")], "list").await {
            return Ok(found);
        }
        Ok(self.tried(&domain).await)
    }

    /// The usual names, all at once; of those that answer, the first of each kind.
    async fn tried(&self, domain: &str) -> Servers {
        let names = |of: &[&str]| of.iter().map(|n| format!("{n}{domain}")).collect::<Vec<_>>();
        let (reads, sends) = (names(&["imap.", "mail.", ""]), names(&["smtp.", "mail.", ""]));
        let (imap, smtps, smtp) = tokio::join!(self.first_there(&reads, 993), self.first_there(&sends, 465), self.first_there(&sends, 587));
        let smtp = smtps.or(smtp);
        // Half of it is no help: the person would think the rest is right too.
        if imap.is_none() || smtp.is_none() { Servers::default() } else { Servers { imap, smtp, from: Some("tried".into()), ..Servers::default() } }
    }

    /// The first of these names that answers. On 587 TLS begins later, so there it is enough that something is there.
    async fn first_there(&self, names: &[String], port: u16) -> Option<String> {
        let all = names.iter().map(|host| async move {
            let there = async {
                let (tcp, _) = self.reach(host, port).await.ok()?;
                if port != 587 {
                    line::upgrade(tcp, host).await.ok()?;
                }
                Some(())
            };
            tokio::time::timeout(TRIED_IN, there).await.ok().flatten().map(|()| format!("{host}:{port}"))
        });
        futures_util::future::join_all(all).await.into_iter().flatten().next()
    }
}

/// What the pages say, all asked at once, the earlier one before the later.
async fn said_by(pages: &[String], from: &str) -> Option<Servers> {
    let all = pages.iter().map(|address| async move { tokio::time::timeout(ASKED_IN, page(address)).await.ok().flatten().and_then(|p| read(&p, from)) });
    futures_util::future::join_all(all).await.into_iter().flatten().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<?xml version="1.0"?>
<clientConfig version="1.1"><emailProvider id="herons.example"><domain>herons.example</domain><displayName>Herons</displayName>
<incomingServer type="pop3"><hostname>pop.herons.example</hostname><port>995</port><socketType>SSL</socketType><authentication>password-cleartext</authentication><username>%EMAILADDRESS%</username></incomingServer>
<incomingServer type="imap"><hostname>plain.herons.example</hostname><port>143</port><socketType>plain</socketType><authentication>password-cleartext</authentication><username>%EMAILADDRESS%</username></incomingServer>
<incomingServer type="imap"><hostname>IMAP.herons.example</hostname><port>993</port><socketType>SSL</socketType><authentication>OAuth2</authentication><authentication>password-cleartext</authentication><username>%EMAILLOCALPART%</username></incomingServer>
<outgoingServer type="smtp"><hostname>smtp.herons.example</hostname><port>587</port><socketType>STARTTLS</socketType><authentication>password-cleartext</authentication><username>%EMAILADDRESS%</username></outgoingServer>
</emailProvider></clientConfig>"#;

    #[test]
    fn a_providers_page_is_read_and_only_servers_over_tls_are_taken() {
        let found = read(PAGE, "provider").unwrap();
        assert_eq!(
            (found.imap.as_deref(), found.pop3.as_deref(), found.smtp.as_deref()),
            (Some("imap.herons.example:993"), Some("pop.herons.example:995"), Some("smtp.herons.example:587")),
            "never the one in the clear"
        );
        assert_eq!((found.username.as_deref(), found.own_sign_in), (Some("name"), false));
        let own = read(&PAGE.replace("password-cleartext", "OAuth2"), "list").unwrap();
        assert!(own.own_sign_in && own.imap.is_none(), "{own:?}");
        assert_eq!(read(&PAGE.replace("<hostname>IMAP.herons.example", "<hostname>evil/../x").replace("pop.herons.example", "a b"), "list"), None, "what is no name is not taken for one");
        assert_eq!(read("<html><body>Not found</body></html>", "provider"), None);
    }

    #[test]
    fn only_the_end_of_the_address_is_asked_by() {
        assert_eq!(domain_of("ada@Herons.Example.").as_deref(), Some("herons.example"));
        assert_eq!(domain_of("größe.example").as_deref(), Some("xn--gre-6ka8i.example"));
        for not in ["", "ada", "ada@localhost", "ada@127.0.0.1", "ada@x.example/path", "ada@[::1]", "a b.example"] {
            assert_eq!(domain_of(not), None, "{not}");
        }
    }

    #[tokio::test]
    async fn the_first_page_that_knows_is_taken() {
        let app = axum::Router::new().route("/there", axum::routing::get(|| async { PAGE })).route("/else", axum::routing::get(|| async { "<html>Welcome</html>" }));
        let at = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let web = format!("http://{}", at.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(at, app).await.unwrap() });
        let found = said_by(&[format!("{web}/none"), format!("{web}/else"), format!("{web}/there")], "provider").await.unwrap();
        assert_eq!((found.imap.as_deref(), found.from.as_deref()), (Some("imap.herons.example:993"), Some("provider")));
        assert_eq!(said_by(&[format!("{web}/none"), format!("{web}/else")], "provider").await, None);
    }
}
