//! A server a model starts (brief 4.26, DECISIONS T32 to T35), for real: in the sandbox, with `demido server-bridge`
//! as its first program, reached from outside at the address Demido gives it. Linux with bubblewrap only; elsewhere,
//! or where bubblewrap cannot make its walls, the test says so and passes.

#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::sync::Arc;

use demido_core::sandbox::Sandbox;
use demido_core::servers::Servers;

/// A server's name with its port, and the port.
fn named(address: &str) -> (&str, u16) {
    let at = address.trim_start_matches("http://").trim_end_matches('/');
    (at, at.rsplit(':').next().unwrap().parse().unwrap())
}

/// Asks at an address, under a name, with what a browser would send besides.
fn get(address: &str, name: &str, path: &str, with: &str) -> String {
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", named(address).1)).expect("its address answers");
    stream.set_read_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
    write!(stream, "GET {path} HTTP/1.0\r\nHost: {name}\r\n{with}\r\n").unwrap();
    let mut got = String::new();
    let _ = stream.read_to_string(&mut got);
    got
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_in_the_sandbox_is_reached_at_its_address_and_reaches_nothing() {
    let sandbox = Sandbox::find();
    if sandbox.kind != "bubblewrap" {
        eprintln!("No sandbox here ({:?}): skipped.", sandbox.why_not);
        return;
    }
    let home = std::env::temp_dir().join(format!("demido-servers-{}", std::process::id()));
    let folder = home.join("site");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("index.html"), "<h1>Made by a model</h1>").unwrap();
    let events = Arc::new(demido_core::events::EventLog::new(Arc::new(demido_core::db::Db::memory().unwrap())));
    let servers = Servers::new(&home, Some(env!("CARGO_BIN_EXE_demido").into()), events);
    assert!(servers.why_not(&sandbox).is_none());

    // A server that tries the network and this computer first: neither is there inside.
    let script = r#"python3 -c "
import socket
for host, port in [('1.1.1.1', 80), ('127.0.0.1', 22)]:
    try:
        socket.create_connection((host, port), 2); print('reached', host)
    except OSError as e:
        print('not reached', host, type(e).__name__)
" ; exec python3 -m http.server 8123 --bind 127.0.0.1"#;
    let started = servers.start("s1", &folder, script, &sandbox).await.expect("it starts");
    let told = demido_core::servers::told(&started);
    assert_eq!(started.shown.ports.len(), 1, "{told}");
    assert_eq!(started.shown.ports[0].inside, 8123, "{told}");
    let address = started.shown.ports[0].address.clone();
    assert!(told.contains(&address) && told.contains("open_page"), "{told}");

    // Under its own name only, and without the cookie the person is signed in to Demido with.
    let (name, port) = named(&address);
    assert!(name.starts_with("s1-") && name.ends_with(&format!(".localhost:{port}")), "{address}");
    let page = get(&address, name, "/", "");
    assert!(page.starts_with("HTTP/1.0 200") && page.contains("Made by a model"), "{page:?} {:?}", servers.output("s1", None).map(|o| o.1));
    assert_eq!(servers.open().session_of(name.split(':').next().unwrap(), port).as_deref(), Some("s1"));
    let refused = get(&address, &format!("127.0.0.1:{port}"), "/?asked-as-this-computer", "Cookie: demido_session_7341=secret\r\n");
    assert!(refused.starts_with("HTTP/1.1 421") && !refused.contains("Made by a model"), "{refused}");

    // The same command again is the same server.
    let again = servers.start("s1", &folder, script, &sandbox).await.unwrap();
    assert!(again.again && again.shown.n == 1);

    let (_, output) = servers.output("s1", None).unwrap();
    assert!(output.contains("not reached 1.1.1.1") && output.contains("not reached 127.0.0.1"), "inside, no network and no service of this computer: {output}");
    assert!(output.contains("GET / HTTP") && !output.contains("asked-as-this-computer"), "only the request under its own name is in its log: {output}");

    // What a page of it is given of the browser's cookies.
    std::fs::write(folder.join("echo.py"), "import http.server\nclass H(http.server.BaseHTTPRequestHandler):\n    def do_GET(self):\n        self.send_response(200); self.end_headers(); self.wfile.write(str(self.headers.get('Cookie')).encode())\nhttp.server.HTTPServer(('127.0.0.1', 8124), H).serve_forever()\n").unwrap();
    let echo = servers.start("s1", &folder, "exec python3 echo.py", &sandbox).await.unwrap();
    let echo = echo.shown.ports.first().unwrap_or_else(|| panic!("{}", echo.output)).address.clone();
    let got = get(&echo, named(&echo).0, "/", "Cookie: demido_session_7341=secret; theme=dark\r\n");
    assert!(got.ends_with("\r\n\r\ntheme=dark"), "{got}");
    assert!(servers.stop("s1", Some(2), "The test stopped it."));

    // Stopped: its address goes, and nothing answers there.
    assert!(servers.stop("s1", Some(1), "The test stopped it."));
    for _ in 0..50 {
        if servers.of("s1")[0].ended.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let shown = &servers.of("s1")[0];
    assert_eq!(shown.ended.as_deref(), Some("The test stopped it."));
    assert!(shown.ports.is_empty());
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());

    // A program that ends at once is said to have ended, with what it printed.
    let ended = servers.start("s1", &folder, "echo no server here; exit 3", &sandbox).await.unwrap();
    let told = demido_core::servers::told(&ended);
    assert!(told.contains("exit code 3") && told.contains("no server here"), "{told}");
    let _ = std::fs::remove_dir_all(&home);
}
