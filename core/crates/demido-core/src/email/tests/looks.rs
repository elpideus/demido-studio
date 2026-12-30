//! A mail's own layout: nothing of it runs or calls home, pictures come only when the person asks, and leaving a list
//! (DECISIONS Y29).

use axum::extract::State;

use super::*;

/// A small web server on this computer: what it was asked for, with the headers of it.
async fn web() -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
    let asked: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x08\0\0\0\x08\x08\x02\0\0\0".to_vec();
    let app = axum::Router::new()
        .fallback(move |State(asked): State<Arc<std::sync::Mutex<Vec<String>>>>, req: axum::extract::Request| async move {
            let (parts, body) = req.into_parts();
            let body = axum::body::to_bytes(body, 1000).await.unwrap_or_default();
            asked.lock().unwrap().push(format!("{} {} {:?} {}", parts.method, parts.uri, parts.headers, String::from_utf8_lossy(&body)));
            if parts.uri.path() == "/page" { axum::response::Html("<script>alert(1)</script>").into_response() } else { ([("content-type", "image/png")], png).into_response() }
        })
        .with_state(asked.clone());
    let at = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", at.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(at, app).await.unwrap() });
    (address, asked)
}

use axum::response::IntoResponse;

fn newsletter(web: &str) -> Vec<u8> {
    format!(
        "From: Shop <news@shop.example>\r\nTo: me@example.org\r\nSubject: Sale\r\nDate: Wed, 25 Nov 2026 10:00:00 +0000\r\nList-Unsubscribe: <{web}/leave?id=7>, <mailto:leave@shop.example>\r\nList-Unsubscribe-Post: List-Unsubscribe=One-Click\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
         <html><head><link rel=stylesheet href=\"{web}/style.css\"><script src=\"{web}/x.js\"></script></head><body onload=\"alert(1)\"><h1>Sale</h1><img src=\"{web}/shoe.png\" width=300><img src=\"{web}/open.gif?who=me\" width=1 height=1>\
         <img src=\"{web}/page\" width=50><div style=\"background:url({web}/back.png)\">Shoes</div><a href=\"{web}/buy\">https://bank.example</a><form action=\"{web}/steal\"><input name=password></form></body></html>\r\n"
    )
    .into_bytes()
}

#[tokio::test]
async fn a_layout_calls_nobody_until_the_person_asks_for_its_pictures() {
    let (address, asked) = web().await;
    let (w, account) = with_inbox(vec![Held { uid: 1, raw: newsletter(&address), ..Held::default() }]).await;
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    let opened = w.mail.open_message(&account.id, "INBOX", 1).await.unwrap();
    assert!(opened.layout && opened.text.contains("Shoes"));
    let shut = w.mail.layout(&account.id, "INBOX", 1, false).await.unwrap();
    assert!(asked.lock().unwrap().is_empty(), "{:?}", asked.lock().unwrap());
    assert!(
        !shut.html.contains(&format!("src=\"{address}")) && !shut.html.contains("script") && !shut.html.contains("onload") && !shut.html.contains("<form") && !shut.html.contains("<input"),
        "{}",
        shut.html
    );
    assert!(!shut.html.contains("url(") && !shut.css.contains("url("), "{}", shut.html);
    assert!(shut.away >= 1 && shut.trackers >= 1 && !shut.loaded, "{shut:?}");

    let open = w.mail.layout(&account.id, "INBOX", 1, true).await.unwrap();
    let got = asked.lock().unwrap().clone();
    assert!(got.iter().any(|a| a.contains("/shoe.png")), "{got:?}");
    assert!(!got.iter().any(|a| a.contains("open.gif") || a.contains("x.js") || a.contains("style.css") || a.contains("/buy")), "no tracker, no script, no style, no link: {got:?}");
    assert!(got.iter().all(|a| !a.to_lowercase().contains("cookie") && !a.to_lowercase().contains("referer")), "{got:?}");
    assert!(open.loaded && open.html.contains("data:image/png;base64,"), "{}", open.html);
    assert!(!open.html.contains("text/html"), "a page given for a picture is not shown");
    // Kept: not fetched again, and there also without being asked for.
    let n = got.len();
    w.mail.layout(&account.id, "INBOX", 1, true).await.unwrap();
    assert!(!asked.lock().unwrap()[n..].iter().any(|a| a.contains("shoe.png")));

    // For the sender, from now on.
    w.mail.treat_person("news@shop.example", Some(true), None).unwrap();
    let always = w.mail.layout(&account.id, "INBOX", 1, false).await.unwrap();
    assert!(always.loaded && always.always);
}

#[tokio::test]
async fn a_list_is_left_at_once_where_it_offers_it() {
    let (address, asked) = web().await;
    let (w, account) = with_inbox(vec![Held { uid: 1, raw: newsletter(&address), ..Held::default() }, held(2, 2)]).await;
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    let opened = w.mail.open_message(&account.id, "INBOX", 1).await.unwrap();
    let how = opened.unsubscribe.unwrap();
    assert_eq!((how.mail.as_deref().map(|m| m.contains("leave@shop.example")), how.at_once), (Some(true), true));
    assert!(asked.lock().unwrap().is_empty(), "opening it leaves nothing");
    assert!(w.mail.leave_list(&account.id, "INBOX", 1).await.unwrap().0);
    let got = asked.lock().unwrap().clone();
    assert!(got.len() == 1 && got[0].starts_with("POST /leave?id=7") && got[0].ends_with("List-Unsubscribe=One-Click"), "{got:?}");
    assert!(w.mail.leave_list(&account.id, "INBOX", 2).await.is_err(), "one that names no list");
}
