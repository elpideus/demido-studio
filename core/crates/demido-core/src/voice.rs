//! Voice mode (brief 4.25; DECISIONS V1 to V7; research notes 25 and 28).
//!
//! The speech parts run in a process of their own, `demido voice-engine` (the `demido` program links them; the
//! core links none). This module keeps what that process needs, downloaded on demand from its makers and
//! checked, and runs a conversation: the window sends the microphone's sound over a WebSocket; the engine
//! says when a sentence is finished and what was said; that is said in a session, as typed words would be;
//! the answer is spoken a sentence at a time, as it is written; and when the person speaks over it, it stops,
//! and the part they did not hear is taken out of the conversation (V3).
//!
//! Its files are downloaded as the runtime's are (V18): a line that breaks goes on from there, one that is silent is
//! given up and tried again, and the person can stop it, see how each part stands, and take the files away again.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use crate::events::EventLog;
use crate::{Error, Result};

mod formulas;
pub mod talk;
pub mod tidy;

/// One file the engine needs, from where its makers publish it, with the sum they publish for it.
#[derive(Clone, Debug)]
pub struct File {
    /// Where it goes, in the voice folder.
    pub path: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

/// Everything voice mode needs (read 22 November 2026, from the makers' pages: research note 28).
pub const FILES: &[File] = &[
    // Silero VAD, MIT: sherpa-onnx's release of it.
    File {
        path: "silero_vad.onnx",
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx",
        size: 643_854,
        sha256: "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
    },
    // Smart Turn v3.2, BSD-2-Clause, from pipecat-ai.
    File {
        path: "smart-turn-v3.2-cpu.onnx",
        url: "https://huggingface.co/pipecat-ai/smart-turn-v3/resolve/main/smart-turn-v3.2-cpu.onnx",
        size: 8_679_182,
        sha256: "2bb026316b14a660486a75b1733cd3fbab8c2fd0314dc9af7be49f8cca967e4f",
    },
    // NVIDIA Parakeet TDT 0.6B v3, CC-BY-4.0, as sherpa-onnx's maintainer exports it.
    File {
        path: "parakeet/encoder.int8.onnx",
        url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/main/encoder.int8.onnx",
        size: 652_282_294,
        sha256: "1afbe69c1ffdabee94755f42e4daf1d93549131a3da11356bda84fcef0f2c479",
    },
    File {
        path: "parakeet/decoder.int8.onnx",
        url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/main/decoder.int8.onnx",
        size: 11_845_274,
        sha256: "0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5",
    },
    File {
        path: "parakeet/joiner.int8.onnx",
        url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/main/joiner.int8.onnx",
        size: 6_355_277,
        sha256: "cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98",
    },
    File {
        path: "parakeet/tokens.txt",
        url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/main/tokens.txt",
        size: 93_939,
        sha256: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
    },
    // Kyutai's Pocket TTS, CC-BY-4.0 with Kyutai's conditions of use, in sherpa-onnx's package (its vocabulary
    // is only there): unpacked into pocket/ (`POCKET_FILES`), the archive not kept.
    File {
        path: POCKET_ARCHIVE,
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/sherpa-onnx-pocket-tts-int8-2026-01-26.tar.bz2",
        size: 98_337_865,
        sha256: "f4da7c7bd465f7b91e89191487fe90504396a51d6f0bcf94d0787633e2657293",
    },
];

/// Whisper turbo, MIT: asked only when Parakeet hears nothing in speech (V7). About 1 GB, so not downloaded
/// unless the person asks for it.
pub const WHISPER: &[File] = &[
    File {
        path: "whisper/turbo-encoder.int8.onnx",
        url: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-turbo/resolve/main/turbo-encoder.int8.onnx",
        size: 674_716_297,
        sha256: "b02dcdf54f348741e93fe732b67d933c8dcb6735655f710640143081db38878b",
    },
    File {
        path: "whisper/turbo-decoder.int8.onnx",
        url: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-turbo/resolve/main/turbo-decoder.int8.onnx",
        size: 361_080_764,
        sha256: "20accd02388482eb3a46bd615631adfdc85e1eb2c7db9ea3f02a40ffe6b81547",
    },
    File {
        path: "whisper/turbo-tokens.txt",
        url: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-turbo/resolve/main/turbo-tokens.txt",
        size: 816_730,
        sha256: "b34b360dbb493e781e479794586d661700670d65564001f23024971d1f2fa126",
    },
];

const POCKET_ARCHIVE: &str = "pocket.tar.bz2";
/// Where it is unpacked to, and where it is until all of it is out.
const POCKET: &str = "pocket";
const POCKET_NEW: &str = "pocket.new";
/// What Pocket TTS needs out of its package.
pub const POCKET_FILES: &[&str] = &["lm_flow.int8.onnx", "lm_main.int8.onnx", "encoder.onnx", "decoder.int8.onnx", "text_conditioner.onnx", "vocab.json", "token_scores.json"];

/// The voices Demido speaks with: recordings donated to Kyutai for this use, CC0 (`kyutai/tts-voices`,
/// voice-donations). Only voices whose speakers agreed; never one made from a recording of someone else.
pub struct VoiceFile {
    pub id: &'static str,
    pub file: File,
}
const VOICE_SIZE: u64 = 640_044;
pub const VOICES: &[VoiceFile] = &[
    VoiceFile {
        id: "2181",
        file: File {
            path: "voices/2181.wav",
            url: concat!("https://huggingface.co/kyutai/tts-voices/resolve/main/voice-donations/", "2181_enhanced.wav"),
            size: VOICE_SIZE,
            sha256: "d97bf4947a527b4210f7c32dc69975416189bd74dd6706d2b04b515b2295c121",
        },
    },
    VoiceFile {
        id: "1410",
        file: File {
            path: "voices/1410.wav",
            url: concat!("https://huggingface.co/kyutai/tts-voices/resolve/main/voice-donations/", "1410_enhanced.wav"),
            size: VOICE_SIZE,
            sha256: "e566765a7053fbdcb113bd9ba104bfe186c4321a2e243c598380cdc7af01213d",
        },
    },
    VoiceFile {
        id: "1dd0",
        file: File {
            path: "voices/1dd0.wav",
            url: concat!("https://huggingface.co/kyutai/tts-voices/resolve/main/voice-donations/", "1dd0_enhanced.wav"),
            size: VOICE_SIZE,
            sha256: "cbbedbb763e89feb5d231ca7e34fee61f0bc44277bfd866c9485deb1a39e42f6",
        },
    },
    VoiceFile {
        id: "0a67",
        file: File {
            path: "voices/0a67.wav",
            url: concat!("https://huggingface.co/kyutai/tts-voices/resolve/main/voice-donations/", "0a67_enhanced.wav"),
            size: VOICE_SIZE,
            sha256: "f3d11f89eb6ee77ca0ab1ceed734755d0fff3d2791050cb4fe20428e0f6a76b3",
        },
    },
];

/// The parts of voice mode a person can see and remove, and whether it needs each.
const PARTS: [(&str, bool); 4] = [("hearing", true), ("speaking", true), ("voices", true), ("whisper", false)];

/// The files of one part.
fn files_of(part: &str) -> Vec<File> {
    match part {
        "hearing" => FILES.iter().filter(|f| f.path != POCKET_ARCHIVE).cloned().collect(),
        "speaking" => FILES.iter().filter(|f| f.path == POCKET_ARCHIVE).cloned().collect(),
        "voices" => VOICES.iter().map(|v| v.file.clone()).collect(),
        "whisper" => WHISPER.to_vec(),
        _ => Vec::new(),
    }
}

/// How far a download has got.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
#[schema(as = VoiceProgress)]
pub struct Progress {
    /// Bytes of all it downloads that are here, those of an earlier try too.
    pub done: u64,
    pub total: u64,
    /// The file being downloaded now.
    pub file: String,
    /// What is done with it now: `downloading`, `checking`, `unpacking`, or `trying_again` after the line broke.
    pub stage: String,
    /// The person stopped it, and it is ending.
    pub stopping: bool,
}

/// How one part of voice mode stands.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = VoicePart)]
pub struct Part {
    /// `hearing`, `speaking`, `voices`, or `whisper`, which only helps out (V7).
    pub id: String,
    /// All of it, in bytes, as it is downloaded.
    pub bytes: u64,
    /// How much of that is here.
    pub here: u64,
    /// `here`, `partly`, `missing`; in a download also `waiting`, or what is done with it now (`VoiceProgress.stage`).
    pub state: String,
    /// Voice mode does not work without it.
    pub needed: bool,
    /// Why its last download ended before it was done, when it did.
    pub problem: Option<String>,
}

/// What voice mode has, and what it lacks.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = VoiceModeStatus)]
pub struct Status {
    /// Everything it needs is there: it can be used.
    pub ready: bool,
    /// What is still to download, in bytes.
    pub missing_bytes: u64,
    /// Whisper turbo is there, for when Parakeet hears nothing.
    pub whisper: bool,
    pub whisper_bytes: u64,
    /// The voices, those downloaded marked.
    pub voices: Vec<VoiceStatus>,
    /// How each part of it stands.
    pub parts: Vec<Part>,
    /// A download under way.
    pub downloading: Option<Progress>,
    /// Why voice cannot be used here, when it cannot (the program to run it is not found).
    pub problem: Option<String>,
    /// Where its files are kept.
    pub folder: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct VoiceStatus {
    pub id: String,
    pub present: bool,
}

/// What is under way with voice mode's files, and how many use them.
#[derive(Default)]
struct Doing {
    downloading: Option<Progress>,
    /// The files that download is of, by where they go.
    of: Vec<&'static str>,
    /// The file a download ended at before it was done, and why.
    failed: Option<(&'static str, String)>,
    /// Files are being taken away.
    removing: bool,
    /// Talks, reads and dictations under way.
    in_use: u32,
}

/// Voice's files are in use for as long as this is kept: they are not removed meanwhile.
pub(crate) struct InUse(Arc<Voice>);

impl Drop for InUse {
    fn drop(&mut self) {
        self.0.doing().in_use -= 1;
    }
}

/// Says that a download or a removal is over, however it ends.
struct Over<'a>(&'a Voice);

impl Drop for Over<'_> {
    fn drop(&mut self) {
        let mut doing = self.0.doing();
        (doing.downloading, doing.removing) = (None, false);
        doing.of.clear();
    }
}

/// How long the makers' sites may say nothing before the line is taken for broken.
const SILENT_AT_MOST: Duration = Duration::from_secs(60);
/// The waits before a broken line is tried again; once some of the file came, they begin anew.
const TRIES_AGAIN_AFTER: [Duration; 4] = [Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(15), Duration::from_secs(30)];
/// What is left free on the disk, and room to unpack in.
const ROOM_TO_SPARE: u64 = 400_000_000;

pub struct Voice {
    dir: PathBuf,
    /// `demido`, which runs `demido voice-engine`. `None`: voice cannot run (a test, or a program of another name).
    program: Option<PathBuf>,
    events: Arc<EventLog>,
    doing: Mutex<Doing>,
    /// The person stopped the download under way.
    stop: AtomicBool,
    silent_at_most: Duration,
    tries_again_after: Vec<Duration>,
    /// The speaking engine kept ready for reading aloud (DECISIONS V15), and how many times one was put there, so
    /// that it is ended only after a while with no read.
    pub(crate) speaker: Mutex<Option<talk::Speaker>>,
    pub(crate) speaker_kept: std::sync::atomic::AtomicU64,
    /// Speakers taken out for a read and not yet put back or ended.
    pub(crate) speakers_out: std::sync::atomic::AtomicU32,
}

impl Voice {
    pub fn new(dir: PathBuf, program: Option<PathBuf>, events: Arc<EventLog>) -> Self {
        let program = program.filter(|p| p.file_stem().is_some_and(|s| s == "demido"));
        Self {
            dir,
            program,
            events,
            doing: Mutex::default(),
            stop: AtomicBool::new(false),
            silent_at_most: SILENT_AT_MOST,
            tries_again_after: TRIES_AGAIN_AFTER.to_vec(),
            speaker: Mutex::default(),
            speaker_kept: Default::default(),
            speakers_out: Default::default(),
        }
    }

