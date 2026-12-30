//! Chromium's debugging protocol, through a pipe (DECISIONS Z2).
//!
//! The browser is started with `--remote-debugging-pipe`: it reads messages on its file descriptor 3 and
//! writes on 4, each a JSON object ended by a NUL byte. On Windows the two ends are inherited handles, whose
//! numbers it is given in `--remote-debugging-io-pipes=<read>,<write>`, as ChromeDriver gives them (DECISIONS Z2,
//! research note 71). A pipe is open only to the one who started the
//! browser; a debugging port on this computer would be open to every program and every user on it, and
//! whoever reaches that port drives the browser. Tried in research note 31: the first answer came in 0.05 s.
//!
//! One request is a command with a number; its answer comes back with the same number. Everything else that
//! comes is news (an event), heard by whoever listens.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::sync::{broadcast, oneshot};

/// How long a command may take before it is given up on.
const A_COMMAND_TAKES_AT_MOST: Duration = Duration::from_secs(30);

/// What a command is answered with when its page is not there any more, and when the browser is not.
pub const TAB_CLOSED: &str = "the tab was closed";
pub const STOPPED: &str = "the browser has stopped";
/// The news Demido itself adds: the browser ended, whoever ended it.
pub(super) const ENDED: &str = "Demido.browserEnded";
/// News nobody listens to, as it begins: what a page's scripts make to make sound with, piece by piece.
const UNHEARD: [&[u8]; 3] = [br#"{"method":"WebAudio.audioParam"#, br#"{"method":"WebAudio.audioListener"#, br#"{"method":"WebAudio.nodeParam"#];

/// News from the browser: what happened, in which of its sessions (a page), and the facts of it.
#[derive(Clone, Debug)]
pub struct News {
    pub method: String,
    pub session: Option<String>,
    pub params: Value,
}

/// The commands not answered yet, by their number: the page each was for, and who waits.
type Waiting = Arc<Mutex<HashMap<u64, (Option<String>, oneshot::Sender<Result<Value, String>>)>>>;

/// A command waited for. Nobody waits any more once this is dropped, answered or not.
struct Asked<'a> {
    waiting: &'a Waiting,
    id: u64,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.id);
    }
}

/// A running browser, and the pipe to it.
pub struct Cdp {
    to: tokio::sync::Mutex<tokio::fs::File>,
    waiting: Waiting,
    news: broadcast::Sender<News>,
    next: AtomicU64,
    child: Mutex<Option<tokio::process::Child>>,
    /// Demido ended it, or is about to.
    ended: AtomicBool,
}

