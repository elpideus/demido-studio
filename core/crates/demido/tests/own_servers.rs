//! `demido own-servers`, on the files as when no server runs, with a stand-in for vLLM on this computer.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const KEY: &str = "own-server-key-not-real";

/// Answers with a list of one model to whoever has the key, until the test ends.
fn stand_in() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let asked = lines.next().unwrap().unwrap();
            let mut may = false;
            for line in lines.by_ref().map_while(Result::ok).take_while(|l| !l.is_empty()) {
                may |= line.to_lowercase() == format!("authorization: bearer {KEY}");
            }
            let (status, body) = match (asked.contains(" /v1/models "), may) {
                (_, false) => ("401 Unauthorized", r#"{"error":"Unauthorized"}"#),
                (true, _) => ("200 OK", r#"{"object":"list","data":[{"id":"Qwen/Qwen3-8B","object":"model","owned_by":"vllm","max_model_len":40960}]}"#),
                _ => ("404 Not Found", r#"{"detail":"Not Found"}"#),
            };
            let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    address
}

fn demido(home: &Path, args: &[&str], typed: &str) -> (bool, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_demido"));
    c.arg("own-servers").args(args).env("DEMIDO_HOME", home).env("DEMIDO_VAULT", "file");
    let mut running = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("demido runs");
    let _ = running.stdin.take().unwrap().write_all(typed.as_bytes());
    let (mut said, mut wrong) = (String::new(), String::new());
    running.stdout.take().unwrap().read_to_string(&mut said).unwrap();
    running.stderr.take().unwrap().read_to_string(&mut wrong).unwrap();
    said.push_str(&wrong);
    assert!(!said.contains(KEY), "{said}");
    (running.wait().unwrap().success(), said)
}

#[test]
fn a_server_is_added_listed_changed_and_removed() {
    let scratch = Scratch(std::env::temp_dir().join(format!("demido-own-servers-{}", std::process::id())));
    std::fs::create_dir_all(&scratch.0).unwrap();
    let address = stand_in();
    let run = |args: &[&str], typed: &str, ok: bool, says: &[&str]| {
        let (did, said) = demido(&scratch.0, args, typed);
        assert_eq!(did, ok, "{args:?}: {said}");
        for words in says {
            assert!(said.contains(words), "{args:?}: \"{words}\" is not in: {said}");
        }
    };
    run(&[], "", true, &["You have no model server of your own in Demido"]);
    run(&["add", &address], "", false, &["wants a key"]);
    run(&["add", "http://93.184.215.14:8000", "--key"], KEY, false, &["is on the internet and is not encrypted", "--unencrypted-ok"]);
    run(
        &["add", &address, "--name", "Workshop", "--key"],
        KEY,
        true,
        &[
            "Workshop (workshop): vLLM",
            "on this computer",
            "ends in …real, kept in the file only your user can read",
            "own/workshop/Qwen/Qwen3-8B",
            "holds 40960 tokens; pictures not known; thinking not known",
        ],
    );
    run(&["model", "workshop", "Qwen/Qwen3-8B", "--context", "16384", "--thinks", "yes"], "", true, &["holds 16384 tokens; pictures not known; thinks"]);
    // What is not named stays as it was said before.
    run(&["model", "Workshop", "own/workshop/Qwen/Qwen3-8B", "--pictures", "yes", "--offer", "off"], "", true, &["holds 16384 tokens; takes pictures; thinks; not offered in sessions"]);
    run(&["model", "workshop", "Qwen/Qwen3-8B", "--context", "0", "--offer", "on"], "", true, &["holds 40960 tokens; takes pictures; thinks\n"]);
    run(&["model", "workshop", "Qwen/Qwen3-8B"], "", false, &["Say what to change"]);
    run(&["change", "workshop", "--rename", "Shed"], "", true, &["Shed (workshop): vLLM"]);
    run(&["change", "shed", "--no-key"], "", false, &["wants a key"]);
    run(&["look", "shed"], "", true, &["Shed (workshop)", "Qwen3-8B"]);
    run(&["list", "--json"], "", true, &["\"state\": \"ready\""]);
    run(&["remove", "office"], "", false, &["You have: Shed."]);
    run(&["remove", "shed"], "", true, &["Shed is removed from Demido, with its key."]);
    run(&["list"], "", true, &["You have no model server"]);
}