    fn doing(&self) -> MutexGuard<'_, Doing> {
        self.doing.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Keeps the files from being removed for as long as what it gives is kept.
    pub(crate) fn in_use(self: &Arc<Self>) -> InUse {
        self.doing().in_use += 1;
        InUse(self.clone())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn program(&self) -> Option<&Path> {
        self.program.as_deref()
    }

    fn present(&self, f: &File) -> bool {
        if f.path == POCKET_ARCHIVE {
            return POCKET_FILES.iter().all(|n| self.dir.join(POCKET).join(n).is_file());
        }
        std::fs::metadata(self.dir.join(f.path)).is_ok_and(|m| m.len() == f.size)
    }

    pub fn voice_path(&self, id: &str) -> Option<PathBuf> {
        VOICES.iter().find(|v| v.id == id).map(|v| self.dir.join(v.file.path))
    }

    fn needed(&self, whisper: bool) -> Vec<File> {
        let mut all: Vec<File> = FILES.to_vec();
        all.extend(VOICES.iter().map(|v| v.file.clone()));
        if whisper {
            all.extend(WHISPER.iter().cloned());
        }
        all
    }

    /// How many bytes of a file are here: of an earlier try too, which the next one goes on from.
    fn have(&self, f: &File) -> u64 {
        let to = self.dir.join(f.path);
        if self.present(f) || (f.path == POCKET_ARCHIVE && to.is_file()) {
            return f.size;
        }
        std::fs::metadata(crate::runtime::part_of(&to)).map_or(0, |m| m.len().min(f.size))
    }

    /// How each part stands, by what is on the disk and what is under way.
    fn parts(&self) -> Vec<Part> {
        let (downloading, of, failed) = {
            let doing = self.doing();
            (doing.downloading.clone(), doing.of.clone(), doing.failed.clone())
        };
        let stands = |(id, needed): (&str, bool)| {
            let files = files_of(id);
            let here = files.iter().map(|f| self.have(f)).sum();
            let state = if files.iter().all(|f| self.present(f)) {
                "here"
            } else if let Some(now) = downloading.as_ref().filter(|now| files.iter().any(|f| f.path == now.file)) {
                now.stage.as_str()
            } else if files.iter().any(|f| of.contains(&f.path)) {
                "waiting"
            } else if here > 0 {
                "partly"
            } else {
                "missing"
            };
            Part {
                id: id.into(),
                bytes: files.iter().map(|f| f.size).sum(),
                here,
                state: state.into(),
                needed,
                problem: failed.as_ref().filter(|(at, _)| state != "here" && files.iter().any(|f| f.path == *at)).map(|(_, why)| why.clone()),
            }
        };
        PARTS.into_iter().map(stands).collect()
    }

    pub fn status(&self) -> Status {
        let needed = self.needed(false);
        let all_there = needed.iter().all(|f| self.present(f));
        let (downloading, removing) = {
            let doing = self.doing();
            (doing.downloading.clone(), doing.removing)
        };
        Status {
            ready: all_there && !removing && self.program.is_some(),
            missing_bytes: needed.iter().filter(|f| !self.present(f)).map(|f| f.size - self.have(f)).sum(),
            whisper: WHISPER.iter().all(|f| self.present(f)),
            whisper_bytes: WHISPER.iter().filter(|f| !self.present(f)).map(|f| f.size - self.have(f)).sum(),
            voices: VOICES.iter().map(|v| VoiceStatus { id: v.id.into(), present: self.present(&v.file) }).collect(),
            parts: self.parts(),
            downloading,
            problem: self.program.is_none().then(|| "Voice runs in Demido's own program (demido voice-engine), and it was not found beside this server.".into()),
            folder: self.dir.display().to_string(),
        }
    }

    /// Why voice cannot be used now, in words for the window. `None` when it can.
    pub fn not_ready(&self) -> Option<String> {
        let status = self.status();
        if status.ready {
            return None;
        }
        let mb = |bytes: u64| bytes / 1_000_000;
        Some(match (status.problem, status.downloading) {
            (Some(why), _) => why,
            (None, Some(now)) => format!("Voice mode's files are still being downloaded: {} of {} MB.", mb(now.done), mb(now.total)),
            (None, None) if self.doing().removing => "Voice mode's files are being removed.".into(),
            (None, None) => format!("Voice mode's files are not all downloaded yet ({} MB to go). Download them on the Voice screen.", mb(status.missing_bytes)),
        })
    }

    /// Begins to download what voice mode needs and does not have, Whisper too when asked, and gives at once: `status`
    /// says how far it is, and the log when it ended. One download at a time.
    pub fn begin_download(self: &Arc<Self>, whisper: bool) -> Result<()> {
        let files: Vec<File> = self.needed(whisper).into_iter().filter(|f| !self.present(f)).collect();
        if files.is_empty() {
            return Ok(());
        }
        self.claim(&files)?;
        let voice = self.clone();
        tokio::spawn(async move {
            if let Err(e) = voice.fetch(&files).await {
                tracing::warn!("voice's files could not all be downloaded: {e}");
            }
        });
        Ok(())
    }

    /// Ends the download under way, if there is one. What came of it is kept, and the next goes on from there.
    pub fn stop_download(&self) -> bool {
        let mut doing = self.doing();
        let Some(now) = doing.downloading.as_mut() else { return false };
        now.stopping = true;
        self.stop.store(true, Ordering::Relaxed);
        true
    }

    /// Says that these files are being downloaded, when nothing keeps them from it.
    fn claim(&self, files: &[File]) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let (total, done) = (files.iter().map(|f| f.size).sum::<u64>(), files.iter().map(|f| self.have(f)).sum::<u64>());
        let (to_come, free) = (total - done.min(total), crate::system::free_bytes(&self.dir));
        let mut doing = self.doing();
        if doing.downloading.is_some() {
            return Err(Error::Busy("Voice's files are being downloaded already.".into()));
        }
        if doing.removing {
            return Err(Error::Busy("Voice's files are being removed. Download them again when that is done.".into()));
        }
        if let Some(free) = free.filter(|free| *free < to_come + ROOM_TO_SPARE) {
            let mb = |bytes: u64| bytes / 1_000_000;
            return Err(Error::Invalid(format!("There is not enough room for voice's files: {} MB are needed and {} MB are free. Make room, then try again.", mb(to_come + ROOM_TO_SPARE), mb(free))));
        }
        doing.downloading = Some(Progress { done, total, file: String::new(), stage: "downloading".into(), stopping: false });
        doing.of = files.iter().map(|f| f.path).collect();
        doing.failed = None;
        self.stop.store(false, Ordering::Relaxed);
        Ok(())
    }