impl Cdp {
    /// Starts `program` with `args` and the pipe.
    #[cfg(unix)]
    pub fn start(program: &std::path::Path, args: &[String]) -> std::io::Result<Arc<Self>> {
        use std::os::fd::{FromRawFd, IntoRawFd, OwnedFd};
        let pipe = || -> std::io::Result<(OwnedFd, OwnedFd)> {
            let mut fds = [0; 2];
            // SAFETY: pipe writes two descriptors into the array it is given. macOS has no pipe2, so each end is
            // then marked to close on exec, which the program started is not to inherit but through 3 and 4.
            if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // SAFETY: both are fresh descriptors that nothing else owns.
            let ends = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
            for fd in fds {
                // SAFETY: a descriptor of ours, and a flag on it.
                if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(ends)
        };
        // The browser reads what we write on one, and writes what we read on the other.
        let (its_in, our_out) = pipe()?;
        let (our_in, its_out) = pipe()?;
        let (its_in_fd, its_out_fd) = (std::os::fd::AsRawFd::as_raw_fd(&its_in), std::os::fd::AsRawFd::as_raw_fd(&its_out));
        let mut command = tokio::process::Command::new(program);
        command.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true);
        // SAFETY: only calls that are safe between fork and exec (fcntl, dup2). The two descriptors are first
        // moved out of the way, so that putting one on 3 cannot close the other if it happened to be 3 or 4.
        unsafe {
            command.pre_exec(move || {
                let a = libc::fcntl(its_in_fd, libc::F_DUPFD, 10);
                let b = libc::fcntl(its_out_fd, libc::F_DUPFD, 10);
                if a < 0 || b < 0 || libc::dup2(a, 3) < 0 || libc::dup2(b, 4) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command.spawn()?;
        drop((its_in, its_out));
        // SAFETY: the descriptors are ours alone from here on.
        let to = unsafe { std::fs::File::from_raw_fd(our_out.into_raw_fd()) };
        let from = unsafe { std::fs::File::from_raw_fd(our_in.into_raw_fd()) };
        Ok(Self::over(to, from, child))
    }

    /// Starts `program` with `args` and the pipe: two anonymous pipes, whose browser's ends it inherits, their numbers
    /// given in `--remote-debugging-io-pipes` (the child's read end first; Chromium's `AdoptPipes`).
    ///
    /// Rust's own spawning lets a program inherit every handle marked to be inherited, and the list that would name
    /// only these two (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, `CommandExt::raw_attribute`) is not stable in Rust yet. So
    /// the two are marked just before the browser is started and closed as soon as it has them: a program another
    /// part of Demido starts in that same instant could inherit them too, which would only keep the pipe open after
    /// the browser ended (that it ended is read from the process itself, `running`).
    #[cfg(windows)]
    pub fn start(program: &std::path::Path, args: &[String]) -> std::io::Result<Arc<Self>> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
        use windows_sys::Win32::System::Pipes::CreatePipe;
        let pipe = || -> std::io::Result<(OwnedHandle, OwnedHandle)> {
            let (mut read, mut write): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
            // SAFETY: CreatePipe writes two fresh handles, not to be inherited (no security attributes are given).
            if unsafe { CreatePipe(&mut read, &mut write, std::ptr::null(), 0) } == 0 {
                return Err(std::io::Error::last_os_error());
            }
            // SAFETY: both are fresh handles that nothing else owns.
            Ok(unsafe { (OwnedHandle::from_raw_handle(read), OwnedHandle::from_raw_handle(write)) })
        };
        // The browser reads what we write on one, and writes what we read on the other.
        let (its_in, our_out) = pipe()?;
        let (our_in, its_out) = pipe()?;
        for end in [&its_in, &its_out] {
            // SAFETY: a handle of ours, and a flag on it.
            if unsafe { SetHandleInformation(end.as_raw_handle(), HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        // An inherited handle has the same number in the program started (Microsoft's CreateProcess).
        let io = format!("--remote-debugging-io-pipes={},{}", its_in.as_raw_handle() as usize, its_out.as_raw_handle() as usize);
        let mut command = tokio::process::Command::new(program);
        command
            .arg(io)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            // CREATE_NO_WINDOW: no console window of its own.
            .creation_flags(0x0800_0000)
            .kill_on_drop(true);
        let child = command.spawn();
        drop((its_in, its_out));
        Ok(Self::over(std::fs::File::from(our_out), std::fs::File::from(our_in), child?))
    }

    /// The pipe's two ends and the browser at its other end: answers matched to their commands, news to whoever
    /// listens.
    fn over(to: std::fs::File, from: std::fs::File, child: tokio::process::Child) -> Arc<Self> {
        use tokio::io::AsyncReadExt;
        let to = tokio::fs::File::from_std(to);
        let mut from = tokio::fs::File::from_std(from);
        let (news, _) = broadcast::channel(512);
        let cdp = Arc::new(Self { to: tokio::sync::Mutex::new(to), waiting: Waiting::default(), news, next: AtomicU64::new(1), child: Mutex::new(Some(child)), ended: AtomicBool::new(false) });
        let (waiting, told) = (cdp.waiting.clone(), cdp.news.clone());
        tokio::spawn(async move {
            let (mut kept, mut piece) = (Vec::new(), vec![0u8; 1 << 16]);
            loop {
                let n = match from.read(&mut piece).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                kept.extend_from_slice(&piece[..n]);
                while let Some(end) = kept.iter().position(|b| *b == 0) {
                    let message: Vec<u8> = kept.drain(..=end).collect();
                    // A page that makes sound with scripts says each knob it makes, thousands of them: not even read.
                    if UNHEARD.iter().any(|u| message.starts_with(u)) {
                        continue;
                    }
                    let Ok(value) = serde_json::from_slice::<Value>(&message[..message.len() - 1]) else { continue };
                    if let Some(id) = value.get("id").and_then(Value::as_u64) {
                        if let Some((_, answer)) = waiting.lock().unwrap_or_else(|e| e.into_inner()).remove(&id) {
                            let got = match value.get("error") {
                                Some(error) => Err(match error.get("message").and_then(Value::as_str) {
                                    Some(why) if why.starts_with("Session with given id not found") => TAB_CLOSED.to_string(),
                                    why => why.unwrap_or("the browser refused").to_string(),
                                }),
                                None => Ok(value.get("result").cloned().unwrap_or(Value::Null)),
                            };
                            let _ = answer.send(got);
                        }
                    } else if let Some(method) = value.get("method").and_then(Value::as_str) {
                        // A page that is gone answers nothing that it was asked before.
                        if method == "Target.detachedFromTarget"
                            && let Some(gone) = value.pointer("/params/sessionId").and_then(Value::as_str)
                        {
                            let mut waiting = waiting.lock().unwrap_or_else(|e| e.into_inner());
                            for (_, (_, answer)) in waiting.extract_if(|_, (page, _)| page.as_deref() == Some(gone)) {
                                let _ = answer.send(Err(TAB_CLOSED.into()));
                            }
                        }
                        let _ = told.send(News {
                            method: method.into(),
                            session: value.get("sessionId").and_then(Value::as_str).map(str::to_string),
                            params: value.get("params").cloned().unwrap_or(Value::Null),
                        });
                    }
                }
            }
            // The browser ended: nobody waiting will be answered.
            waiting.lock().unwrap_or_else(|e| e.into_inner()).clear();
            let _ = told.send(News { method: ENDED.into(), session: None, params: Value::Null });
        });
        cdp
    }

    /// Sends a command, in one of the browser's sessions (a page) or to the browser itself, and waits for its answer.
    pub async fn call(&self, method: &str, params: Value, session: Option<&str>) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            message["sessionId"] = json!(session);
        }
        let (answer, answered) = oneshot::channel();
        self.waiting.lock().unwrap_or_else(|e| e.into_inner()).insert(id, (session.map(str::to_string), answer));
        let _asked = Asked { waiting: &self.waiting, id };
        let mut bytes = serde_json::to_vec(&message).map_err(|e| e.to_string())?;
        bytes.push(0);
        {
            let mut to = self.to.lock().await;
            if to.write_all(&bytes).await.is_err() || to.flush().await.is_err() {
                return Err(STOPPED.into());
            }
        }
        match tokio::time::timeout(A_COMMAND_TAKES_AT_MOST, answered).await {
            Ok(Ok(got)) => got,
            Ok(Err(_)) => Err(STOPPED.into()),
            Err(_) => Err(format!("the browser did not answer {method} in time")),
        }
    }

    /// Hears the news from now on.
    pub fn listen(&self) -> broadcast::Receiver<News> {
        self.news.subscribe()
    }

    /// Whether the browser is still running.
    pub fn running(&self) -> bool {
        self.child.lock().unwrap_or_else(|e| e.into_inner()).as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }

    /// Whether Demido ended it, rather than it itself.
    pub fn was_ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }

    /// Ends the browser: asked first, then made to.
    pub async fn end(&self) {
        self.ended.store(true, Ordering::Relaxed);
        let _ = tokio::time::timeout(Duration::from_secs(3), self.call("Browser.close", json!({}), None)).await;
        let child = self.child.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut child) = child
            && tokio::time::timeout(Duration::from_secs(3), child.wait()).await.is_err()
        {
            let _ = child.kill().await;
        }
    }
}
