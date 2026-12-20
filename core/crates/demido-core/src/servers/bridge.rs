//! The bridge inside the sandbox (DECISIONS T32): `demido server-bridge <socket> -- <program…>`.
//!
//! A server a model starts runs where a program runs, in the sandbox, which has a network of its own with
//! nothing in it but its own loopback (T14). This is the first program in there: it starts the server, and
//! listens on a Unix socket in a folder Demido gave it, which is a file and so reachable from outside. Each
//! connection says first, in two bytes, the port it wants inside; the bridge connects to it there and copies
//! both ways. Port 0 asks instead which ports something listens on in there, read from the sandbox's own
//! `/proc/net/tcp`, one a line. It ends with the server, with its exit code.
//!
//! Plain threads and the standard library: it starts in milliseconds, inside walls that allow little.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::Duration;

/// Runs the bridge and the server; returns the server's exit code.
pub fn main(socket: &Path, program: &[OsString]) -> i32 {
    let Some((first, rest)) = program.split_first() else {
        eprintln!("server-bridge: no program to start");
        return 2;
    };
    let _ = std::fs::remove_file(socket);
    let listener = match UnixListener::bind(socket) {
        Ok(listener) => listener,
        Err(e) => {
            eprintln!("server-bridge: {} could not be listened on: {e}", socket.display());
            return 2;
        }
    };
    let mut child = match std::process::Command::new(first).args(rest).stdin(std::process::Stdio::null()).spawn() {
        Ok(child) => child,
        Err(e) => {
            eprintln!("server-bridge: the server could not be started: {e}");
            return 127;
        }
    };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || serve(stream));
        }
    });
    match child.wait() {
        Ok(status) => status.code().unwrap_or_else(|| {
            use std::os::unix::process::ExitStatusExt;
            128 + status.signal().unwrap_or(0)
        }),
        Err(_) => 1,
    }
}

fn serve(mut stream: UnixStream) {
    let mut asked = [0u8; 2];
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    if let Err(e) = stream.read_exact(&mut asked) {
        eprintln!("server-bridge: a connection named no port: {e}");
        return;
    }
    let _ = stream.set_read_timeout(None);
    let port = u16::from_be_bytes(asked);
    let listening = listening();
    if port == 0 {
        let lines: String = listening.iter().map(|(p, _)| format!("{p}\n")).collect();
        let _ = stream.write_all(lines.as_bytes());
        return;
    }
    // Where it listens: IPv4 when it does there at all, else IPv6's loopback.
    let at = match listening.iter().find(|(p, _)| *p == port) {
        Some((_, false)) | None => format!("127.0.0.1:{port}"),
        Some((_, true)) => format!("[::1]:{port}"),
    };
    let inside = match TcpStream::connect(&at) {
        Ok(inside) => inside,
        Err(e) => {
            eprintln!("server-bridge: {at} could not be reached: {e}");
            return;
        }
    };
    let _ = inside.set_nodelay(true);
    copy_both(stream, inside);
}

/// Copies both ways until both sides are done.
fn copy_both(outside: UnixStream, inside: TcpStream) {
    let (Ok(mut out_r), Ok(mut in_r)) = (outside.try_clone(), inside.try_clone()) else { return };
    let (mut out_w, mut in_w) = (outside, inside);
    let up = std::thread::spawn(move || {
        let _ = std::io::copy(&mut out_r, &mut in_w);
        let _ = in_w.shutdown(Shutdown::Write);
    });
    let _ = std::io::copy(&mut in_r, &mut out_w);
    let _ = out_w.shutdown(Shutdown::Write);
    let _ = up.join();
}

/// The ports something listens on in this network, each with whether only IPv6 has it.
pub fn listening() -> Vec<(u16, bool)> {
    let read = |file: &str| std::fs::read_to_string(file).unwrap_or_default();
    let (four, six) = (ports_in(&read("/proc/net/tcp")), ports_in(&read("/proc/net/tcp6")));
    let mut all: Vec<(u16, bool)> = four.iter().map(|p| (*p, false)).collect();
    all.extend(six.iter().filter(|p| !four.contains(p)).map(|p| (*p, true)));
    all.sort();
    all.dedup();
    all
}

/// The listening ports of a `/proc/net/tcp` table: state 0A, the port after the colon of the local address.
pub fn ports_in(table: &str) -> Vec<u16> {
    let mut ports: Vec<u16> = table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            (fields.get(3) == Some(&"0A")).then_some(())?;
            u16::from_str_radix(fields.get(1)?.rsplit(':').next()?, 16).ok()
        })
        .collect();
    ports.sort();
    ports.dedup();
    ports
}

#[cfg(test)]
mod tests {
    #[test]
    fn listening_ports_are_read_from_the_kernels_table() {
        let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 1 1 0 100 0 0 10 0\n   1: 0100007F:1F90 0100007F:9C40 01 00000000:00000000 00:00000000 00000000  1000        0 2 1 0 100 0 0 10 0\n   2: 00000000:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 3 1 0 100 0 0 10 0\n";
        assert_eq!(super::ports_in(table), vec![3000, 8080], "only LISTEN (0A) rows, each port once");
    }
}
