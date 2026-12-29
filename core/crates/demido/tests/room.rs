//! A command starts where a program's first thread has as little room as on Windows (1 MB): it runs on a thread of its own.
#![cfg(unix)]

use std::process::Command;

#[test]
fn a_command_starts_with_a_small_first_stack() {
    let home = std::env::temp_dir().join(format!("demido-room-{}", std::process::id()));
    let out = Command::new("sh").args(["-c", "ulimit -s 1024 && exec \"$0\" browser status", env!("CARGO_BIN_EXE_demido")]).env("DEMIDO_HOME", &home).env("DEMIDO_VAULT", "file").output().unwrap();
    let _ = std::fs::remove_dir_all(&home);
    assert!(out.status.success(), "{:?}\n{}", out.status, String::from_utf8_lossy(&out.stderr));
}