    #[cfg(test)]
    async fn download_these(&self, files: &[File]) -> Result<()> {
        self.claim(files)?;
        self.fetch(files).await
    }

    /// Downloads what was claimed, and says how it ended.
    async fn fetch(&self, files: &[File]) -> Result<()> {
        let over = Over(self);
        let outcome = self.fetch_all(files).await;
        if let Err(e) = &outcome
            && !matches!(e, Error::Stopped(_))
        {
            let mut doing = self.doing();
            let at = doing.downloading.as_ref().and_then(|now| files.iter().find(|f| f.path == now.file)).or(files.first());
            let failed = at.map(|f| (f.path, e.to_string()));
            doing.failed = failed;
        }
        // Over before it is said to be, so that who hears it finds it so.
        drop(over);
        match &outcome {
            Ok(()) => self.events.append("voice.downloaded", None, json!({ "files": files.len() }))?,
            Err(Error::Stopped(_)) => self.events.append("voice.download_stopped", None, json!({}))?,
            Err(e) => self.events.append("voice.download_failed", None, json!({ "problem": e.to_string() }))?,
        };
        outcome
    }

    async fn fetch_all(&self, files: &[File]) -> Result<()> {
        let client =
            reqwest::Client::builder().user_agent(crate::web::name()).connect_timeout(Duration::from_secs(30)).read_timeout(self.silent_at_most).build().map_err(|e| Error::Other(e.to_string()))?;
        let mut done_before = 0u64;
        for f in files {
            let to = self.dir.join(f.path);
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)?;
            }
            // An archive that came whole and was checked, and could not be unpacked, is not downloaded again.
            if !(f.path == POCKET_ARCHIVE && to.is_file()) {
                self.fetch_one(&client, f, &to, done_before).await?;
            }
            done_before += f.size;
            if f.path == POCKET_ARCHIVE {
                self.now(f, "unpacking", done_before);
                let dir = self.dir.clone();
                tokio::task::spawn_blocking(move || unpack_kept(&dir)).await.map_err(|e| Error::Other(e.to_string()))??;
            }
            if self.stop.load(Ordering::Relaxed) {
                return Err(Error::Stopped("Stopped. What was downloaded is kept.".into()));
            }
        }
        Ok(())
    }

    /// One file, as every large file is downloaded (`runtime::fetch`): it goes on from where an earlier try ended, and
    /// has its name only once its sum is the one its makers publish. A line that breaks is tried again, a few times in a
    /// row at most without a byte more of it.
    async fn fetch_one(&self, client: &reqwest::Client, f: &File, to: &Path, done_before: u64) -> Result<()> {
        let remote = crate::runtime::RemoteFile { name: f.path.into(), url: f.url.into(), size: f.size, sha256: Some(f.sha256.into()) };
        let mut tries = 0;
        loop {
            let had = self.have(f);
            let progress = |have: u64| self.now(f, if have >= f.size { "checking" } else { "downloading" }, done_before + have.min(f.size));
            progress(had);
            let got = tokio::select! {
                got = crate::runtime::download_file(client, &remote, to, &self.stop, progress) => got,
                () = self.stopped() => return Err(Error::Stopped("Stopped. What was downloaded is kept, so the next try goes on from there.".into())),
            };
            let Err(Error::Net(why)) = got else { return got.map(|_| ()) };
            if self.have(f) > had {
                tries = 0;
            }
            let Some(wait) = self.tries_again_after.get(tries) else { return Err(Error::Net(why)) };
            tries += 1;
            tracing::info!("voice: {why} Trying again in {} s.", wait.as_secs());
            self.now(f, "trying_again", done_before + self.have(f));
            tokio::select! {
                () = tokio::time::sleep(*wait) => {}
                () = self.stopped() => return Err(Error::Stopped("Stopped. What was downloaded is kept, so the next try goes on from there.".into())),
            }
        }
    }

    /// Writes down what is done now.
    fn now(&self, f: &File, stage: &str, done: u64) {
        if let Some(now) = self.doing().downloading.as_mut() {
            now.done = done;
            if now.file != f.path {
                now.file = f.path.into();
            }
            if now.stage != stage {
                now.stage = stage.into();
            }
        }
    }

    /// Comes when the person stops the download.
    async fn stopped(&self) {
        while !self.stop.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Takes a part's files off this computer (`hearing`, `speaking`, `voices`, `whisper`), or `all` of them, with what an
    /// unfinished download left of them. Not while they are downloaded or in use. They can be downloaded again.
    pub async fn remove(&self, part: &str) -> Result<()> {
        let files = if part == "all" { self.needed(true) } else { files_of(part) };
        if files.is_empty() {
            return Err(Error::NotFound(format!("Voice mode has no part called \"{part}\": all, {}.", PARTS.map(|(id, _)| id).join(", "))));
        }
        {
            let mut doing = self.doing();
            if doing.downloading.is_some() {
                return Err(Error::Busy("Voice's files are being downloaded. Stop that first.".into()));
            }
            if doing.removing {
                return Err(Error::Busy("Voice's files are being removed already.".into()));
            }
            if doing.in_use > 0 {
                return Err(Error::Busy("Voice is in use. End the conversation, the reading or the dictation first.".into()));
            }
            (doing.removing, doing.failed) = (true, None);
        }
        let over = Over(self);
        // The speaker kept ready for a read has them open.
        let kept = self.speaker.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(speaker) = kept {
            speaker.end().await;
        }
        let dir = self.dir.clone();
        tokio::task::spawn_blocking(move || take_away(&dir, &files)).await.map_err(|e| Error::Other(e.to_string()))??;
        drop(over);
        self.events.append("voice.removed", None, json!({ "part": part }))?;
        Ok(())
    }
}

