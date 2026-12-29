//! Carries a browser's connection to a server a model started (DECISIONS T32, T34).
//!
//! The head of every request is read on its way in. It must name this server by its own name: a request for
//! `127.0.0.1` or for any other name is not for it, and goes nowhere. And Demido's own sign-in cookies are taken out of
//! it: a browser keeps no cookie of Demido's for a server's name, and this holds even where one does. Everything else,
//! and all the server answers, goes through as it is, so a page's own connections back (a development server's live
//! reload) work.

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

/// The most a request's head may be, and one line of what follows it in pieces.
const MOST_OF_A_HEAD: usize = 64 * 1024;

/// What follows a request's head.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Body {
    /// This many bytes; none for most requests.
    Bytes(u64),
    /// Pieces, each after its length.
    Pieces,
}

/// A request's head, as it is sent on.
#[derive(Debug, PartialEq)]
struct Head {
    sent_on: Vec<u8>,
    body: Body,
    /// It asks to go on in another protocol: a WebSocket.
    changes_protocol: bool,
}

/// Why a request is not sent on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum No {
    /// It names another host than this server.
    AnotherName,
    /// It is not a request as browsers send them.
    NotARequest,
}

/// Reads a request's head, with its empty last line. `name`: the server's own name, with its port.
fn read(head: &[u8], name: &str) -> Result<Head, No> {
    let lines = head.strip_suffix(b"\r\n\r\n").ok_or(No::NotARequest)?;
    let mut lines = lines.split(|b| *b == b'\n').map(|l| l.strip_suffix(b"\r").unwrap_or(l)).peekable();
    let first = lines.next().ok_or(No::NotARequest)?;
    let words: Vec<&[u8]> = first.split(|b| *b == b' ').collect();
    // A path of its own, never a whole address: that would name a host a second time.
    if words.len() != 3 || !(words[1].starts_with(b"/") || words[1] == b"*") || !words[2].starts_with(b"HTTP/1.") {
        return Err(No::NotARequest);
    }
    let mut sent_on = [first, b"\r\n"].concat();
    let (mut host, mut length, mut pieces, mut upgrade, mut upgrades) = (None, None, false, false, false);
    for line in lines {
        let at = line.iter().position(|b| *b == b':').ok_or(No::NotARequest)?;
        let (key, value) = (&line[..at], line[at + 1..].trim_ascii());
        // A name with a space in it, or before it (a line that goes on from the last one), is read by some servers as
        // another header than the one that was checked.
        if key.is_empty() || !key.iter().all(|b| b.is_ascii_graphic()) || line.contains(&b'\r') || line.contains(&0) {
            return Err(No::NotARequest);
        }
        let has = |word: &str| value.split(|b| *b == b',').any(|v| v.trim_ascii().eq_ignore_ascii_case(word.as_bytes()));
        match key.to_ascii_lowercase().as_slice() {
            b"host" if host.is_some() => return Err(No::NotARequest),
            b"host" => host = Some(value.eq_ignore_ascii_case(name.as_bytes())),
            b"content-length" => {
                let bytes = std::str::from_utf8(value).ok().filter(|v| v.bytes().all(|b| b.is_ascii_digit())).and_then(|v| v.parse::<u64>().ok());
                if length.replace(bytes.ok_or(No::NotARequest)?).is_some() {
                    return Err(No::NotARequest);
                }
            }
            b"transfer-encoding" if pieces || !value.eq_ignore_ascii_case(b"chunked") => return Err(No::NotARequest),
            b"transfer-encoding" => pieces = true,
            b"connection" => upgrade |= has("upgrade"),
            b"upgrade" => upgrades = true,
            b"cookie" => {
                let kept: Vec<&[u8]> = value.split(|b| *b == b';').map(<[u8]>::trim_ascii).filter(|c| !demidos(c)).collect();
                if !kept.is_empty() {
                    sent_on.extend_from_slice(&[key, b": ", &kept.join(&b"; "[..]), b"\r\n"].concat());
                }
                continue;
            }
            _ => {}
        }
        sent_on.extend_from_slice(line);
        sent_on.extend_from_slice(b"\r\n");
    }
    if host != Some(true) {
        return Err(No::AnotherName);
    }
    if pieces && length.is_some() {
        return Err(No::NotARequest);
    }
    sent_on.extend_from_slice(b"\r\n");
    Ok(Head { sent_on, body: if pieces { Body::Pieces } else { Body::Bytes(length.unwrap_or(0)) }, changes_protocol: upgrade && upgrades })
}

