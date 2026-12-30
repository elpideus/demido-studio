//! Downloading one file: it can stop and go on, and it is checked before it is trusted.
//!
//! The bytes go to `<name>.part`. If that file is already there (an earlier try that was stopped, or a
//! connection that broke), the download goes on from where it ended. Only a complete file whose SHA-256 is
//! the one its publisher listed gets its real name.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::{Client, StatusCode, header};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use super::RemoteFile;
use super::catalog::root_cause;
use crate::stopping::unless_stopped;
use crate::{Error, Result, refused};

/// Where a file's bytes are until all of them came and were checked.
pub(crate) fn part_of(to: &Path) -> PathBuf {
    let mut name = to.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    to.with_file_name(name)
}

/// The SHA-256 of a file, as 64 small hex letters. Reads it in pieces: these files are hundreds of megabytes.
pub(super) fn sha256_of(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut piece = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut piece)?;
        if n == 0 {
            break;
        }
        hash.update(&piece[..n]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Said when a server gives a file only to who is signed in. The hub looks for it: a gated model's terms.
pub(crate) const SIGNED_OUT: &str = "does not give it without signing in";
/// How long a server may send nothing before the connection counts as broken.
const QUIET_FOR: Duration = Duration::from_secs(60);

/// What a finished download is.
pub(crate) struct Got {
    /// It was compared with a SHA-256 its publisher gave.
    pub checked: bool,
    /// The SHA-256 of what came.
    pub sha256: String,
}

/// Downloads `file` to `to`. `progress` hears how many bytes are there, often.
/// Returns whether the file could be checked against a published SHA-256.
pub(crate) async fn download(http: &Client, file: &RemoteFile, to: &Path, stop: &AtomicBool, progress: impl FnMut(u64)) -> Result<bool> {
    download_as(http, file, None, to, stop, progress).await.map(|got| got.checked)
}

/// Whether a server that was asked for the rest of a file gives just that. Some say so with `200` and the range beside it
/// (ModelScope's, at times), where the rules say `206`.
fn gives_the_rest(res: &reqwest::Response, have: u64) -> bool {
    let from = res.headers().get(header::CONTENT_RANGE).and_then(|r| r.to_str().ok()).and_then(|r| r.trim().strip_prefix("bytes ")?.split('-').next()?.trim().parse::<u64>().ok());
    match res.status() {
        // A range that starts elsewhere would be put after what is there.
        StatusCode::PARTIAL_CONTENT => from.is_none_or(|f| f == have),
        StatusCode::OK => have > 0 && from == Some(have),
        _ => false,
    }
}

/// Why a server did not give a file, in words, and whether asking again later may help (`Error::Net`).
fn not_given(name: &str, status: StatusCode) -> Error {
    tracing::info!("{name} was not given: {status}");
    match status.as_u16() {
        401 | 403 => Error::Invalid(format!("Could not download {name}: the server {SIGNED_OUT}.")),
        404 | 410 => Error::NotFound(format!("Could not download {name}: it is no longer where it was.")),
        408 | 425 | 429 | 503 => Error::Net(format!("Could not download {name}: the server is asked too much right now. Try again in a while; it goes on from where it stopped.")),
        500.. => Error::Net(format!("Could not download {name}: the server has a fault of its own. Try again in a while; it goes on from where it stopped.")),
        _ => Error::Invalid(format!("Could not download {name}: the server did not take the question.")),
    }
}

/// The same, for a file that may change where it is: `stamp` is what the server said of the version that was looked at
/// (its `ETag`, or the date it last changed). What was kept is gone on with only while the server still has that one, and
/// another file in its place is said, not taken.
pub(crate) async fn download_as(http: &Client, file: &RemoteFile, stamp: Option<&str>, to: &Path, stop: &AtomicBool, mut progress: impl FnMut(u64)) -> Result<Got> {
    let part = part_of(to);
    let stopped = || Error::Stopped(format!("Stopped. What was downloaded of {} is kept, so the next try goes on from there.", file.name));
    let changed = || Error::Changed(format!("{} is not the file it was when its address was looked at: it was changed there since. Look at the address again.", file.name));
    // Twice at most: the second time is a fresh start, when what was kept turns out to be unusable.
    for fresh in [false, true] {
        if fresh {
            tokio::fs::remove_file(&part).await.ok();
        }
        let have = tokio::fs::metadata(&part).await.map(|m| m.len()).unwrap_or(0);
        if file.size > 0 && have > file.size {
            continue; // more than the whole file: not ours
        }
        if !(file.size > 0 && have == file.size) {
            let mut ask = http.get(&file.url);
            if have > 0 {
                ask = ask.header(header::RANGE, format!("bytes={have}-"));
                if let Some(stamp) = stamp {
                    ask = ask.header(header::IF_RANGE, stamp);
                }
            }
            let Some(answer) = unless_stopped(stop, ask.send()).await else { return Err(stopped()) };
            let mut res =
                answer.map_err(|e| Error::Net(refused::logged(format!("Could not download {}. Check the connection and try again; it goes on from where it stopped.", file.name), &root_cause(&e))))?;
            let going_on = match res.status() {
                StatusCode::PARTIAL_CONTENT | StatusCode::OK => gives_the_rest(&res, have),
                StatusCode::RANGE_NOT_SATISFIABLE if !fresh => continue,
                other => return Err(not_given(&file.name, other)),
            };
            if res.status() == StatusCode::PARTIAL_CONTENT && !going_on && !fresh {
                continue; // another part than the one asked for
            }
            let said = |name: header::HeaderName| res.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
            if let Some(stamp) = stamp
                && let Some(now) = if stamp.starts_with('"') { said(header::ETAG) } else { said(header::LAST_MODIFIED) }
                && now != stamp
            {
                return Err(changed());
            }
            let mut out = tokio::fs::OpenOptions::new().create(true).write(true).append(going_on).truncate(!going_on).open(&part).await?;
            let mut done = if going_on { have } else { 0 };
            progress(done);
            loop {
                let Some(came) = unless_stopped(stop, tokio::time::timeout(QUIET_FOR, res.chunk())).await else {
                    out.flush().await.ok();
                    return Err(stopped());
                };
                let broke = match came {
                    Ok(Ok(Some(bytes))) => {
                        out.write_all(&bytes).await?;
                        done += bytes.len() as u64;
                        progress(done);
                        // More than was published: not that file, and no reason to fill the disk with it.
                        if file.size > 0 && done > file.size {
                            break;
                        }
                        // A server that always has a next piece ready never lets the stop be looked at in between.
                        if stop.load(Ordering::Relaxed) {
                            out.flush().await.ok();
                            return Err(stopped());
                        }
                        continue;
                    }
                    Ok(Ok(None)) if file.size == 0 || done >= file.size => break,
                    // It ended early without saying so.
                    Ok(Ok(None)) => "the server ended it early".to_string(),
                    Ok(Err(e)) => root_cause(&e),
                    Err(_) => format!("nothing came for {} seconds", QUIET_FOR.as_secs()),
                };
                out.flush().await.ok();
                let words = format!("The download of {} broke off after {} of {} MB. Try again; it goes on from there.", file.name, done >> 20, file.size >> 20);
                return Err(Error::Net(refused::logged(words, &broke)));
            }
            out.flush().await?;
        }
        // Complete, as far as the connection is concerned. Now check it is the file that was published.
        let (size, hash) = {
            let part = part.clone();
            tokio::task::spawn_blocking(move || -> Result<(u64, String)> { Ok((std::fs::metadata(&part)?.len(), sha256_of(&part)?)) }).await.map_err(|e| Error::Other(e.to_string()))??
        };
        let size_fits = file.size == 0 || size == file.size;
        let hash_fits = file.sha256.as_ref().is_none_or(|want| want.eq_ignore_ascii_case(&hash));
        if size_fits && hash_fits {
            tokio::fs::rename(&part, to).await?;
            return Ok(Got { checked: file.sha256.is_some(), sha256: hash });
        }
        if fresh {
            tokio::fs::remove_file(&part).await.ok();
            if file.sha256.is_none() {
                return Err(changed());
            }
            return Err(Error::Invalid(format!(
                "{} is not the file that was published: its checksum does not match, twice in a row. It was deleted and nothing was installed. If this keeps happening, something between this computer and the publisher is changing the file.",
                file.name
            )));
        }
        // What was kept from an earlier try may have been damaged. Start over once before giving up.
    }
    unreachable!("the second pass returns")
}