/// Removes these files from the voice folder, and what an unfinished download left of them. One that is not there is
/// gone already.
fn take_away(dir: &Path, files: &[File]) -> Result<()> {
    let gone = |done: std::io::Result<()>| match done {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        done => done,
    };
    for f in files {
        let at = dir.join(f.path);
        gone(std::fs::remove_file(crate::runtime::part_of(&at)))?;
        gone(std::fs::remove_file(&at))?;
        if f.path == POCKET_ARCHIVE {
            gone(std::fs::remove_dir_all(dir.join(POCKET_NEW)))?;
            gone(std::fs::remove_dir_all(dir.join(POCKET)))?;
        }
    }
    // Their folders, when nothing else is in them.
    for folder in ["parakeet", "whisper", "voices"] {
        let _ = std::fs::remove_dir(dir.join(folder));
    }
    Ok(())
}

/// Unpacks Pocket TTS's archive beside where it goes, and puts it there once all of it is out. The archive is not kept
/// then; after a full disk it is, and only unpacked the next time.
fn unpack_kept(dir: &Path) -> Result<()> {
    let (archive, into, new) = (dir.join(POCKET_ARCHIVE), dir.join(POCKET), dir.join(POCKET_NEW));
    let out = (|| -> Result<()> {
        if new.exists() {
            std::fs::remove_dir_all(&new)?;
        }
        unpack_pocket(&archive, &new)?;
        if into.exists() {
            std::fs::remove_dir_all(&into)?;
        }
        Ok(std::fs::rename(&new, &into)?)
    })();
    if out.is_err() {
        let _ = std::fs::remove_dir_all(&new);
    }
    if !matches!(&out, Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::StorageFull) {
        let _ = std::fs::remove_file(&archive);
    }
    out
}

/// Takes what Pocket TTS needs out of sherpa-onnx's package, whatever folder it sits in inside the archive.
fn unpack_pocket(archive: &Path, into: &Path) -> Result<()> {
    std::fs::create_dir_all(into)?;
    let reader = bzip2::read::BzDecoder::new(std::io::BufReader::new(std::fs::File::open(archive)?));
    let mut tar = tar::Archive::new(reader);
    let mut found = 0;
    for entry in tar.entries()? {
        let mut entry = entry?;
        let name = entry.path()?.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if POCKET_FILES.contains(&name.as_str()) && entry.header().entry_type().is_file() {
            entry.unpack(into.join(&name))?;
            found += 1;
        }
    }
    if found < POCKET_FILES.len() {
        return Err(Error::Other("Pocket TTS's package does not hold the files it should".into()));
    }
    Ok(())
}

/// Spoken words, without what a page shows and a voice should not say: Markdown's marks, a link's address, a code block, a
/// formula's source (`formulas`), the lines of a table (`row`).
pub fn as_spoken(text: &str) -> String {
    Spoken::default().say(text)
}

/// An answer said a piece at a time: a code block opened in one piece is still open in the next.
#[derive(Default)]
pub struct Spoken {
    in_code: bool,
}

impl Spoken {
    /// The spoken words of the next piece (`as_spoken`).
    pub fn say(&mut self, text: &str) -> String {
        let mut out = String::new();
        // What is not code is said a stretch at a time, as a formula can have more than one line.
        let mut stretch = String::new();
        for line in text.lines() {
            if line.trim_start().starts_with("```") {
                self.in_code = !self.in_code;
                Self::say_words(&std::mem::take(&mut stretch), &mut out);
            } else if !self.in_code {
                stretch.push_str(line);
                stretch.push('\n');
            }
        }
        Self::say_words(&stretch, &mut out);
        out
    }

    /// Adds the spoken words of a stretch without code to what is said.
    fn say_words(text: &str, out: &mut String) {
        for line in formulas::said(text).lines() {
            let t = line.trim();
            // The line under a table's head, and one drawn between two parts.
            if t.contains('-') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                continue;
            }
            let row = row(t);
            let t = row.as_deref().unwrap_or(t).trim_start_matches('#').trim_start();
            let t = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).unwrap_or(t);
            let mut l = String::new();
            let mut rest = t;
            // [text](address) says its text.
            while let Some(open) = rest.find('[') {
                match (rest[open..].find("](").map(|i| open + i), rest[open..].find(')').map(|i| open + i)) {
                    (Some(mid), Some(close)) if close > mid => {
                        l.push_str(&rest[..open]);
                        l.push_str(&rest[open + 1..mid]);
                        rest = &rest[close + 1..];
                    }
                    _ => break,
                }
            }
            l.push_str(rest);
            let l = l.replace("**", "").replace("__", "").replace(['`', '*'], "").replace("\\$", "$");
            if !l.trim().is_empty() {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(l.trim());
            }
        }
    }
}

