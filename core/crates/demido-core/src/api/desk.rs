//! What the desktop shows without any window open (DECISIONS I27, I28): what Demido is doing now, what waits for the
//! person, and what they were last at. Read from what the core has already: nothing is asked of a mail server or a
//! chat service for it.
//!
//! And the windows of Demido that are open, which say so here and answer what a model asks of the desktop (I42).

use std::collections::BTreeMap;

use super::*;

/// The most of each list the desktop is given: it shows a few, and says how many there are.
const MOST: usize = 12;

/// A session being answered now.
#[derive(Serialize, utoipa::ToSchema)]
pub struct Working {
    pub session: String,
    pub title: String,
    pub model: String,
    /// It waits for the person rather than works: a use of a tool, or a plan, asked about.
    pub waits: bool,
}

/// Something that waits for the person.
#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = DeskNeed)]
pub struct Need {
    /// `permission`, `plan`, `mail` or `chat`.
    pub kind: String,
    /// The session, the mail account, or the chat's account.
    pub of: String,
    /// The chat, for `chat`; its service is in `service`.
    pub chat: Option<String>,
    pub service: Option<String>,
    /// The account a mail or a chat is in, as the person knows it: two chats of the same name are told apart by it.
    pub account: Option<String>,
    /// The newest message of a `mail`: its folder and its number there.
    pub folder: Option<String>,
    pub uid: Option<u32>,
    pub title: String,
    pub text: String,
    /// How many: the messages unread. 1 for a question.
    pub count: i64,
    pub at: i64,
}

/// Something to go on with: a session spoken in lately.
#[derive(Serialize, utoipa::ToSchema)]
pub struct Recent {
    pub session: String,
    pub title: String,
    pub at: i64,
    pub answering: bool,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct DeskNow {
    pub working: Vec<Working>,
    /// Questions first, the longest waiting first; then mail and chats, the newest first.
    pub needs: Vec<Need>,
    /// How many wait in all, when more do than are given.
    pub needs_in_all: usize,
    /// What is not read, for the marks on the apps: `mail`, and each chat service by its name.
    pub unread: BTreeMap<String, i64>,
    pub recent: Vec<Recent>,
}

/// Who a mail is from, as a person says it: `Anna Keller` of `Anna Keller <anna@mail.example>`.
fn name_of(from: &str) -> String {
    match from.split_once('<') {
        Some((name, _)) if !name.trim().trim_matches('"').is_empty() => name.trim().trim_matches('"').to_string(),
        _ => from.trim().trim_matches(['<', '>']).to_string(),
    }
}

/// What an account is called beside the others of its service: its name there, or its number or username where two have
/// the same name.
fn account_name(one: &crate::linked::Account, all: &[crate::linked::Account]) -> String {
    let same = all.iter().filter(|a| a.service == one.service && a.name.trim() == one.name.trim()).count() > 1;
    let (name, handle) = (one.name.trim(), one.handle.trim());
    if name.is_empty() || (same && !handle.is_empty()) { handle.to_string() } else { name.to_string() }
}

/// What Demido is doing now, what waits for the person, and what they were last at.
#[utoipa::path(get, path = "/api/v1/desk", tag = "window", responses((status = 200, body = DeskNow)))]
pub(super) async fn desk_now(State(app): State<App>) -> Result<Json<DeskNow>> {
    let sessions = app.sessions.list()?;
    let mut working = Vec::new();
    let mut asked = Vec::new();
    for s in &sessions {
        let question = app.chat.waiting_for(&s.id);
        let plan = app.chat.plan_waiting(&s.id);
        if app.chat.answering(&s.id) {
            working.push(Working { session: s.id.clone(), title: s.title.clone(), model: s.model.clone(), waits: question.is_some() || plan.is_some() });
        }
        let need = |kind: &str, text: String, at: i64| Need {
            kind: kind.into(),
            of: s.id.clone(),
            chat: None,
            service: None,
            account: None,
            folder: None,
            uid: None,
            title: s.title.clone(),
            text,
            count: 1,
            at,
        };
        if let Some(q) = question {
            asked.push(need("permission", q.what, q.asked_at));
        }
        if let Some(p) = plan {
            asked.push(need("plan", format!("A plan of {} steps waits for your yes", p.steps.len()), p.asked_at));
        }
    }
    asked.sort_by_key(|n| n.at);
    let mut news = Vec::new();
    let mut unread = BTreeMap::new();
    let mailboxes: BTreeMap<_, _> = app.mail.accounts()?.into_iter().map(|a| (a.id, a.address)).collect();
    for u in app.mail.unseen()? {
        *unread.entry("mail".to_string()).or_insert(0) += u.count;
        // What is not read is further back than the list goes: counted, and nothing newer to show.
        let Some(newest) = u.newest else { continue };
        news.push(Need {
            kind: "mail".into(),
            account: mailboxes.get(&u.account).cloned(),
            of: u.account,
            chat: None,
            service: None,
            folder: Some(newest.folder),
            uid: Some(newest.uid),
            title: name_of(&newest.from),
            text: crate::email::titled(&newest.subject),
            count: u.count,
            at: newest.at,
        });
    }
    let now = crate::now_ms();
    let linked = app.linked.all()?;
    for account in &linked {
        for c in app.linked.chats(&account.id)? {
            // Muted and archived chats are quiet here, as they are in the services' own apps.
            let quiet = c.archived || c.muted_until == -1 || c.muted_until > now;
            if c.unread > 0 && !quiet {
                *unread.entry(account.service.clone()).or_insert(0) += c.unread;
                news.push(Need {
                    kind: "chat".into(),
                    of: account.id.clone(),
                    chat: Some(c.id),
                    service: Some(account.service.clone()),
                    account: Some(account_name(account, &linked)),
                    folder: None,
                    uid: None,
                    title: c.name,
                    text: c.last_text,
                    count: c.unread,
                    at: c.last_at.unwrap_or(0),
                });
            }
        }
    }
    news.sort_by_key(|n| std::cmp::Reverse(n.at));
    asked.extend(news);
    let needs_in_all = asked.len();
    asked.truncate(MOST);
    let recent =
        sessions.iter().filter(|s| s.messages > 0).take(MOST).map(|s| Recent { session: s.id.clone(), title: s.title.clone(), at: s.updated_at, answering: app.chat.answering(&s.id) }).collect();
    Ok(Json(DeskNow { working, needs: asked, needs_in_all, unread, recent }))
}

/// What a request about the desktop is told when it does not come from a window.
fn no_window() -> Error {
    Error::Invalid("Only a window of Demido can say this of itself.".into())
}

/// The person uses this window of Demido now: a model arranges the one it was asked from, or else the one used last.
#[utoipa::path(put, path = "/api/v1/desk/window", tag = "window", responses((status = 204), (status = 422, body = Problem)))]
pub(super) async fn desk_used(State(app): State<App>, at: FromWindow) -> Result<StatusCode> {
    app.desk.used(window_of(&at).ok_or_else(no_window)?);
    Ok(StatusCode::NO_CONTENT)
}

/// This window of Demido is closing, or being loaded again.
#[utoipa::path(delete, path = "/api/v1/desk/window", tag = "window", responses((status = 204), (status = 422, body = Problem)))]
pub(super) async fn desk_gone(State(app): State<App>, at: FromWindow) -> Result<StatusCode> {
    app.desk.gone(window_of(&at).ok_or_else(no_window)?);
    Ok(StatusCode::NO_CONTENT)
}

/// What a window did, or shows, of what a model asked of the desktop (`desk.asked`). 404 when it came too late: the
/// window then puts back what it did.
#[utoipa::path(post, path = "/api/v1/desk/asked/{id}", tag = "window", params(("id" = String, Path, description = "What was asked, by its id")), request_body = crate::desk::Answer, responses((status = 204), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub(super) async fn desk_answered(State(app): State<App>, at: FromWindow, Path(id): Path<String>, Json(body): Json<crate::desk::Answer>) -> Result<StatusCode> {
    app.desk.answered(window_of(&at).ok_or_else(no_window)?, &id, body)?;
    Ok(StatusCode::NO_CONTENT)
}

