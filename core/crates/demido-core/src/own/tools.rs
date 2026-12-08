//! What builds the person's own window (DECISIONS I18): Node.js, from nodejs.org, checked against the SHA-256 it
//! publishes (`SHASUMS256.txt`); pnpm, the version the window's source names (`packageManager`), from its GitHub
//! release, checked against the SHA-256 GitHub gives for it. Both are Demido's own copies, kept beside the person's copy
//! of the source (`own/tools/`), where the build's sandbox can see them; never ones installed on the system.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde_json::Value;

use crate::runtime::RemoteFile;
use crate::{Error, Result};

/// This computer as Node and pnpm name it: Node's, pnpm's, and how their archives end.
fn platform() -> Option<(&'static str, &'static str, &'static str)> {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    Some(match (std::env::consts::OS, arch) {
        ("linux", "x64") => ("linux-x64", "linux-x64", "tar.gz"),
        ("linux", "arm64") => ("linux-arm64", "linux-arm64", "tar.gz"),
        ("macos", "x64") => ("darwin-x64", "darwin-x64", "tar.gz"),
        ("macos", "arm64") => ("darwin-arm64", "darwin-arm64", "tar.gz"),
        ("windows", "x64") => ("win-x64", "win32-x64", "zip"),
        ("windows", "arm64") => ("win-arm64", "win32-arm64", "zip"),
        _ => return None,
    })
}

/// Where the tools are, once there.
pub struct Tools {
    pub node: PathBuf,
    pub pnpm: PathBuf,
    pub node_version: String,
    pub pnpm_version: String,
}

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.file_name().is_some_and(|n| n == name) {
                return Some(p);
            }
        }
    }
    None
}

fn node_file() -> &'static str {
    if cfg!(windows) { "node.exe" } else { "node" }
}
fn pnpm_file() -> &'static str {
    if cfg!(windows) { "pnpm.exe" } else { "pnpm" }
}

/// The tools kept in `dir`, if both are there: `node-<version>/` and `pnpm-<version>/`.
pub fn kept(dir: &Path) -> Option<Tools> {
    let mut node = None;
    let mut pnpm = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Some(v) = name.strip_prefix("node-") {
            node = node.or_else(|| find(&e.path(), node_file()).filter(|p| p.parent().is_some_and(|b| b.ends_with("bin") || cfg!(windows))).map(|p| (p, v.to_string())));
        } else if let Some(v) = name.strip_prefix("pnpm-") {
            pnpm = pnpm.or_else(|| find(&e.path(), pnpm_file()).map(|p| (p, v.to_string())));
        }
    }
    let ((node, node_version), (pnpm, pnpm_version)) = (node?, pnpm?);
    Some(Tools { node, pnpm, node_version, pnpm_version })
}

/// The newest release of Node.js that is not a test one, and its archive for this computer, with its SHA-256.
async fn node_latest(http: &reqwest::Client) -> Result<(String, RemoteFile)> {
    let (node_platform, _, ext) = platform().ok_or_else(|| Error::Invalid("Node.js is not offered for this computer.".into()))?;
    let index: Vec<Value> =
        http.get("https://nodejs.org/dist/index.json").send().await.map_err(|e| Error::Net(format!("nodejs.org did not answer: {e}")))?.json().await.map_err(|e| Error::Net(e.to_string()))?;
    let version = index.iter().filter_map(|r| r["version"].as_str()).find(|v| !v.contains('-')).ok_or_else(|| Error::Net("nodejs.org lists no release.".into()))?.to_string();
    let name = format!("node-{version}-{node_platform}.{ext}");
    let sums = http.get(format!("https://nodejs.org/dist/{version}/SHASUMS256.txt")).send().await.map_err(|e| Error::Net(e.to_string()))?.text().await.map_err(|e| Error::Net(e.to_string()))?;
    let sha256 = sums.lines().find(|l| l.split_whitespace().nth(1) == Some(name.as_str())).and_then(|l| l.split_whitespace().next()).map(str::to_string);
    let sha256 = sha256.ok_or_else(|| Error::Net(format!("nodejs.org lists no SHA-256 for {name}.")))?;
    Ok((version.clone(), RemoteFile { url: format!("https://nodejs.org/dist/{version}/{name}"), name, size: 0, sha256: Some(sha256) }))
}