/// Whether a cookie is one of Demido's own (`crate::auth::COOKIE`), whatever port it is named after.
fn demidos(cookie: &[u8]) -> bool {
    let name = crate::auth::COOKIE.as_bytes();
    cookie.len() >= name.len() && cookie[..name.len()].eq_ignore_ascii_case(name)
}

/// One line with its end. `None` when the other side has nothing more to say, or says too much at once.
async fn line<R: AsyncBufRead + Unpin>(from: &mut R) -> Option<Vec<u8>> {
    let mut line = Vec::new();
    from.take(MOST_OF_A_HEAD as u64).read_until(b'\n', &mut line).await.ok()?;
    line.ends_with(b"\n").then_some(line)
}

/// The next request's head. `Ok(None)`: the browser has no more to ask.
async fn next<R: AsyncBufRead + Unpin>(from: &mut R, name: &str) -> Result<Option<Head>, No> {
    let mut head = Vec::new();
    loop {
        match line(from).await {
            None if head.is_empty() => return Ok(None),
            None => return Err(No::NotARequest),
            Some(l) if head.is_empty() && l == b"\r\n" => continue,
            Some(l) => head.extend_from_slice(&l),
        }
        if head.len() > MOST_OF_A_HEAD {
            return Err(No::NotARequest);
        }
        if head.ends_with(b"\r\n\r\n") {
            return read(&head, name).map(Some);
        }
    }
}

/// Sends exactly this many bytes on. Whether they all came.
async fn bytes<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(from: &mut R, to: &mut W, n: u64) -> bool {
    matches!(tokio::io::copy_buf(&mut from.take(n), to).await, Ok(sent) if sent == n)
}

/// Sends on what follows a head. Whether all of it came.
async fn body<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(from: &mut R, to: &mut W, body: Body) -> bool {
    if let Body::Bytes(n) = body {
        return bytes(from, to, n).await;
    }
    loop {
        let Some(size) = line(from).await else { return false };
        let digits: Vec<u8> = size.iter().copied().take_while(u8::is_ascii_hexdigit).collect();
        let Some(n) = std::str::from_utf8(&digits).ok().and_then(|d| u64::from_str_radix(d, 16).ok()).filter(|n| *n < u64::MAX - 2) else { return false };
        if to.write_all(&size).await.is_err() {
            return false;
        }
        if n > 0 {
            // The piece, and the end of its line.
            if !bytes(from, to, n + 2).await {
                return false;
            }
            continue;
        }
        // After the last piece: lines until an empty one.
        loop {
            let Some(l) = line(from).await else { return false };
            if to.write_all(&l).await.is_err() {
                return false;
            }
            if l == b"\r\n" {
                return true;
            }
        }
    }
}