fn notices(app: &App) -> crate::notices::Notices {
    crate::notices::Notices::new(app.events.clone(), app.sessions.clone(), app.chat.clone(), app.linked.clone())
}

/// What Demido told the person lately, and where each leads (DECISIONS I48).
#[utoipa::path(get, path = "/api/v1/notices", tag = "window", responses((status = 200, body = crate::notices::NoticesNow)))]
pub(super) async fn notices_now(State(app): State<App>) -> Result<Json<crate::notices::NoticesNow>> {
    Ok(Json(notices(&app).now()?))
}

/// Says what was seen, clears the list or takes one off it, or silences what is to come for a while.
#[utoipa::path(put, path = "/api/v1/notices", tag = "window", request_body = crate::notices::NoticesChange, responses((status = 200, body = crate::notices::NoticesNow), (status = 422, body = Problem)))]
pub(super) async fn notices_change(State(app): State<App>, Json(body): Json<crate::notices::NoticesChange>) -> Result<Json<crate::notices::NoticesNow>> {
    Ok(Json(notices(&app).change(&body)?))
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_account_is_told_apart_from_one_of_the_same_name() {
        let account = |id: &str, service: &str, name: &str, handle: &str| -> crate::linked::Account {
            serde_json::from_value(serde_json::json!({ "id": id, "service": service, "name": name, "handle": handle, "state": "linked", "step": null, "running": true, "problem": null, "secret": null, "send_read": true, "created_at": 0 })).unwrap()
        };
        let all = [account("a", "telegram", "Mira", "@mira"), account("b", "telegram", "Mira", "@mira_work"), account("c", "whatsapp", "Mira", "+39 1"), account("d", "discord", " ", "mira.d")];
        assert_eq!(all.iter().map(|a| super::account_name(a, &all)).collect::<Vec<_>>(), ["@mira", "@mira_work", "Mira", "mira.d"]);
    }

    #[test]
    fn a_sender_is_shown_by_name() {
        for (from, name) in
            [("Anna Keller <anna@mail.example>", "Anna Keller"), ("\"Keller, Anna\" <a@mail.example>", "Keller, Anna"), ("<a@mail.example>", "a@mail.example"), ("a@mail.example", "a@mail.example")]
        {
            assert_eq!(super::name_of(from), name, "{from}");
        }
    }
}
