//! The person's own mail (DECISIONS Y): reading it, putting it in order, writing and sending it, the people in it.
//! What changes the mailbox, and what sends, is done here on the person's word, in the window.

use crate::email::{
    Account, AccountChange, Away, AwayNow, Deleted, Draft, Folder, In, Layout, MOST_LISTED, Moved, NewAccount, Opened, OutFile, OutMail, Outgoing, Person, Rule, Searched, Servers, Summary,
};

use axum::http::HeaderValue;

use super::*;

/// How long a mail waits before it goes, in which it can be taken back, when the setting is not to be read.
const UNDO_SECONDS: u64 = 10;

/// The person's email accounts, the oldest first. Never a password.
#[utoipa::path(get, path = "/api/v1/email/accounts", tag = "email", responses((status = 200, body = Vec<Account>)))]
pub async fn email_accounts(State(app): State<App>) -> Result<Json<Vec<Account>>> {
    Ok(Json(app.mail.accounts()?))
}

/// Adds an email account, once it has signed in with the password given (for Gmail, an app password). The
/// password is kept in the vault and never given back.
#[utoipa::path(post, path = "/api/v1/email/accounts", tag = "email", request_body = NewAccount, responses((status = 200, body = Account), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub async fn email_account_add(State(app): State<App>, Json(body): Json<NewAccount>) -> Result<Json<Account>> {
    Ok(Json(app.mail.add(body).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct ServersQuery {
    /// What stands after the @ of the address.
    pub of: String,
}

/// The mail servers of an address, found from its domain: from the provider's own page for mail programs, from
/// Thunderbird's list, or by trying the usual names. Only the domain is told to anybody. Nothing found is an answer with
/// nothing in it.
#[utoipa::path(get, path = "/api/v1/email/servers", tag = "email", params(ServersQuery), responses((status = 200, body = Servers), (status = 422, body = Problem)))]
pub async fn email_servers(State(app): State<App>, Query(q): Query<ServersQuery>) -> Result<Json<Servers>> {
    Ok(Json(app.mail.servers(&q.of).await?))
}

/// Changes what an account is called, the person's name and signature on it, whether models use it, or its password.
#[utoipa::path(put, path = "/api/v1/email/accounts/{id}", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = AccountChange, responses((status = 200, body = Account), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn email_account_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<AccountChange>) -> Result<Json<Account>> {
    Ok(Json(app.mail.change_account(&id, &body).await?))
}

/// Deletes an email account, its password and what Demido kept of its mail. The mailbox is not touched.
#[utoipa::path(delete, path = "/api/v1/email/accounts/{id}", tag = "email", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Account), (status = 404, body = Problem)))]
pub async fn email_account_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Account>> {
    Ok(Json(app.mail.remove(&id).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct MailboxQuery {
    /// The mailbox: `INBOX` when left out.
    pub folder: Option<String>,
    /// `true` asks the server for what is new; otherwise what was kept is given.
    pub fresh: Option<bool>,
    /// How many of the newest are listed: 50 when left out. More, to go further back.
    pub many: Option<usize>,
    /// How the mailbox was numbered when the message was listed: one that was numbered again since is said to be, and no
    /// other message is taken for it.
    pub validity: Option<i64>,
}

impl MailboxQuery {
    fn at(&self) -> In<'_> {
        In { folder: self.folder.as_deref().unwrap_or("INBOX"), validity: self.validity }
    }
}

/// The newest messages of a mailbox, the newest first: what was kept, or with `fresh=true` what the server has
/// that is new. Read-only: nothing is marked as read.
#[utoipa::path(get, path = "/api/v1/email/accounts/{id}/messages", tag = "email", params(("id" = String, Path, description = "The account's id"), MailboxQuery), responses((status = 200, body = Vec<Summary>), (status = 502, body = Problem)))]
pub async fn email_messages(State(app): State<App>, Path(id): Path<String>, Query(q): Query<MailboxQuery>) -> Result<Json<Vec<Summary>>> {
    let many = q.many.unwrap_or(MOST_LISTED);
    let folder = q.at().folder;
    Ok(Json(if q.fresh.unwrap_or(false) { app.mail.refresh_back(&id, folder, many).await? } else { app.mail.kept_back(&id, folder, many)? }))
}

/// One message, opened: its text and the names of its files. Fetched once with `BODY.PEEK[]`, which does not mark it read.
#[utoipa::path(get, path = "/api/v1/email/accounts/{id}/messages/{uid}", tag = "email", params(("id" = String, Path, description = "The account's id"), ("uid" = u32, Path, description = "The message's UID"), MailboxQuery), responses((status = 200, body = Opened), (status = 404, body = Problem)))]
pub async fn email_message(State(app): State<App>, Path((id, uid)): Path<(String, u32)>, Query(q): Query<MailboxQuery>) -> Result<Json<Opened>> {
    Ok(Json(app.mail.open_message(&id, q.at(), uid).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LayoutQuery {
    /// `true`: the person asks for the pictures that are on the internet, for this message.
    pub pictures: Option<bool>,
}

/// A message's own layout (HTML), without anything that runs or loads (Y29), to be drawn in `/mail-frame`.
#[utoipa::path(get, path = "/api/v1/email/accounts/{id}/messages/{uid}/layout", tag = "email", params(("id" = String, Path, description = "The account's id"), ("uid" = u32, Path, description = "The message's UID"), MailboxQuery, LayoutQuery), responses((status = 200, body = Layout), (status = 404, body = Problem)))]
pub async fn email_layout(State(app): State<App>, Path((id, uid)): Path<(String, u32)>, Query(q): Query<MailboxQuery>, Query(l): Query<LayoutQuery>) -> Result<Json<Layout>> {
    Ok(Json(app.mail.layout(&id, q.at(), uid, l.pictures.unwrap_or(false)).await?))
}

/// A name as a file is saved by.
fn file_name(name: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_control() || matches!(c, '/' | '\\' | '"' | ':' | '*' | '?' | '<' | '>' | '|') { '_' } else { c }).take(120).collect();
    if safe.trim().is_empty() { "message".into() } else { safe.trim().to_string() }
}

/// Bytes to be saved, never opened in the window: what others sent may be a page with scripts.
fn to_save(name: &str, kind: &str, bytes: Vec<u8>) -> Response {
    let encoded: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_' { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    (
        [
            (header::CONTENT_TYPE, HeaderValue::from_str(kind).unwrap_or(HeaderValue::from_static("application/octet-stream")).to_str().unwrap_or("application/octet-stream").to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename*=UTF-8''{encoded}")),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        ],
        bytes,
    )
        .into_response()
}

/// The whole message as it was sent, for a file (`.eml`) that every mail program opens.
#[utoipa::path(get, path = "/api/v1/email/accounts/{id}/messages/{uid}/source", tag = "email", params(("id" = String, Path, description = "The account's id"), ("uid" = u32, Path, description = "The message's UID"), MailboxQuery), responses((status = 200, description = "The message"), (status = 404, body = Problem)))]
pub async fn email_source(State(app): State<App>, Path((id, uid)): Path<(String, u32)>, Query(q): Query<MailboxQuery>) -> Result<Response> {
    let subject = app.mail.open_message(&id, q.at(), uid).await?.summary.subject;
    let raw = app.mail.whole(&id, q.at(), uid).await?;
    Ok(to_save(&format!("{}.eml", file_name(&subject)), "message/rfc822", raw))
}

/// What became of leaving a mailing list.
#[derive(Serialize, ToSchema)]
pub struct MailLeft {
    /// The list was told, and took it.
    pub done: bool,
    /// Where it is done instead: a page to open, or an address to write to.
    pub page: Option<String>,
    pub mail: Option<String>,
}

/// Leaves the mailing list a message came by: at once where the list offers it (RFC 8058), else how it is done.
#[utoipa::path(post, path = "/api/v1/email/accounts/{id}/messages/{uid}/unsubscribe", tag = "email", params(("id" = String, Path, description = "The account's id"), ("uid" = u32, Path, description = "The message's UID"), MailboxQuery), responses((status = 200, body = MailLeft), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub async fn email_unsubscribe(State(app): State<App>, Path((id, uid)): Path<(String, u32)>, Query(q): Query<MailboxQuery>) -> Result<Json<MailLeft>> {
    let (done, how) = app.mail.leave_list(&id, q.at(), uid).await?;
    Ok(Json(MailLeft { done, page: how.page, mail: how.mail }))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct ThreadQuery {
    /// A message's `thread`.
    pub thread: String,
}

/// The messages of a conversation, in whatever mailbox they are, the oldest first (Y26).
#[utoipa::path(get, path = "/api/v1/email/accounts/{id}/conversation", tag = "email", params(("id" = String, Path, description = "The account's id"), ThreadQuery), responses((status = 200, body = Vec<Summary>)))]
pub async fn email_conversation(State(app): State<App>, Path(id): Path<String>, Query(q): Query<ThreadQuery>) -> Result<Json<Vec<Summary>>> {
    Ok(Json(app.mail.conversation(&id, &q.thread)?))
}

/// What is put off until later, the soonest to come back first (Y25).
#[utoipa::path(get, path = "/api/v1/email/accounts/{id}/snoozed", tag = "email", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Vec<Summary>)))]
pub async fn email_snoozed(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<Summary>>> {
    Ok(Json(app.mail.snoozed(&id)?))
}

/// Takes a message to be sent (Y22). It goes in a few seconds, in which it can be taken back, or at the time it is given.
/// The same `key` again is the same message: it is sent once.
#[utoipa::path(post, path = "/api/v1/email/accounts/{id}/send", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = Outgoing, responses((status = 200, body = OutMail), (status = 422, body = Problem)))]
pub async fn email_send(State(app): State<App>, Path(id): Path<String>, Json(body): Json<Outgoing>) -> Result<Json<OutMail>> {
    let wait = app.settings.value::<String>("email.undoSeconds").ok().and_then(|s| s.parse().ok()).unwrap_or(UNDO_SECONDS);
    Ok(Json(app.mail.put_out(&id, &body, std::time::Duration::from_secs(wait))?))
}

/// What is still to go, or did not get there, of every account.
#[utoipa::path(get, path = "/api/v1/email/outbox", tag = "email", responses((status = 200, body = Vec<OutMail>)))]
pub async fn email_outbox(State(app): State<App>) -> Result<Json<Vec<OutMail>>> {
    Ok(Json(app.mail.outbox()?))
}

/// When a message is to go. `null`: now.
#[derive(Deserialize, ToSchema)]
pub struct MailWhen {
    #[serde(default)]
    pub at: Option<i64>,
}

/// Sends one that waits, or did not go, now or at another time.
#[utoipa::path(post, path = "/api/v1/email/outbox/{id}/send", tag = "email", params(("id" = String, Path, description = "The message's id")), request_body = MailWhen, responses((status = 200, body = OutMail), (status = 422, body = Problem)))]
pub async fn email_out_send(State(app): State<App>, Path(id): Path<String>, Json(body): Json<MailWhen>) -> Result<Json<OutMail>> {
    Ok(Json(app.mail.send_at(&id, body.at)?))
}

/// Takes one back that has not gone: it is a draft again, with its files.
#[utoipa::path(post, path = "/api/v1/email/outbox/{id}/back", tag = "email", params(("id" = String, Path, description = "The message's id")), responses((status = 200, body = Draft), (status = 422, body = Problem)))]
pub async fn email_out_back(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Draft>> {
    Ok(Json(app.mail.take_back(&id)?))
}

/// The person says that one went, of which that was not known.
#[utoipa::path(post, path = "/api/v1/email/outbox/{id}/went", tag = "email", params(("id" = String, Path, description = "The message's id")), responses((status = 200, body = bool), (status = 422, body = Problem)))]
pub async fn email_out_went(State(app): State<App>, Path(id): Path<String>) -> Result<Json<bool>> {
    app.mail.it_went(&id).await?;
    Ok(Json(true))
}

/// An account's mailboxes, the inbox first, with what each is for where the server says (Y9), and how many messages in each
/// are not read. What was kept, or with `fresh=true` as the server has them now.
#[utoipa::path(get, path = "/api/v1/email/accounts/{id}/folders", tag = "email", params(("id" = String, Path, description = "The account's id"), MailboxQuery), responses((status = 200, body = Vec<Folder>), (status = 502, body = Problem)))]
pub async fn email_folders(State(app): State<App>, Path(id): Path<String>, Query(q): Query<MailboxQuery>) -> Result<Json<Vec<Folder>>> {
    let kept = app.mail.folders_kept(&id)?;
    Ok(Json(if q.fresh.unwrap_or(kept.is_empty()) { app.mail.folders(&id).await? } else { kept }))
}

/// A folder to be made, given another name, or emptied.
#[derive(Deserialize, ToSchema)]
pub struct MailFolder {
    /// The folder: the new one's name, or the whole name of one that is there.
    pub name: String,
    /// For a new one: the folder it is made in.
    #[serde(default)]
    pub within: Option<String>,
    /// For one that is renamed: its new name, without those it is in.
    #[serde(default)]
    pub to: Option<String>,
}

/// Makes a folder; on Gmail, a label. Gives its whole name.
#[utoipa::path(post, path = "/api/v1/email/accounts/{id}/folders", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = MailFolder, responses((status = 200, body = String), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub async fn email_folder_make(State(app): State<App>, Path(id): Path<String>, Json(body): Json<MailFolder>) -> Result<Json<String>> {
    Ok(Json(app.mail.make_folder(&id, &body.name, body.within.as_deref()).await?))
}

/// Gives one of the person's own folders another name. Gives its whole new name.
#[utoipa::path(put, path = "/api/v1/email/accounts/{id}/folders", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = MailFolder, responses((status = 200, body = String), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub async fn email_folder_rename(State(app): State<App>, Path(id): Path<String>, Json(body): Json<MailFolder>) -> Result<Json<String>> {
    Ok(Json(app.mail.rename_folder(&id, &body.name, body.to.as_deref().unwrap_or_default()).await?))
}

/// Deletes one of the person's own folders. What is in it goes to the trash first.
#[utoipa::path(post, path = "/api/v1/email/accounts/{id}/folders/delete", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = MailFolder, responses((status = 200, body = bool), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub async fn email_folder_delete(State(app): State<App>, Path(id): Path<String>, Json(body): Json<MailFolder>) -> Result<Json<bool>> {
    app.mail.delete_folder(&id, &body.name).await?;
    Ok(Json(true))
}

/// Empties the trash or the spam, for good. Gives how many messages that were.
#[utoipa::path(post, path = "/api/v1/email/accounts/{id}/folders/empty", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = MailFolder, responses((status = 200, body = usize), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub async fn email_folder_empty(State(app): State<App>, Path(id): Path<String>, Json(body): Json<MailFolder>) -> Result<Json<usize>> {
    Ok(Json(app.mail.empty(&id, &body.name).await?))
}

/// Marks everything in a mailbox as read, also what is not listed.
#[utoipa::path(post, path = "/api/v1/email/accounts/{id}/folders/read", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = MailFolder, responses((status = 200, body = bool), (status = 502, body = Problem)))]
pub async fn email_folder_read(State(app): State<App>, Path(id): Path<String>, Json(body): Json<MailFolder>) -> Result<Json<bool>> {
    app.mail.read_all(&id, &body.name).await?;
    Ok(Json(true))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct MailSearch {
    /// The mailbox. Left out: the inbox.
    pub folder: Option<String>,
    /// What to find: words in any part of a message, and `from:`, `to:`, `subject:`, `before:`, `after:`, `is:unread`,
    /// `is:starred`, `has:file`.
    pub q: String,
    /// In every mailbox of the account but the trash and the spam.
    pub everywhere: Option<bool>,
}

/// Searches a mailbox on the server: the newest messages that hold the words (Y9). A POP3 account has no search there: its
/// mail is read through, as far back as there is time for.
#[utoipa::path(get, path = "/api/v1/email/accounts/{id}/search", tag = "email", params(("id" = String, Path, description = "The account's id"), MailSearch), responses((status = 200, body = Searched), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub async fn email_search(State(app): State<App>, Path(id): Path<String>, Query(q): Query<MailSearch>) -> Result<Json<Searched>> {
    Ok(Json(app.mail.search_far(&id, q.folder.as_deref().unwrap_or("INBOX"), &q.q, q.everywhere.unwrap_or(false)).await?))
}

/// Messages of one mailbox, chosen in the window (Y16), and what is done to them.
#[derive(Deserialize, ToSchema)]
pub struct MailChosen {
    /// The mailbox. Left out: the inbox.
    #[serde(default)]
    pub folder: Option<String>,
    /// How it was numbered when they were listed.
    #[serde(default)]
    pub validity: Option<i64>,
    pub uids: Vec<u32>,
    /// For `flags`: read or unread, starred or not; left out, as it is.
    #[serde(default)]
    pub seen: Option<bool>,
    #[serde(default)]
    pub flagged: Option<bool>,
    /// For `move`: the mailbox they go to, by its name, or by what it is for: `role:archive`, `role:junk`, `role:inbox`.
    #[serde(default)]
    pub to: Option<String>,
    /// For `labels`: Gmail labels to add and to take off.
    #[serde(default)]
    pub add: Vec<String>,
    #[serde(default)]
    pub remove: Vec<String>,
    /// For `snooze`: until when, in milliseconds since 1970; left out, they come back now.
    #[serde(default)]
    pub until: Option<i64>,
}

impl MailChosen {
    fn at(&self) -> In<'_> {
        In { folder: self.folder.as_deref().unwrap_or("INBOX"), validity: self.validity }
    }
}

/// Marks messages read or unread, starred or not, as the person says in the window (Y10, Y16).
#[utoipa::path(post, path = "/api/v1/email/accounts/{id}/chosen/flags", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = MailChosen, responses((status = 200, body = bool), (status = 502, body = Problem)))]
pub async fn email_chosen_flags(State(app): State<App>, Path(id): Path<String>, Json(body): Json<MailChosen>) -> Result<Json<bool>> {
    app.mail.set_flags(&id, body.at(), &body.uids, body.seen, body.flagged).await?;
    Ok(Json(true))
}

/// Moves messages to another mailbox (Y11, Y16). What is given back puts them back (`/email/accounts/{id}/moved/back`).
#[utoipa::path(post, path = "/api/v1/email/accounts/{id}/chosen/move", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = MailChosen, responses((status = 200, body = Moved), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub async fn email_chosen_move(State(app): State<App>, Path(id): Path<String>, Json(body): Json<MailChosen>) -> Result<Json<Moved>> {
    let to = body.to.as_deref().map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| Error::Invalid("Say which mailbox they go to.".into()))?;
    let to = match to.strip_prefix("role:") {
        Some("inbox") => "INBOX".to_string(),
        Some(role) => app.mail.folder_for_or_new(&id, role).await?,
        None => to.to_string(),
    };
    Ok(Json(app.mail.move_message(&id, body.at(), &body.uids, &to).await?))
}

/// Puts messages back to where they were before a move, or before they were deleted into the trash.
#[utoipa::path(post, path = "/api/v1/email/accounts/{id}/moved/back", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = Moved, responses((status = 200, body = Moved), (status = 404, body = Problem), (status = 502, body = Problem)))]
pub async fn email_moved_back(State(app): State<App>, Path(id): Path<String>, Json(body): Json<Moved>) -> Result<Json<Moved>> {
    Ok(Json(app.mail.move_back(&id, &body).await?))
}

/// Deletes messages: into the trash, or from the trash (and on POP3) for good (Y11, Y16).
#[utoipa::path(post, path = "/api/v1/email/accounts/{id}/chosen/delete", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = MailChosen, responses((status = 200, body = Deleted), (status = 502, body = Problem)))]
pub async fn email_chosen_delete(State(app): State<App>, Path(id): Path<String>, Json(body): Json<MailChosen>) -> Result<Json<Deleted>> {
    Ok(Json(app.mail.delete_message(&id, body.at(), &body.uids).await?))
}

/// Adds Gmail labels to messages and takes others off (Y16). Gives the labels they have now.
#[utoipa::path(post, path = "/api/v1/email/accounts/{id}/chosen/labels", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = MailChosen, responses((status = 200, body = Vec<String>), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub async fn email_chosen_labels(State(app): State<App>, Path(id): Path<String>, Json(body): Json<MailChosen>) -> Result<Json<Vec<String>>> {
    Ok(Json(app.mail.set_labels(&id, body.at(), &body.uids, &body.add, &body.remove).await?))
}

