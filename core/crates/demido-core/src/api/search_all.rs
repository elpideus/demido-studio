//! One search across all of Demido, over the API (DECISIONS I38; `crate::search_all`).

use super::*;
use crate::search_all::{Answer, Everything};

#[derive(Deserialize, utoipa::IntoParams)]
pub struct Asked {
    /// Words that must all be there, `"a phrase"`, `-word` for one that must not. Capitals and accents do not matter.
    pub q: String,
    /// Only these, with commas between: `sessions`, `chats`, `mail`, `notes`, `files`, `models`, `characters`,
    /// `schedules`, `tools`, `apps`, `pages`. Left out: all of them.
    #[serde(default)]
    pub kinds: Option<String>,
    /// What is in them too: what was said, the mail, the notes' lines, the files' names. Left out: only what things are
    /// called, which is there at once.
    #[serde(default)]
    pub deep: bool,
    /// The most of each kind. Left out: 5; at most 100.
    #[serde(default)]
    pub most: Option<usize>,
}

/// What Demido keeps that answers to some words, the best first. A part that is slow or broken is named, and holds up
/// none of the others; a request that is given up is stopped.
#[utoipa::path(get, path = "/api/v1/search", tag = "window", params(Asked), responses((status = 200, body = Answer), (status = 422, body = Problem)))]
pub(super) async fn search_all(State(app): State<App>, Query(q): Query<Asked>) -> Result<Json<Answer>> {
    let all = Everything {
        sessions: app.sessions,
        linked: app.linked,
        mail: app.mail,
        vaults: app.vaults,
        engine: app.engine,
        characters: app.characters,
        schedules: app.scheduler,
        packages: app.packages,
        apps: app.apps,
        pages: app.browser.kept().cloned(),
    };
    let only: Option<Vec<&str>> = q.kinds.as_deref().map(|k| k.split(',').map(str::trim).filter(|k| !k.is_empty()).collect());
    Ok(Json(all.search(&q.q, only.as_deref(), q.deep, q.most.unwrap_or(5).clamp(1, 100)).await?))
}
