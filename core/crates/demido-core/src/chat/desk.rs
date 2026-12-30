//! Demido's desktop as a model's tools (DECISIONS I42 to I44): who has them, and one use of one. What they do, what is
//! refused and what is told is in `crate::desk`.

use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::Chat;
use crate::desk::{self, Desk, Do, Reader};
use crate::permissions::Level;
use crate::sessions::Session;
use crate::tools;

/// What came of one use.
pub(super) struct Used {
    pub(super) outcome: std::result::Result<String, String>,
    /// What undoing it needs, when it changed something (`Step::undo`).
    pub(super) undo: Option<Value>,
    /// What it gave holds words of others (`Step::outside`).
    pub(super) outside: bool,
}

impl Used {
    fn no(why: impl Into<String>) -> Self {
        Self { outcome: Err(why.into()), undo: None, outside: false }
    }
}

impl Chat {
    /// The same, able to use the windows of Demido the person has open.
    pub fn with_desk(mut self, desk: Arc<Desk>) -> Self {
        self.desk = Some(desk);
        self
    }

    pub(crate) fn desk(&self) -> Option<&Arc<Desk>> {
        self.desk.as_ref()
    }

    /// The window the person asked from, in the answer being written in a session now. It is the answer that has one, not
    /// the session: a bot's message or a schedule's run in the same session has none, and so has no such tools.
    fn asked_at(&self, session: &Session) -> Option<(&Arc<Desk>, String)> {
        let window = self.running_in(&session.id)?.window()?.to_string();
        // A schedule's session is the schedule's, also when the person writes in it.
        if session.schedule_id.is_some() {
            return None;
        }
        // Its browser may have been signed out since, while this waited to be said or is being answered (F40).
        self.desk().filter(|desk| !desk.signed_out(&window)).map(|desk| (desk, window))
    }

    /// Whether the answer being written in a session is to someone at a window of Demido: then it has the desktop's tools.
    pub(super) fn at_a_window(&self, session: &Session) -> bool {
        self.asked_at(session).is_some()
    }

    /// The same of an answer that is not asked for yet, to show what its model would be told.
    pub(super) fn may_be_at_a_window(&self, session: &Session) -> bool {
        session.schedule_id.is_none() && self.desk().is_some_and(|d| d.any())
    }

    /// Uses one of them: the window is asked, and what it answers is put in words for this model.
    pub(super) async fn use_desk(&self, session: &Session, tool: &str, args: &Map<String, Value>) -> Used {
        let Some((desk, window)) = self.asked_at(session) else { return Used::no("nobody is at a window of Demido here, so its windows cannot be used") };
        let what = match tool {
            tools::SEE_DESKTOP => Ok(Do::See),
            tools::ARRANGE_WINDOWS => desk::puts(args).map(|windows| Do::Arrange { windows }),
            _ => desk::change(args),
        };
        let what = match what {
            Ok(what) => what,
            Err(why) => return Used::no(why),
        };
        let done = match desk.ask(&window, &what).await {
            Ok(done) => done,
            Err(why) => return Used::no(why),
        };
        let undo = done.answer.changed.then(|| json!({ "desk": done.id, "window": done.window }));
        match &what {
            Do::See => {
                let (told, outside) = desk::seen(&done.answer, &self.reads_the_desk(session));
                Used { outcome: Ok(told), undo: None, outside }
            }
            Do::Arrange { .. } => Used { outcome: desk::arranged(&done.answer), undo, outside: false },
            _ => Used { outcome: desk::changed(&what, &done.answer), undo, outside: false },
        }
    }

    /// What this session's model may know of what the windows are called: what it could read now without asking.
    pub(super) fn reads_the_desk<'a>(&self, session: &'a Session) -> Reader<'a> {
        let here = crate::providers::split(&session.model).is_none();
        // At Cautious each reading is asked for, and nobody was asked here.
        let reads = here && Level::from(&session.permission).is_some_and(|l| l != Level::Cautious);
        Reader { here, session: &session.id, mail: reads && self.mail_account().is_some(), chats: reads && self.linked().is_some(), web: reads && self.internet() }
    }
}
