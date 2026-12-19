//! Tools looked at by a model before they are installed or updated, and updated by themselves when the person turned
//! that on (brief 4.12; DECISIONS C20, C21; research note 66).

use std::sync::atomic::AtomicBool;

use serde_json::json;

use super::Chat;
use super::apps::Apart;
use crate::Result;
use crate::packages::{Manifest, Opened, audit as tool_audit};
use crate::themes::audit::{self, Audit};

/// How often tools with updates are looked at, when they update by themselves.
pub const UPDATES_EVERY: std::time::Duration = std::time::Duration::from_secs(6 * 3600);

/// How long after the server starts tools are first looked at for updates, and then how often. A development build
/// can shorten both to a few seconds (`DEMIDO_DEV_TOOL_UPDATES=SECONDS`, `core/dev/tool-list-trial.sh`); a release
/// build has no such switch.
pub fn update_times() -> (std::time::Duration, std::time::Duration) {
    #[cfg(debug_assertions)]
    if let Some(s) = std::env::var("DEMIDO_DEV_TOOL_UPDATES").ok().and_then(|v| v.parse::<u64>().ok()).filter(|s| *s > 0) {
        tracing::warn!("Development build: tools are looked at for updates every {s} seconds.");
        return (std::time::Duration::from_secs(s), std::time::Duration::from_secs(s));
    }
    // Not at once: Demido has just started, and the person may be about to use it.
    (std::time::Duration::from_secs(600), UPDATES_EVERY)
}

/// Whether version `a` is newer than `b`: numbers compared part by part ("1.10.0" after "1.9.2"), and anything after
/// a `-` (a pre-release) before the same version without one.
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| {
        let (main, pre) = v.trim().trim_start_matches('v').split_once('-').map_or((v.trim().trim_start_matches('v'), false), |(m, _)| (m, true));
        (main.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>(), !pre)
    };
    let (mut x, xr) = parts(a);
    let (mut y, yr) = parts(b);
    let n = x.len().max(y.len());
    x.resize(n, 0);
    y.resize(n, 0);
    (x, xr) > (y, yr)
}

impl Chat {
    /// The model the person chose to look at every tool before it is installed or updated (`tools.audit`), if any.
    pub fn tools_auditor(&self) -> Option<String> {
        self.settings.value::<String>("tools.audit").ok().map(|m| m.trim().to_string()).filter(|m| !m.is_empty())
    }

    /// A tool looked at: by Demido's code always, and by `model` when one is given.
    pub(crate) async fn audit_tool(&self, model: Option<&str>, opened: &Opened, before: Option<(&Manifest, &str)>, stop: &AtomicBool) -> Result<Audit> {
        let demido = tool_audit::looked_at(opened, before);
        let Some(model) = model else {
            return Ok(Audit { verdict: String::new(), summary: String::new(), findings: Vec::new(), demido, model: None });
        };
        let reply = self.apart(Apart { model, account: None, session: None }, tool_audit::messages(opened, before, &demido), audit::AT_MOST, Some(audit::shape()), stop).await?;
        let looked = audit::read(&reply, demido, model);
        let _ = self.events.append("tool.audited", Some(&opened.manifest.name), json!({ "version": opened.manifest.version, "model": model, "verdict": looked.verdict }));
        Ok(looked)
    }

    /// Tools that update by themselves (`tools.auto_update`, off unless the person turns it on): each announced newer
    /// version is installed when it is signed by the same publisher, asks for nothing more, and, when the person chose
    /// a model to audit tools, that model found it fine and Demido's code found nothing serious. Anything else is held
    /// for the person, and the log says why.
    pub async fn update_tools_by_themselves(&self) {
        if !self.settings.value::<bool>("tools.auto_update").unwrap_or(false) {
            return;
        }
        let Some(packages) = self.packages().cloned() else { return };
        for tool in packages.all().into_iter().filter(|t| t.manifest.updates.is_some()) {
            let name = tool.manifest.name.clone();
            // Only what is announced first: a version already held, or not newer, is not downloaded again.
            let latest = match packages.latest(&name, self.web()).await {
                Ok(latest) => latest,
                Err(e) => {
                    tracing::info!("{name}'s updates could not be looked at: {e}");
                    continue;
                }
            };
            if !newer(&latest.version, &tool.manifest.version) || packages.was_held(&name, &latest.version) {
                continue;
            }
            let (archive, signature, checked) = match packages.announced_at(&name, &latest, self.web()).await {
                Ok(got) => got,
                Err(e) => {
                    tracing::info!("{name}'s updates could not be looked at: {e}");
                    continue;
                }
            };
            if !newer(&checked.manifest.version, &tool.manifest.version) {
                continue;
            }
            let version = latest.version.clone();
            let held = |why: String| {
                if packages.hold(&name, &version) {
                    let _ = self.events.append("tool.update_held", Some(&name), json!({ "version": version, "why": why }));
                }
            };
            if !checked.asks_more.is_empty() {
                held(format!("version {} asks for more ({}): it needs your yes", checked.manifest.version, checked.asks_more.join(", ")));
                continue;
            }
            if let Some(model) = self.tools_auditor() {
                let Ok((opened, before)) = packages.looked_at(&archive) else { continue };
                let looked = match self.audit_tool(Some(&model), &opened, before.as_ref().map(|(m, g)| (m, g.as_str())), &AtomicBool::new(false)).await {
                    Ok(looked) => looked,
                    Err(e) => {
                        held(format!("{model} could not look at version {}: {e}", checked.manifest.version));
                        continue;
                    }
                };
                if looked.verdict != "fine" || looked.serious() {
                    held(format!("{model} found version {} {}: {}", checked.manifest.version, if looked.verdict.is_empty() { "unclear" } else { &looked.verdict }, looked.summary));
                    continue;
                }
                packages.audited(&archive);
            }
            let p = packages.clone();
            match tokio::task::spawn_blocking(move || p.install(&archive, &signature, true)).await {
                Ok(Ok(done)) => {
                    let _ = self.events.append("tool.updated", Some(&name), json!({ "from": tool.manifest.version, "to": done.manifest.version, "by_itself": true }));
                }
                Ok(Err(e)) => held(e.to_string()),
                Err(e) => held(e.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions_are_compared_part_by_part() {
        use super::newer;
        assert!(newer("1.10.0", "1.9.2"));
        assert!(newer("2.0", "1.99.99"));
        assert!(!newer("1.0.0", "1.0.0"));
        assert!(!newer("1.0.0", "1.0.1"));
        assert!(newer("1.0.0", "1.0.0-rc.1"));
        assert!(!newer("1.0.0-rc.2", "1.0.0"));
    }
}