/// pnpm's archive of a version for this computer, with the SHA-256 GitHub gives for it.
async fn pnpm_at(http: &reqwest::Client, version: &str) -> Result<RemoteFile> {
    let (_, pnpm_platform, ext) = platform().ok_or_else(|| Error::Invalid("pnpm is not offered for this computer.".into()))?;
    let name = format!("pnpm-{pnpm_platform}.{ext}");
    let release: Value = http
        .get(format!("https://api.github.com/repos/pnpm/pnpm/releases/tags/v{version}"))
        .header("accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| Error::Net(format!("GitHub did not answer: {e}")))?
        .json()
        .await
        .map_err(|e| Error::Net(e.to_string()))?;
    let asset = release["assets"].as_array().into_iter().flatten().find(|a| a["name"] == name.as_str()).ok_or_else(|| Error::Net(format!("pnpm {version} has no {name}.")))?;
    let sha256 = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(str::to_string).ok_or_else(|| Error::Net(format!("GitHub gives no SHA-256 for {name}.")))?;
    Ok(RemoteFile { name, url: asset["browser_download_url"].as_str().unwrap_or_default().to_string(), size: asset["size"].as_u64().unwrap_or(0), sha256: Some(sha256) })
}

/// Downloads what is missing into `dir`: Node's newest release, and pnpm at `pnpm_version`. Each archive is checked
/// before it is unpacked, and thrown away after.
pub async fn ensure(dir: &Path, pnpm_version: &str, stop: &AtomicBool, mut progress: impl FnMut(&str, u64)) -> Result<Tools> {
    if let Some(t) = kept(dir).filter(|t| t.pnpm_version == pnpm_version) {
        return Ok(t);
    }
    std::fs::create_dir_all(dir)?;
    let http = reqwest::Client::builder().user_agent(crate::web::name()).connect_timeout(std::time::Duration::from_secs(20)).build().map_err(|e| Error::Other(e.to_string()))?;
    let have_node = kept_node(dir);
    if have_node.is_none() {
        let (version, file) = node_latest(&http).await?;
        let archive = dir.join(&file.name);
        crate::runtime::fetch::download(&http, &file, &archive, stop, |n| progress(&format!("Node.js {version}"), n)).await?;
        crate::runtime::unpack::unpack(&archive, &dir.join(format!("node-{version}")), stop)?;
        let _ = std::fs::remove_file(&archive);
    }
    let pnpm_dir = dir.join(format!("pnpm-{pnpm_version}"));
    if find(&pnpm_dir, pnpm_file()).is_none() {
        let file = pnpm_at(&http, pnpm_version).await?;
        let archive = dir.join(&file.name);
        crate::runtime::fetch::download(&http, &file, &archive, stop, |n| progress(&format!("pnpm {pnpm_version}"), n)).await?;
        crate::runtime::unpack::unpack(&archive, &pnpm_dir, stop)?;
        let _ = std::fs::remove_file(&archive);
    }
    // Only the pnpm asked for is kept beside Node.
    for e in std::fs::read_dir(dir)?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("pnpm-") && name != format!("pnpm-{pnpm_version}") {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    kept(dir).ok_or_else(|| Error::Other("Node.js or pnpm was downloaded, but is not where Demido looks for it.".into()))
}

fn kept_node(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find(|e| e.file_name().to_string_lossy().starts_with("node-")).and_then(|e| find(&e.path(), node_file()))
}

/// The pnpm version a source names (`"packageManager": "pnpm@12.21.0"`).
pub fn pnpm_named(package_json: &Path) -> Option<String> {
    let v: Value = serde_json::from_slice(&std::fs::read(package_json).ok()?).ok()?;
    v["packageManager"].as_str()?.strip_prefix("pnpm@").map(|s| s.split('+').next().unwrap_or(s).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pnpm_a_source_names_is_read_and_kept_tools_are_found() {
        let home = crate::testing::TempDir::new("demido-own-tools");
        std::fs::write(home.join("package.json"), r#"{"packageManager": "pnpm@12.21.0+sha512.abc"}"#).unwrap();
        assert_eq!(pnpm_named(&home.join("package.json")).as_deref(), Some("12.21.0"));
        assert!(kept(&home).is_none());
        let bin = home.join("node-v26.1.0/node-v26.1.0-linux-x64/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(node_file()), b"").unwrap();
        std::fs::create_dir_all(home.join("pnpm-12.21.0")).unwrap();
        std::fs::write(home.join("pnpm-12.21.0").join(pnpm_file()), b"").unwrap();
        let t = kept(&home).unwrap();
        assert_eq!((t.node_version.as_str(), t.pnpm_version.as_str()), ("v26.1.0", "12.21.0"));
    }
}
