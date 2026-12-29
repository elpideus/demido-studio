//! What the desktop shows without any window open (DECISIONS I27, I28): what Demido is doing now, what waits for the
//! person, and what they were last at. Read from what the core has already: nothing is asked of a mail server or a
//! chat service for it.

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
        let need = |kind: &str, text: String, at: i64| Need { kind: kind.into(), of: s.id.clone(), chat: None, service: None, title: s.title.clone(), text, count: 1, at };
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
    for u in app.mail.unseen()? {
        *unread.entry("mail".to_string()).or_insert(0) += u.count;
        news.push(Need { kind: "mail".into(), of: u.account, chat: None, service: None, title: name_of(&u.from), text: u.subject, count: u.count, at: u.at });
    }
    let now = crate::now_ms();
    for account in app.linked.all()? {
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_sender_is_shown_by_name() {
        for (from, name) in
            [("Anna Keller <anna@mail.example>", "Anna Keller"), ("\"Keller, Anna\" <a@mail.example>", "Keller, Anna"), ("<a@mail.example>", "a@mail.example"), ("a@mail.example", "a@mail.example")]
        {
            assert_eq!(super::name_of(from), name, "{from}");
        }
    }
}