/// Carries one connection until it ends. `used` is called for each request.
pub(super) async fn carry<C, S>(browser: C, server: S, name: &str, used: impl Fn())
where
    C: AsyncRead + AsyncWrite + Send,
    S: AsyncRead + AsyncWrite + Send,
{
    let (asks, mut gets) = tokio::io::split(browser);
    let (mut answers, mut to_server) = tokio::io::split(server);
    let mut asks = BufReader::new(asks);
    let first = match next(&mut asks, name).await {
        Ok(Some(head)) => head,
        Ok(None) => return,
        Err(no) => {
            let (status, said) = match no {
                No::AnotherName => ("421 Misdirected Request", "This is not the server's address. Open it from Demido.\n"),
                No::NotARequest => ("400 Bad Request", "Only a web page's requests reach this server.\n"),
            };
            let _ = gets.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{said}", said.len()).as_bytes()).await;
            let _ = gets.shutdown().await;
            return;
        }
    };
    used();
    if first.changes_protocol {
        if to_server.write_all(&first.sent_on).await.is_err() || !body(&mut asks, &mut to_server, first.body).await {
            return;
        }
        // Only once the server agreed is what the browser sends no longer requests.
        let mut agreed = Vec::new();
        let mut piece = [0u8; 1024];
        while agreed.len() < 12 {
            match answers.read(&mut piece).await {
                Ok(n) if n > 0 => agreed.extend_from_slice(&piece[..n]),
                _ => break,
            }
        }
        if gets.write_all(&agreed).await.is_err() {
            return;
        }
        if !(agreed.starts_with(b"HTTP/1.") && agreed.get(8..12) == Some(b" 101")) {
            let _ = tokio::io::copy(&mut answers, &mut gets).await;
            return;
        }
        tokio::join!(
            async {
                let _ = tokio::io::copy_buf(&mut asks, &mut to_server).await;
                let _ = to_server.shutdown().await;
            },
            async {
                let _ = tokio::io::copy(&mut answers, &mut gets).await;
                let _ = gets.shutdown().await;
            }
        );
        return;
    }
    // What the server answers goes back as it comes, while the requests are read one after the other.
    let back = async {
        let _ = tokio::io::copy(&mut answers, &mut gets).await;
        let _ = gets.shutdown().await;
    };
    let there = async {
        let mut head = first;
        loop {
            // A connection that already carried a page's requests is not made a WebSocket: browsers open a new one.
            if to_server.write_all(&head.sent_on).await.is_err() || !body(&mut asks, &mut to_server, head.body).await {
                return false;
            }
            head = match next(&mut asks, name).await {
                Ok(Some(next)) if !next.changes_protocol => next,
                Ok(None) => return to_server.shutdown().await.is_ok(),
                _ => return false,
            };
            used();
        }
    };
    tokio::pin!(back);
    tokio::select! {
        _ = &mut back => {}
        // The browser asks nothing more, and still waits for the last answer.
        more = there => if more { back.await },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "s1-ab12cd34.localhost:41234";

    fn sent_on(head: &str) -> Result<String, No> {
        read(head.as_bytes(), NAME).map(|h| String::from_utf8(h.sent_on).unwrap())
    }

    #[test]
    fn a_request_goes_on_without_demidos_cookies_and_only_under_the_servers_own_name() {
        let with = |cookies: &str| format!("GET /a?b=1 HTTP/1.1\r\nHost: {NAME}\r\n{cookies}Accept: */*\r\n\r\n");
        assert_eq!(sent_on(&with("Cookie: demido_session_7341=secret; theme=dark; demido_session=secret; a=b=c\r\n")).unwrap(), with("Cookie: theme=dark; a=b=c\r\n"));
        assert_eq!(sent_on(&with("cookie: DEMIDO_SESSION_7341=secret\r\n")).unwrap(), with(""), "with nothing left, no cookie at all");
        assert_eq!(sent_on(&with("Cookie: session=theirs\r\n")).unwrap(), with("Cookie: session=theirs\r\n"));
        for host in ["127.0.0.1:41234", "localhost:41234", "s1-ab12cd34.localhost", "s1-ab12cd34.localhost:41235", "s2-ab12cd34.localhost:41234", "evil.example"] {
            assert_eq!(sent_on(&format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n")), Err(No::AnotherName), "{host}");
        }
        assert_eq!(sent_on("GET / HTTP/1.0\r\n\r\n"), Err(No::AnotherName));
    }

    #[test]
    fn what_two_programs_could_read_differently_is_not_sent_on() {
        for (why, head) in [
            ("a whole address", format!("GET http://evil.example/ HTTP/1.1\r\nHost: {NAME}\r\n\r\n")),
            ("two hosts", format!("GET / HTTP/1.1\r\nHost: {NAME}\r\nHost: evil.example\r\n\r\n")),
            ("a space before the colon", format!("GET / HTTP/1.1\r\nHost: {NAME}\r\nCookie : demido_session=x\r\n\r\n")),
            ("a line that goes on", format!("GET / HTTP/1.1\r\nHost: {NAME}\r\nX: a\r\n Cookie: demido_session=x\r\n\r\n")),
            ("a bare end of line inside", format!("GET / HTTP/1.1\r\nHost: {NAME}\r\nX: a\rCookie: demido_session=x\r\n\r\n")),
            ("two lengths", format!("POST / HTTP/1.1\r\nHost: {NAME}\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n")),
            ("a length and pieces", format!("POST / HTTP/1.1\r\nHost: {NAME}\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n")),
            ("not a web request", "\u{16}\u{3}\u{1}\r\n\r\n".to_string()),
        ] {
            assert_eq!(sent_on(&head), Err(No::NotARequest), "{why}");
        }
    }

    /// Asks a stand-in server through `carry`: what the server was sent, and what came back.
    async fn through(asked: &str, answered: &'static str) -> (String, String) {
        let ((mut browser, near), (far, mut server)) = (tokio::io::duplex(1 << 16), tokio::io::duplex(1 << 16));
        let carried = tokio::spawn(async move { carry(near, far, NAME, || {}).await });
        browser.write_all(asked.as_bytes()).await.unwrap();
        let mut got = vec![0u8; 1 << 16];
        let mut heard = String::new();
        // All that arrives within a moment, then the answer.
        while let Ok(Ok(n)) = tokio::time::timeout(std::time::Duration::from_millis(200), server.read(&mut got)).await {
            if n == 0 {
                break;
            }
            heard.push_str(&String::from_utf8_lossy(&got[..n]));
        }
        let _ = server.write_all(answered.as_bytes()).await;
        drop(server);
        let mut back = String::new();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), browser.read_to_string(&mut back)).await;
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), carried).await.expect("it ends when the server is gone");
        (heard, back)
    }

    #[tokio::test]
    async fn every_request_of_a_connection_is_looked_at_and_what_follows_it_goes_on_whole() {
        let asked = format!(
            "POST /one HTTP/1.1\r\nHost: {NAME}\r\nContent-Length: 27\r\n\r\nCookie: demido_session=mine\r\nPOST /two HTTP/1.1\r\nHost: {NAME}\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nab\r\n\r\n0\r\n\r\nGET /three HTTP/1.1\r\nHost: {NAME}\r\nCookie: demido_session_7341=secret; a=1\r\n\r\n"
        );
        let (heard, back) = through(&asked, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi").await;
        // The one between two requests, an empty line, is not sent on.
        assert!(heard.contains("Cookie: demido_session=minePOST /two") && heard.contains("4\r\nab\r\n\r\n0\r\n\r\nGET /three"), "{heard}");
        assert!(heard.ends_with("Cookie: a=1\r\n\r\n") && !heard.contains("secret"), "{heard}");
        assert_eq!(back, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi");
        // A later request under another name ends the connection, and is not heard.
        let (heard, _) = through(&format!("GET /one HTTP/1.1\r\nHost: {NAME}\r\n\r\nGET /two HTTP/1.1\r\nHost: evil.example\r\n\r\n"), "").await;
        assert!(heard.contains("/one") && !heard.contains("/two"), "{heard}");
        // The first one under another name is told so, and the server hears nothing.
        let (heard, back) = through("GET / HTTP/1.1\r\nHost: 127.0.0.1:41234\r\nCookie: demido_session_7341=secret\r\n\r\n", "").await;
        assert!(heard.is_empty() && back.starts_with("HTTP/1.1 421 "), "{heard} {back}");
    }

    #[tokio::test]
    async fn a_websocket_goes_both_ways_once_the_server_agreed() {
        let ((mut browser, near), (far, mut server)) = (tokio::io::duplex(1 << 16), tokio::io::duplex(1 << 16));
        tokio::spawn(async move { carry(near, far, NAME, || {}).await });
        browser.write_all(format!("GET /live HTTP/1.1\r\nHost: {NAME}\r\nConnection: keep-alive, Upgrade\r\nUpgrade: websocket\r\n\r\n").as_bytes()).await.unwrap();
        let mut got = [0u8; 1024];
        let n = server.read(&mut got).await.unwrap();
        assert!(got[..n].starts_with(b"GET /live HTTP/1.1\r\n"));
        server.write_all(b"HTTP/1.1 101 Switching Protocols\r\n\r\n\x81\x02hi").await.unwrap();
        let mut back = Vec::new();
        while !back.ends_with(b"hi") {
            let n = browser.read(&mut got).await.unwrap();
            back.extend_from_slice(&got[..n]);
        }
        browser.write_all(b"\x81\x82\x00\x00\x00\x00\r\n").await.unwrap();
        let n = server.read(&mut got).await.unwrap();
        assert_eq!(&got[..n], b"\x81\x82\x00\x00\x00\x00\r\n", "bytes that are no request go through as they are");
    }
}