/// A table's row as it is said: cell by cell, with commas. `None`: the line is no row.
fn row(line: &str) -> Option<String> {
    if !line.starts_with('|') && (!line.contains(" | ") || line.contains('`')) {
        return None;
    }
    // A line that is written in a cell has a backslash before it.
    let cells = line.replace("\\|", "\u{0}");
    let mut said = cells.split('|').map(str::trim).filter(|cell| !cell.is_empty()).collect::<Vec<_>>().join(", ").replace('\u{0}', "|");
    if said.ends_with(|c: char| !matches!(c, '.' | '!' | '?' | ':' | ';' | ',' | '…')) {
        said.push('.');
    }
    Some(said)
}

/// Sentences shorter than this (in characters) are said with the next one: Pocket TTS says the start of a short
/// one wrong far more often (DECISIONS V10), which is why sherpa-onnx joins them itself, up to 30 characters.
pub const SHORT: usize = 30;

/// An answer as the voice says it: written a piece at a time, said a sentence at a time, as soon as each is
/// finished. What is never said (`unsaid`) and Markdown (`Spoken`) are left out, and short sentences joined.
#[derive(Default)]
pub struct Saying {
    written: String,
    /// How much of `written` has been taken to be said.
    taken: usize,
    spoken: Spoken,
    /// Sentences taken, not yet said: together they are shorter than `SHORT`.
    held: String,
    done: bool,
}

impl Saying {
    /// More of the answer, as it was written, and where in it that goes: how much comes before it, counted as
    /// `message.delta` counts (UTF-16 units). `false`: something before it was not heard, and nothing was written; the
    /// answer so far is then given whole (`catches_up`).
    pub fn write(&mut self, at: u64, text: &str) -> bool {
        let mut units = 0;
        let place = self.written.char_indices().find_map(|(i, c)| {
            let here = units >= at;
            units += c.len_utf16() as u64;
            here.then_some(i)
        });
        let Some(place) = place.or((units == at).then_some(self.written.len())) else { return false };
        // Before the end of what there is: the answer was begun again from there. What was said is said.
        self.written.truncate(place);
        self.taken = self.taken.min(place);
        self.written.push_str(text);
        true
    }

    /// The answer so far, whole, when some of it was not heard as it was written.
    pub fn catches_up(&mut self, whole: &str) {
        self.taken = self.written[..self.taken].chars().zip(whole.chars()).take_while(|(said, now)| said == now).map(|(c, _)| c.len_utf8()).sum();
        self.written = whole.to_string();
    }

    /// The model has finished writing. `whole`: the answer as it was kept, for one that came all at once
    /// (a program's) and so was never written a piece at a time.
    pub fn end(&mut self, whole: impl FnOnce() -> Option<String>) {
        self.done = true;
        if self.written.is_empty()
            && let Some(whole) = whole()
        {
            self.written = whole;
        }
    }

    /// Everything written has been taken to be said, and nothing more will be written.
    pub fn all_taken(&self) -> bool {
        self.done && self.written[self.taken..].trim().is_empty() && self.held.is_empty()
    }

    /// The next sentence to say, once one is ready.
    pub fn next_sentence(&mut self) -> Option<String> {
        loop {
            let rest = &self.written[self.taken..];
            match unsaid(rest, self.done) {
                Unsaid::Skip(n) => {
                    self.taken += n;
                    continue;
                }
                Unsaid::Wait => break,
                Unsaid::Say => {}
            }
            let end = match if self.spoken.in_code { rest.find('\n').map(|i| i + 1) } else { sentence_end(rest, !self.done) } {
                Some(end) => end,
                None if self.done && !rest.trim().is_empty() => rest.len(),
                None => break,
            };
            let piece = self.spoken.say(&rest[..end]);
            self.taken += end;
            if piece.trim().is_empty() {
                continue;
            }
            if !self.held.is_empty() {
                self.held.push(' ');
            }
            self.held.push_str(piece.trim());
            if self.held.chars().count() >= SHORT {
                return Some(std::mem::take(&mut self.held));
            }
        }
        // At the end, what is held is said as it is.
        (self.done && !self.held.is_empty()).then(|| std::mem::take(&mut self.held))
    }
}

/// What the start of an answer's unsaid text is to the voice (`unsaid`).
#[derive(Debug, PartialEq)]
pub enum Unsaid {
    /// Never said: leave out this many bytes. A JSON object (a request for a tool, mostly: T17), or a result
    /// between `<result>` and `</result>` (one the model made up, since it is in the answer).
    Skip(usize),
    /// It may be one of those, and is not whole yet.
    Wait,
    /// Neither: it is said, a sentence at a time.
    Say,
}

/// Whether the start of `rest`, what is not yet said of an answer, is said. `done`: nothing more will be written.
pub fn unsaid(rest: &str, done: bool) -> Unsaid {
    let t = rest.trim_start();
    let lead = rest.len() - t.len();
    if t.starts_with('{') {
        let mut values = serde_json::Deserializer::from_str(t).into_iter::<Value>();
        return match values.next() {
            Some(Ok(_)) => Unsaid::Skip(lead + values.byte_offset()),
            Some(Err(e)) if e.is_eof() && !done => Unsaid::Wait,
            _ => Unsaid::Say,
        };
    }
    if let Some(inside) = t.strip_prefix("<result>") {
        return match inside.find("</result>") {
            Some(end) => Unsaid::Skip(lead + "<result>".len() + end + "</result>".len()),
            None if done => Unsaid::Skip(rest.len()),
            None => Unsaid::Wait,
        };
    }
    if !t.is_empty() && "<result>".starts_with(t) && !done { Unsaid::Wait } else { Unsaid::Say }
}

/// Where the first finished sentence of `text` ends: after `.`, `!`, `?` or a line's end, followed by space.
/// A number's point (3.5) and a short abbreviation (e.g.) do not end one, nor does what stands in a formula or in a table's
/// row. `writing`: more of it may come, so a formula that has begun is waited for.
pub fn sentence_end(text: &str, writing: bool) -> Option<usize> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let in_a_row = text.trim_start().starts_with('|');
    let mut formula = formulas::next(text, 0, writing);
    for (k, &(i, c)) in chars.iter().enumerate() {
        while let Some(f) = formula.take_if(|f| f.to <= i) {
            formula = formulas::next(text, f.to, writing);
        }
        if formula.as_ref().is_some_and(|f| i > f.from && (f.whole || f.holds(text, i, c))) {
            continue;
        }
        if c == '\n' && text[..i].trim().len() > 1 {
            return Some(i + 1);
        }
        if in_a_row || !matches!(c, '.' | '!' | '?') {
            continue;
        }
        let next = chars.get(k + 1).map(|&(_, n)| n);
        if !next.is_some_and(char::is_whitespace) {
            continue;
        }
        // "e.g." and "Dr." and the like: the word before is a letter or two.
        let word: String = chars[..k].iter().rev().map(|&(_, c)| c).take_while(|c| c.is_alphabetic() || *c == '.').collect();
        if c == '.' && word.chars().filter(|c| c.is_alphabetic()).count() <= 2 && !word.is_empty() && word.chars().any(|c| c == '.') {
            continue;
        }
        if text[..i].trim().len() < 2 {
            continue;
        }
        return Some(i + c.len_utf8());
    }
    None
}

/// What the person heard of an answer cut short: the sentences heard whole, and of the one cut short the part
/// in proportion to its time (V3).
pub fn heard_of(sentences: &[(String, u64)], cut_at: usize, played_samples: u64) -> String {
    let mut heard: Vec<String> = sentences.iter().take(cut_at).map(|(s, _)| s.clone()).collect();
    if let Some((text, samples)) = sentences.get(cut_at) {
        let words: Vec<&str> = text.split_whitespace().collect();
        let share = if *samples == 0 { 0.0 } else { (played_samples as f64 / *samples as f64).clamp(0.0, 1.0) };
        let n = (words.len() as f64 * share).floor() as usize;
        if n > 0 {
            heard.push(format!("{}…", words[..n].join(" ")));
        }
    }
    heard.join(" ")
}

