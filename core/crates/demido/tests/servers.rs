//! A server a model starts (brief 4.26, DECISIONS T32 to T35), for real: in the sandbox, with `demido server-bridge`
//! as its first program, reached from outside at the address Demido gives it. Linux with bubblewrap only; elsewhere,
//! or where bubblewrap cannot make its walls, the test says so and passes.

#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::sync::Arc;

use demido_core::sandbox::Sandbox;
use demido_core::servers::Servers;

fn get(address: &str, path: &str) -> String {
    let at = address.trim_start_matches("http://").trim_end_matches('/');
    let mut stream = std::net::TcpStream::connect(at).expect("its address answers");
    stream.set_read_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
    write!(stream, "GET {path} HTTP/1.0\r\nHost: {at}\r\n\r\n").unwrap();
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

    let page = get(&address, "/");
    assert!(page.starts_with("HTTP/1.0 200") && page.contains("Made by a model"), "{page:?} {:?}", servers.output("s1", None).map(|o| o.1));
    assert!(servers.open().contains("127.0.0.1", address.trim_end_matches('/').rsplit(':').next().unwrap().parse().unwrap()));

    // The same command again is the same server.
    let again = servers.start("s1", &folder, script, &sandbox).await.unwrap();
    assert!(again.again && again.shown.n == 1);

    let (_, output) = servers.output("s1", None).unwrap();
    assert!(output.contains("not reached 1.1.1.1") && output.contains("not reached 127.0.0.1"), "inside, no network and no service of this computer: {output}");
    assert!(output.contains("GET / HTTP"), "the request is in its log: {output}");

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
    assert!(std::net::TcpStream::connect(address.trim_start_matches("http://").trim_end_matches('/')).is_err());

    // A program that ends at once is said to have ended, with what it printed.
    let ended = servers.start("s1", &folder, "echo no server here; exit 3", &sandbox).await.unwrap();
    let told = demido_core::servers::told(&ended);
    assert!(told.contains("exit code 3") && told.contains("no server here"), "{told}");
    let _ = std::fs::remove_dir_all(&home);
}