/// Puts messages off until later: they leave the list and come back at its top then (Y25). Kept in Demido alone.
#[utoipa::path(post, path = "/api/v1/email/accounts/{id}/chosen/snooze", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = MailChosen, responses((status = 200, body = bool), (status = 422, body = Problem)))]
pub async fn email_chosen_snooze(State(app): State<App>, Path(id): Path<String>, Json(body): Json<MailChosen>) -> Result<Json<bool>> {
    app.mail.snooze(&id, body.at().folder, &body.uids, body.validity, body.until)?;
    Ok(Json(true))
}

/// Help with writing a message (Y16): one of the person's models writes it from their words, or makes what they
/// wrote better. Nothing is sent: the text goes back into the writing window.
#[utoipa::path(post, path = "/api/v1/email/accounts/{id}/help", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = crate::chat::MailHelp, responses((status = 200, body = crate::chat::MailHelped), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub async fn email_help(State(app): State<App>, Path(id): Path<String>, Json(body): Json<crate::chat::MailHelp>) -> Result<Json<crate::chat::MailHelped>> {
    Ok(Json(app.chat.mail_help(&id, &body).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct MailAsk {
    /// What the person asks about the message.
    pub question: String,
    /// The model to ask. Left out: the default one.
    #[serde(default)]
    pub model: Option<String>,
}

/// "Ask Demido about this" (Y16): a session of its own, which the model reads the message in through its mail tool
/// (as someone else's words), and the person's question. Gives the session.
#[utoipa::path(post, path = "/api/v1/email/accounts/{id}/messages/{uid}/ask", tag = "email", params(("id" = String, Path, description = "The account's id"), ("uid" = u32, Path, description = "The message's UID"), MailboxQuery), request_body = MailAsk, responses((status = 200, body = crate::sessions::Session), (status = 422, body = Problem)))]
pub async fn email_ask(State(app): State<App>, Path((id, uid)): Path<(String, u32)>, Query(q): Query<MailboxQuery>, Json(body): Json<MailAsk>) -> Result<Json<crate::sessions::Session>> {
    Ok(Json(app.chat.ask_about_mail(&id, q.at(), uid, &body.question, body.model.as_deref()).await?))
}

/// One of the files that came with a message (Y13), to be saved.
#[utoipa::path(get, path = "/api/v1/email/accounts/{id}/messages/{uid}/files/{n}", tag = "email", params(("id" = String, Path, description = "The account's id"), ("uid" = u32, Path, description = "The message's UID"), ("n" = usize, Path, description = "The file's place among the message's files, from 0"), MailboxQuery), responses((status = 200, description = "The file"), (status = 404, body = Problem)))]
pub async fn email_file(State(app): State<App>, Path((id, uid, n)): Path<(String, u32, usize)>, Query(q): Query<MailboxQuery>) -> Result<Response> {
    let (name, kind, bytes) = app.mail.file(&id, q.at(), uid, n).await?;
    Ok(to_save(&name, &kind, bytes))
}

/// The drafts of an account, the newest first (Y14).
#[utoipa::path(get, path = "/api/v1/email/accounts/{id}/drafts", tag = "email", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Vec<Draft>)))]
pub async fn email_drafts(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<Draft>>> {
    Ok(Json(app.mail.drafts(&id)?))
}

/// Keeps a draft: a new one, or what an earlier one became (Y14), with its files where they are given.
#[utoipa::path(put, path = "/api/v1/email/accounts/{id}/drafts", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = Draft, responses((status = 200, body = Draft)))]
pub async fn email_draft_keep(State(app): State<App>, Path(id): Path<String>, Json(body): Json<Draft>) -> Result<Json<Draft>> {
    Ok(Json(app.mail.keep_draft(&id, &body).await?))
}

/// Throws a draft away.
#[utoipa::path(delete, path = "/api/v1/email/accounts/{id}/drafts/{draft}", tag = "email", params(("id" = String, Path, description = "The account's id"), ("draft" = String, Path, description = "The draft's id")), responses((status = 200, body = bool)))]
pub async fn email_draft_forget(State(app): State<App>, Path((id, draft)): Path<(String, String)>) -> Result<Json<bool>> {
    Ok(Json(app.mail.forget_draft(&id, &draft).await?))
}

/// The files kept with a draft, whole.
#[utoipa::path(get, path = "/api/v1/email/accounts/{id}/drafts/{draft}/files", tag = "email", params(("id" = String, Path, description = "The account's id"), ("draft" = String, Path, description = "The draft's id")), responses((status = 200, body = Vec<OutFile>), (status = 404, body = Problem)))]
pub async fn email_draft_files(State(app): State<App>, Path((id, draft)): Path<(String, String)>) -> Result<Json<Vec<OutFile>>> {
    Ok(Json(app.mail.draft_files(&id, &draft)?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct PeopleQuery {
    /// Words of a name or an address. Left out: everybody.
    pub q: Option<String>,
    /// Only the person's own list.
    pub mine: Option<bool>,
    /// At most so many.
    pub most: Option<usize>,
}

/// The people of the person's mail (Y30): their own list, and those they wrote to or who wrote, by words of a name or an
/// address.
#[utoipa::path(get, path = "/api/v1/email/people", tag = "email", params(PeopleQuery), responses((status = 200, body = Vec<Person>)))]
pub async fn email_people(State(app): State<App>, Query(q): Query<PeopleQuery>) -> Result<Json<Vec<Person>>> {
    Ok(Json(app.mail.people(q.q.as_deref().unwrap_or_default(), q.mine.unwrap_or(false), q.most.unwrap_or(2000))?))
}

/// Someone to keep in the person's own list.
#[derive(Deserialize, ToSchema)]
pub struct MailPerson {
    pub person: Person,
    /// The address they had there, when it changes.
    #[serde(default)]
    pub was: Option<String>,
}

#[utoipa::path(put, path = "/api/v1/email/people", tag = "email", request_body = MailPerson, responses((status = 200, body = Person), (status = 422, body = Problem)))]
pub async fn email_person_keep(State(app): State<App>, Json(body): Json<MailPerson>) -> Result<Json<Person>> {
    Ok(Json(app.mail.keep_person(&body.person, body.was.as_deref())?))
}

/// Takes someone off the person's own list.
#[utoipa::path(delete, path = "/api/v1/email/people/{address}", tag = "email", params(("address" = String, Path, description = "Their address")), responses((status = 200, body = bool)))]
pub async fn email_person_forget(State(app): State<App>, Path(address): Path<String>) -> Result<Json<bool>> {
    app.mail.forget_person(&address)?;
    Ok(Json(true))
}

/// How someone's mail is treated. Only what is given is changed.
#[derive(Deserialize, ToSchema)]
pub struct MailTreated {
    /// Pictures on the internet in it are loaded.
    #[serde(default)]
    pub pictures: Option<bool>,
    /// It goes to the spam folder as it comes.
    #[serde(default)]
    pub blocked: Option<bool>,
}

#[utoipa::path(post, path = "/api/v1/email/people/{address}", tag = "email", params(("address" = String, Path, description = "Their address")), request_body = MailTreated, responses((status = 200, body = Person), (status = 422, body = Problem)))]
pub async fn email_person_treat(State(app): State<App>, Path(address): Path<String>, Json(body): Json<MailTreated>) -> Result<Json<Person>> {
    Ok(Json(app.mail.treat_person(&address, body.pictures, body.blocked)?))
}

/// The person's own list as a file every address book reads (vCard).
#[utoipa::path(get, path = "/api/v1/email/people-file", tag = "email", responses((status = 200, description = "The file")))]
pub async fn email_people_out(State(app): State<App>) -> Result<Response> {
    Ok(to_save("people.vcf", "text/vcard; charset=utf-8", app.mail.give_out_people()?.into_bytes()))
}

/// Takes in the people of such a file. Gives how many.
#[utoipa::path(post, path = "/api/v1/email/people-file", tag = "email", request_body = String, responses((status = 200, body = usize), (status = 422, body = Problem)))]
pub async fn email_people_in(State(app): State<App>, body: String) -> Result<Json<usize>> {
    Ok(Json(app.mail.take_in_people(&body)?))
}

/// What is done with new mail as it comes (Y30), in the order it is gone through.
#[utoipa::path(get, path = "/api/v1/email/rules", tag = "email", responses((status = 200, body = Vec<Rule>)))]
pub async fn email_rules(State(app): State<App>) -> Result<Json<Vec<Rule>>> {
    Ok(Json(app.mail.rules()?))
}

#[utoipa::path(put, path = "/api/v1/email/rules", tag = "email", request_body = Rule, responses((status = 200, body = Rule), (status = 422, body = Problem)))]
pub async fn email_rule_keep(State(app): State<App>, Json(body): Json<Rule>) -> Result<Json<Rule>> {
    Ok(Json(app.mail.keep_rule(&body)?))
}

#[utoipa::path(delete, path = "/api/v1/email/rules/{id}", tag = "email", params(("id" = String, Path, description = "The rule's id")), responses((status = 200, body = bool), (status = 404, body = Problem)))]
pub async fn email_rule_forget(State(app): State<App>, Path(id): Path<String>) -> Result<Json<bool>> {
    app.mail.forget_rule(&id)?;
    Ok(Json(true))
}

/// Goes by a rule with what is in the inbox already. Gives how many messages it was for.
#[utoipa::path(post, path = "/api/v1/email/rules/{id}/now", tag = "email", params(("id" = String, Path, description = "The rule's id")), responses((status = 200, body = usize), (status = 404, body = Problem), (status = 502, body = Problem)))]
pub async fn email_rule_now(State(app): State<App>, Path(id): Path<String>) -> Result<Json<usize>> {
    Ok(Json(app.mail.use_rule_now(&id).await?))
}

/// Whether an account's mail server answers while the person is away (Y32), and what it answers.
#[utoipa::path(get, path = "/api/v1/email/accounts/{id}/away", tag = "email", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = AwayNow), (status = 502, body = Problem)))]
pub async fn email_away(State(app): State<App>, Path(id): Path<String>) -> Result<Json<AwayNow>> {
    Ok(Json(app.mail.away(&id).await?))
}

#[utoipa::path(put, path = "/api/v1/email/accounts/{id}/away", tag = "email", params(("id" = String, Path, description = "The account's id")), request_body = Away, responses((status = 200, body = AwayNow), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub async fn email_away_set(State(app): State<App>, Path(id): Path<String>, Json(body): Json<Away>) -> Result<Json<AwayNow>> {
    Ok(Json(app.mail.set_away(&id, &body).await?))
}

/// The routes of all this, under `/api/v1`.
pub fn routes() -> Router<App> {
    use axum::extract::DefaultBodyLimit;
    // A mail's files come in base64 in it.
    let with_files = || DefaultBodyLimit::max(40_000_000);
    Router::new()
        .route("/email/accounts", get(email_accounts).post(email_account_add))
        .route("/email/servers", get(email_servers))
        .route("/email/accounts/{id}", axum::routing::put(email_account_change).delete(email_account_remove))
        .route("/email/accounts/{id}/messages", get(email_messages))
        .route("/email/accounts/{id}/messages/{uid}", get(email_message))
        .route("/email/accounts/{id}/messages/{uid}/layout", get(email_layout))
        .route("/email/accounts/{id}/messages/{uid}/source", get(email_source))
        .route("/email/accounts/{id}/messages/{uid}/unsubscribe", post(email_unsubscribe))
        .route("/email/accounts/{id}/messages/{uid}/files/{n}", get(email_file))
        .route("/email/accounts/{id}/messages/{uid}/ask", post(email_ask))
        .route("/email/accounts/{id}/conversation", get(email_conversation))
        .route("/email/accounts/{id}/snoozed", get(email_snoozed))
        .route("/email/accounts/{id}/folders", get(email_folders).post(email_folder_make).put(email_folder_rename))
        .route("/email/accounts/{id}/folders/delete", post(email_folder_delete))
        .route("/email/accounts/{id}/folders/empty", post(email_folder_empty))
        .route("/email/accounts/{id}/folders/read", post(email_folder_read))
        .route("/email/accounts/{id}/search", get(email_search))
        .route("/email/accounts/{id}/chosen/flags", post(email_chosen_flags))
        .route("/email/accounts/{id}/chosen/move", post(email_chosen_move))
        .route("/email/accounts/{id}/chosen/delete", post(email_chosen_delete))
        .route("/email/accounts/{id}/chosen/labels", post(email_chosen_labels))
        .route("/email/accounts/{id}/chosen/snooze", post(email_chosen_snooze))
        .route("/email/accounts/{id}/moved/back", post(email_moved_back))
        .route("/email/accounts/{id}/help", post(email_help))
        .route("/email/accounts/{id}/drafts", get(email_drafts).put(email_draft_keep).layer(with_files()))
        .route("/email/accounts/{id}/drafts/{draft}", axum::routing::delete(email_draft_forget))
        .route("/email/accounts/{id}/drafts/{draft}/files", get(email_draft_files))
        .route("/email/accounts/{id}/send", post(email_send).layer(with_files()))
        .route("/email/accounts/{id}/away", get(email_away).put(email_away_set))
        .route("/email/outbox", get(email_outbox))
        .route("/email/outbox/{id}/send", post(email_out_send))
        .route("/email/outbox/{id}/back", post(email_out_back))
        .route("/email/outbox/{id}/went", post(email_out_went))
        .route("/email/people", get(email_people).put(email_person_keep))
        .route("/email/people/{address}", post(email_person_treat).delete(email_person_forget))
        .route("/email/people-file", get(email_people_out).post(email_people_in))
        .route("/email/rules", get(email_rules).put(email_rule_keep))
        .route("/email/rules/{id}", axum::routing::delete(email_rule_forget))
        .route("/email/rules/{id}/now", post(email_rule_now))
}