/// A short check that the program runs at all, for the status: `demido voice-engine --help`.
pub fn engine_args(dir: &Path, voice: &Path, threads: u32) -> Vec<String> {
    vec!["voice-engine".into(), "--dir".into(), dir.display().to_string(), "--voice".into(), voice.display().to_string(), "--threads".into(), threads.to_string()]
}

/// The sentences of a whole answer, as voice mode says them: without its markdown, a short one with the next.
pub fn sentences_of(text: &str) -> Vec<String> {
    let mut saying = Saying::default();
    saying.catches_up(text);
    saying.end(|| None);
    std::iter::from_fn(|| saying.next_sentence()).collect()
}

pub(crate) fn event_of(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap_or(json!({ "event": "error", "message": "the engine sent something that is not JSON" }))
}

#[cfg(test)]
mod tests {
    use sha2::{Digest, Sha256};

    use super::*;

    #[test]
    fn a_whole_answer_is_read_aloud_a_sentence_at_a_time() {
        let said = sentences_of("## Rome\nIt is **sunny** today, with a light wind from the west. Wear a hat.\n```\ncode\n```\nThe evening will be cooler, around twelve degrees.");
        assert!(said.iter().all(|s| !s.contains("**") && !s.contains("```") && !s.contains("code")), "{said:?}");
        assert!(said.concat().contains("sunny today") && said.concat().contains("around twelve degrees"), "{said:?}");
        assert!(said.len() >= 2, "{said:?}");
        assert!(sentences_of("").is_empty());
    }

    #[test]
    fn an_answer_is_spoken_without_its_markdown() {
        assert_eq!(as_spoken("## Rome\n**Sunny**, 19 °C. See [the forecast](https://example.org/rome).\n```\ncode\n```\n- Wind: light"), "Rome Sunny, 19 °C. See the forecast. Wind: light");
        assert_eq!(as_spoken("Use `cargo test` to run *them*."), "Use cargo test to run them.");
        // Said a line at a time, as an answer is while it is written: the code block is still left out.
        let mut spoken = Spoken::default();
        let said: Vec<String> = ["Run this:\n", "```\n", "cargo test\n", "```\n", "Then look."].iter().map(|piece| spoken.say(piece)).collect();
        assert_eq!(said, ["Run this:", "", "", "", "Then look."]);
    }

    #[test]
    fn a_formula_and_a_table_are_not_said_as_they_are_written() {
        assert_eq!(
            as_spoken("Kepler's third law ties the period $T$ of a planet to its distance:\n\n$$\nT^2 = \\frac{4\\pi^2}{G M} a^3\n$$\n\nIt costs \\$5 or $6."),
            "Kepler's third law ties the period T of a planet to its distance: a formula. It costs $5 or $6."
        );
        assert_eq!(
            as_spoken("| When | What |\n|:-----|-----:|\n| 09:00 | **Walk** to $x$ |\n| | Rest. |\n| a \\| b | [home](https://example.org) |\n\n---\nBob | CEO\nRun `ls | wc` now"),
            "When, What. 09:00, Walk to x. Rest. a | b, home. Bob, CEO. Run ls | wc now"
        );
        // Code stays code, whatever stands in it, and what follows it is said.
        assert_eq!(as_spoken("Run:\n```\n| a | $$\n```\nThen $$x$$ is"), "Run: Then a formula is");
    }

    #[test]
    fn a_formula_that_comes_in_pieces_is_said_once() {
        let (now, last) = said(&[
            "The law of Kepler is written like this:\n\n$$\nT^2 = ",
            "\\frac{4\\pi^2}",
            "{G M} a^3\n$",
            "$\n\nHere M is the mass of the star. ",
            "And $n! = n",
            " \\cdot (n-1)!$ is another one of them. ",
        ]);
        assert_eq!(now, ["The law of Kepler is written like this:", "a formula. Here M is the mass of the star.", "And a formula is another one of them."]);
        assert!(last.is_empty(), "{last:?}");
        // In code, the same signs hold nothing up.
        let (now, _) = said(&["Here is how to do it in a shell:\n```\n$$ one\n", "\\[ two\n```\nThen look at what it has written. "]);
        assert_eq!(now, ["Here is how to do it in a shell:", "Then look at what it has written."]);
        // What was only taken for the beginning of one is said once nothing more comes.
        let (now, last) = said(&["$$\nThis is not a formula, and it never ends."]);
        assert!(now.is_empty() && last.concat().contains("it never ends."), "{now:?} {last:?}");
    }

    /// Everything `Saying` gives, written in `pieces`, then ended.
    fn said(pieces: &[&str]) -> (Vec<String>, Vec<String>) {
        let mut saying = Saying::default();
        let mut while_written = Vec::new();
        let mut at = 0;
        for piece in pieces {
            assert!(saying.write(at, piece));
            at += piece.encode_utf16().count() as u64;
            while let Some(s) = saying.next_sentence() {
                while_written.push(s);
            }
        }
        saying.end(|| None);
        let at_the_end = std::iter::from_fn(|| saying.next_sentence()).collect();
        assert!(saying.all_taken());
        (while_written, at_the_end)
    }

    #[test]
    fn an_answer_is_said_a_sentence_at_a_time_as_it_is_written() {
        let (now, last) = said(&["It will be sunny in Rome tomorrow", ", with a high of 19. ", "In the evening", " the wind turns."]);
        assert_eq!(now, ["It will be sunny in Rome tomorrow, with a high of 19."]);
        assert_eq!(last, ["In the evening the wind turns."], "the last sentence once nothing more can come");
        // Short sentences wait for the next, and are said with it.
        let (now, last) = said(&["Sure. ", "Yes. ", "The train leaves at half past seven. ", "Bye."]);
        assert_eq!(now, ["Sure. Yes. The train leaves at half past seven."]);
        assert_eq!(last, ["Bye."], "at the end, what is held is said even if short");
        // A request for a tool and a made-up result in an answer: nothing said, and nothing waits.
        let (now, last) = said(&[r#"{"args":{"expression":"now()"},"tool":"calcu"#, r#"late"}"#, "\n\n<result>\nIt is 2023.\n</result>"]);
        assert!(now.is_empty() && last.is_empty(), "{now:?} {last:?}");
        // A program's answer comes whole, at the end.
        let mut saying = Saying::default();
        saying.end(|| Some("Done: the tests pass, all forty of them.".into()));
        assert_eq!(saying.next_sentence().as_deref(), Some("Done: the tests pass, all forty of them."));
    }

    #[test]
    fn an_answer_that_was_not_heard_whole_is_said_whole_and_once() {
        let mut saying = Saying::default();
        assert!(saying.write(0, "Perché no? 👋 The first sentence is long enough. "));
        assert!(saying.next_sentence().is_some_and(|s| s.ends_with("long enough.")));
        // A piece was not heard: the next one goes past the end of what there is, and is not put in the wrong place.
        assert!(!saying.write(200, "The third one is long enough as well. "));
        assert_eq!(saying.next_sentence(), None);
        saying.catches_up("Perché no? 👋 The first sentence is long enough. The second one is long enough too. The third one is long enough as well. ");
        let rest: Vec<String> = std::iter::from_fn(|| saying.next_sentence()).collect();
        assert_eq!(rest, ["The second one is long enough too.", "The third one is long enough as well."]);
        // Begun again from the start: what was said is said, and the new words are said from their beginning.
        assert!(saying.write(0, "Another answer altogether, and a better one. "));
        assert_eq!(saying.next_sentence().as_deref(), Some("Another answer altogether, and a better one."));
    }

    #[test]
    fn a_request_for_a_tool_and_a_made_up_result_are_never_said() {
        let request = r#"{"args":{"expression":"now()"},"tool":"calculate"}"#;
        let granite = format!("{request}\n\n<result>\nThe current date and time is 2023-11-23 10:20:15.\n</result>");
        assert_eq!(unsaid(&granite, false), Unsaid::Skip(request.len()));
        let after = &granite[request.len()..];
        assert_eq!(unsaid(after, false), Unsaid::Skip(after.len()));
        assert_eq!(unsaid(r#"{"tool": "calcu"#, false), Unsaid::Wait, "not whole yet");
        assert_eq!(unsaid(r#"{"tool": "calcu"#, true), Unsaid::Say, "never finished: said as it is");
        assert_eq!(unsaid("\n<res", false), Unsaid::Wait);
        assert_eq!(unsaid("<result>\nIt is 4.", true), Unsaid::Skip("<result>\nIt is 4.".len()));
        assert_eq!(unsaid("It is sunny.", false), Unsaid::Say);
        assert_eq!(unsaid("<b>Sunny</b>", false), Unsaid::Say);
        assert_eq!(unsaid("", false), Unsaid::Say);
    }

    #[test]
    fn sentences_end_where_a_person_would_hear_them_end() {
        assert_eq!(sentence_end("It is sunny. Tomorrow", true), Some("It is sunny.".len()));
        assert_eq!(sentence_end("Is it? Yes", true), Some("Is it?".len()));
        assert_eq!(sentence_end("It costs 3.5 euros", true), None, "a number's point");
        assert_eq!(sentence_end("Bring e.g. water", true), None, "an abbreviation");
        assert_eq!(sentence_end("A line\nAnother", true), Some("A line\n".len()));
        assert_eq!(sentence_end("Not yet finished", true), None);
        assert_eq!(sentence_end("Done.", true), None, "the end of the text is not yet the end of a sentence: more may come");
        // A formula and a table's row are whole before they end one; money is not waited for.
        assert_eq!(sentence_end("So $n! = n (n - 1)!$ here. Then", true), Some("So $n! = n (n - 1)!$ here.".len()));
        assert_eq!((sentence_end("So $n! = n", true), sentence_end("$$\nx = 1\n", true)), (None, None));
        assert_eq!(sentence_end("$$\nx = 1\n", false), Some("$$\n".len()), "nothing more comes: it never was one");
        assert_eq!(sentence_end("It costs $5 now. Then", true), Some("It costs $5 now.".len()));
        assert_eq!(sentence_end("| It rains. | Stay in |\nThen", true), Some("| It rains. | Stay in |\n".len()));
    }

    #[test]
    fn what_was_heard_of_a_cut_answer_is_what_was_played() {
        let sentences = vec![("It is sunny in Rome.".to_string(), 48_000), ("Tomorrow it rains all day long.".to_string(), 48_000)];
        assert_eq!(heard_of(&sentences, 1, 24_000), "It is sunny in Rome. Tomorrow it rains…", "half of the second sentence's time");
        assert_eq!(heard_of(&sentences, 0, 0), "", "cut before a word");
        assert_eq!(heard_of(&sentences, 2, 0), "It is sunny in Rome. Tomorrow it rains all day long.");
    }

    /// Reading aloud is got ready only when it can run: with voice's files missing, no engine is started or kept
    /// (DECISIONS V15; a real one is tried in core/dev/voice-read-dictate-trial.sh).
    #[tokio::test]
    async fn nothing_is_got_ready_without_voices_files() {
        let home = crate::testing::TempDir::new("demido-voice-ready");
        let events = Arc::new(EventLog::new(Arc::new(crate::db::Db::memory().unwrap())));
        let voice = Arc::new(Voice::new(home.join("voice"), Some("/nowhere/demido".into()), events));
        assert!(!talk::get_ready(&voice, Some("2181")));
        assert!(voice.speaker.lock().unwrap().is_none());
    }

    #[tokio::test]
    async fn a_file_is_kept_only_when_its_sum_is_its_makers() {
        let home = crate::testing::TempDir::new("demido-voice-download");
        let events = Arc::new(EventLog::new(Arc::new(crate::db::Db::memory().unwrap())));
        let voice = Voice::new(home.join("voice"), None, events.clone());
        // A stand-in for the makers' site: one file, served as it is.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let app = axum::Router::new().route("/vad.onnx", axum::routing::get(|| async { "the model" }));
            axum::serve(listener, app).await.unwrap();
        });
        let url: &'static str = Box::leak(format!("http://{at}/vad.onnx").into_boxed_str());
        let right = "8b2d6c1f6e3a4a6c5b1e9b79f2f0a5d0d9a9f6bd0a0b5d8e0bb7f0e9f9c9b2a1";
        let sum: String = Sha256::digest(b"the model").iter().map(|b| format!("{b:02x}")).collect();
        assert_ne!(sum, right);
        let wrong = File { path: "silero_vad.onnx", url, size: 9, sha256: right };
        assert!(voice.download_these(&[wrong]).await.is_err());
        assert!(!home.join("voice/silero_vad.onnx").exists() && !home.join("voice/silero_vad.onnx.part").exists(), "a file whose sum differs is not kept");
        let sum: &'static str = Box::leak(sum.into_boxed_str());
        let good = File { path: "silero_vad.onnx", url, size: 9, sha256: sum };
        voice.download_these(&[good]).await.unwrap();
        assert_eq!(std::fs::read_to_string(home.join("voice/silero_vad.onnx")).unwrap(), "the model");
        let status = voice.status();
        assert!(!status.ready && status.missing_bytes > 0 && status.problem.is_some(), "the rest is missing, and there is no program here");
        assert!(events.after(0, 50).unwrap().iter().any(|e| e.kind == "voice.download_failed") && events.after(0, 50).unwrap().iter().any(|e| e.kind == "voice.downloaded"));
    }

    /// A stand-in for the makers' site that says what each connection got: the request's `Range`, answered with as much of
    /// `body` as `gives` says for that connection, after which it breaks off, or says nothing more.
    async fn site(body: &'static [u8], gives: Vec<(usize, bool)>) -> (&'static str, Arc<Mutex<Vec<usize>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let heard = asked.clone();
        tokio::spawn(async move {
            let mut silent = Vec::new();
            for (much, then_silent) in gives {
                let (mut line, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(line.read_u8().await.unwrap());
                }
                let request = String::from_utf8(request).unwrap().to_lowercase();
                let from: usize = request.split_once("range: bytes=").and_then(|(_, r)| r.split_once('-')).map_or(0, |(from, _)| from.parse().unwrap());
                heard.lock().unwrap().push(from);
                let rest = &body[from..];
                let head = if from > 0 { "206 Partial Content" } else { "200 OK" };
                line.write_all(format!("HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", rest.len()).as_bytes()).await.unwrap();
                line.write_all(&rest[..much.min(rest.len())]).await.unwrap();
                line.flush().await.unwrap();
                if then_silent {
                    silent.push(line);
                }
            }
            std::future::pending::<()>().await;
        });
        (Box::leak(format!("http://{at}/vad.onnx").into_boxed_str()), asked)
    }

    fn voice_in(home: &Path) -> (Voice, Arc<EventLog>) {
        let events = Arc::new(EventLog::new(Arc::new(crate::db::Db::memory().unwrap())));
        let mut voice = Voice::new(home.join("voice"), None, events.clone());
        voice.tries_again_after = vec![Duration::from_millis(10); 2];
        (voice, events)
    }

    fn vad(url: &'static str, body: &[u8]) -> File {
        let sum: String = Sha256::digest(body).iter().map(|b| format!("{b:02x}")).collect();
        File { path: "silero_vad.onnx", url, size: body.len() as u64, sha256: Box::leak(sum.into_boxed_str()) }
    }

    const MODEL: &[u8] = b"a model that comes in more than one piece";

    /// V18: a line that breaks is tried again by itself, and only what is still missing is asked for.
    #[tokio::test]
    async fn a_download_that_breaks_off_goes_on_from_there() {
        let home = crate::testing::TempDir::new("demido-voice-resumes");
        let (voice, _) = voice_in(&home);
        let (url, asked) = site(MODEL, vec![(10, false), (0, false), (15, false), (100, false)]).await;
        voice.download_these(&[vad(url, MODEL)]).await.unwrap();
        assert_eq!(std::fs::read(home.join("voice/silero_vad.onnx")).unwrap(), MODEL);
        assert_eq!(*asked.lock().unwrap(), [0, 10, 10, 25], "each goes on from where the one before ended");
        assert_eq!(voice.status().downloading, None);
    }

    /// V18: a site that says nothing more holds nothing up: the person can stop it at once, and left alone it is given up
    /// and says why. What came is kept, and counted.
    #[tokio::test]
    async fn a_download_from_a_silent_site_can_be_stopped_and_ends_by_itself() {
        let home = crate::testing::TempDir::new("demido-voice-silent");
        let (mut voice, events) = voice_in(&home);
        let (url, asked) = site(MODEL, vec![(10, true), (5, true), (0, true), (0, true)]).await;
        let file = [vad(url, MODEL)];
        let stops = async {
            while voice.have(&file[0]) < 10 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let hearing = voice.status().parts.remove(0);
            assert_eq!((hearing.id.as_str(), hearing.state.as_str()), ("hearing", "downloading"));
            assert!(matches!(voice.claim(&file), Err(Error::Busy(_))) && matches!(voice.remove("hearing").await, Err(Error::Busy(_))));
            assert!(voice.stop_download());
        };
        let (ended, ()) = tokio::time::timeout(Duration::from_secs(20), async { tokio::join!(voice.download_these(&file), stops) }).await.unwrap();
        assert!(matches!(ended, Err(Error::Stopped(_))), "{ended:?}");
        assert!(!voice.stop_download(), "it is over");
        let hearing = voice.status().parts.remove(0);
        assert_eq!((hearing.state.as_str(), hearing.here, hearing.problem), ("partly", 10, None), "stopped by the person: no problem");
        assert!(events.after(0, 50).unwrap().iter().any(|e| e.kind == "voice.download_stopped"));

        voice.silent_at_most = Duration::from_millis(200);
        let ended = tokio::time::timeout(Duration::from_secs(20), voice.download_these(&file)).await.unwrap();
        assert!(matches!(ended, Err(Error::Net(_))), "{ended:?}");
        assert_eq!(*asked.lock().unwrap(), [0, 10, 15, 15]);
        let hearing = voice.status().parts.remove(0);
        assert_eq!((hearing.state.as_str(), hearing.here), ("partly", 15));
        assert!(hearing.problem.is_some_and(|why| why.contains("silero_vad.onnx")));
    }

    /// V18: a part is removed with all that is left of it, and nothing that is in use.
    #[tokio::test]
    async fn a_part_is_removed_unless_it_is_in_use() {
        let home = crate::testing::TempDir::new("demido-voice-removed");
        let (voice, events) = voice_in(&home);
        let voice = Arc::new(voice);
        let folder = home.join("voice");
        std::fs::create_dir_all(folder.join("voices")).unwrap();
        std::fs::create_dir_all(folder.join(POCKET)).unwrap();
        for v in VOICES {
            std::fs::File::create(folder.join(v.file.path)).unwrap().set_len(v.file.size).unwrap();
        }
        for name in POCKET_FILES {
            std::fs::write(folder.join(POCKET).join(name), "x").unwrap();
        }
        std::fs::write(folder.join("silero_vad.onnx.part"), "half").unwrap();
        let stands = || voice.status().parts.into_iter().map(|p| p.state).collect::<Vec<_>>();
        assert_eq!(stands(), ["partly", "here", "here", "missing"]);
        let talks = voice.in_use();
        assert!(matches!(voice.remove("voices").await, Err(Error::Busy(_))));
        drop(talks);
        voice.remove("voices").await.unwrap();
        assert!(!folder.join("voices").exists());
        assert_eq!(stands(), ["partly", "here", "missing", "missing"]);
        voice.remove("all").await.unwrap();
        assert_eq!(stands(), ["missing"; 4]);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0, "nothing is left of it");
        assert!(matches!(voice.remove("../sessions").await, Err(Error::NotFound(_))));
        assert_eq!(events.after(0, 50).unwrap().iter().filter(|e| e.kind == "voice.removed").count(), 2);
    }

    /// V18: what came whole and could not be unpacked is not downloaded again; and what is no archive is not kept.
    #[tokio::test]
    async fn an_archive_that_is_here_is_only_unpacked() {
        let home = crate::testing::TempDir::new("demido-voice-unpacks");
        let (voice, _) = voice_in(&home);
        let folder = home.join("voice");
        std::fs::create_dir_all(folder.join(POCKET)).unwrap();
        std::fs::write(folder.join(POCKET).join(POCKET_FILES[0]), "half of an earlier try").unwrap();
        let mut tar = tar::Builder::new(bzip2::write::BzEncoder::new(std::fs::File::create(folder.join(POCKET_ARCHIVE)).unwrap(), bzip2::Compression::fast()));
        for name in POCKET_FILES {
            let mut head = tar::Header::new_gnu();
            head.set_size(5);
            head.set_mode(0o644);
            head.set_cksum();
            tar.append_data(&mut head, format!("sherpa-onnx-pocket/{name}"), &b"model"[..]).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
        // Nobody is at this address: asking it would fail.
        let pocket = File { url: "http://127.0.0.1:9/pocket.tar.bz2", ..files_of("speaking").remove(0) };
        voice.download_these(std::slice::from_ref(&pocket)).await.unwrap();
        assert_eq!(voice.status().parts[1].state, "here");
        assert_eq!(std::fs::read_to_string(folder.join(POCKET).join(POCKET_FILES[0])).unwrap(), "model");
        assert!(!folder.join(POCKET_ARCHIVE).exists() && !folder.join(POCKET_NEW).exists());

        voice.remove("speaking").await.unwrap();
        std::fs::write(folder.join(POCKET_ARCHIVE), "no archive").unwrap();
        assert!(voice.download_these(&[pocket]).await.is_err());
        assert!(!folder.join(POCKET_ARCHIVE).exists(), "the next try downloads it anew");
    }
}
