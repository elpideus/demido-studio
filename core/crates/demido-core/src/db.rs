//! The one SQLite file.
//!
//! WAL mode, so the command line can read while the server writes. Migrations are numbered and only ever
//! added to: the file remembers how many it has had (`user_version`).
//!
//! What a person has in it is never put at risk by a new version (DECISIONS F39): before a file is changed it is
//! copied beside itself, checked, or it is not changed; a file changed by a newer Demido than this one is left as it
//! is; and an older Demido can be given its copy back, with what the newer one wrote kept beside.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior};

use crate::{Error, Result, files};

/// How many of the copies made before a change are kept: the newest.
pub const COPIES_KEPT: usize = 2;
/// What must stay free on the disk beside a copy.
const SPARE: u64 = 64 * 1024 * 1024;

/// Each entry runs once, in order. Never edit one that has shipped: add a new one.
const MIGRATIONS: &[&str] = &[
    // 1: settings that differ from their default, and the log of what happened
    "CREATE TABLE settings (
        key        TEXT PRIMARY KEY,
        value      TEXT NOT NULL,           -- JSON
        updated_at INTEGER NOT NULL         -- milliseconds since 1970
     ) STRICT;
     CREATE TABLE events (
        seq     INTEGER PRIMARY KEY AUTOINCREMENT,
        id      TEXT NOT NULL,
        at      INTEGER NOT NULL,           -- milliseconds since 1970
        kind    TEXT NOT NULL,              -- for example setting.changed
        subject TEXT,                       -- what it is about, for example a setting's id
        data    TEXT NOT NULL               -- JSON
     ) STRICT;
     CREATE INDEX events_at ON events (at);",
    // 2: sessions and what was said in them
    "CREATE TABLE sessions (
        id         TEXT PRIMARY KEY,
        title      TEXT NOT NULL,
        model      TEXT NOT NULL,           -- the model this session talks to, by its name
        created_at INTEGER NOT NULL,        -- milliseconds since 1970
        updated_at INTEGER NOT NULL
     ) STRICT;
     CREATE TABLE messages (
        id         TEXT PRIMARY KEY,
        session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        seq        INTEGER NOT NULL,        -- its place in the session, from 1
        role       TEXT NOT NULL,           -- user or assistant
        content    TEXT NOT NULL,
        thought    TEXT,                    -- the model's thinking, kept apart from its answer
        state      TEXT NOT NULL,           -- done, answering, stopped or failed
        problem    TEXT,                    -- why it failed, in words
        model      TEXT,                    -- the model that wrote it
        timings    TEXT,                    -- JSON: tokens and speed, as the runtime reported them
        created_at INTEGER NOT NULL,
        UNIQUE (session_id, seq)
     ) STRICT;",
    // 3: each session says whether its model thinks first: off, on, or one of the model's levels
    "ALTER TABLE sessions ADD COLUMN thinking TEXT NOT NULL DEFAULT 'off';",
    // 4: a long conversation made shorter. The messages stay; the model is given the account in their place.
    "CREATE TABLE summaries (
        id            TEXT PRIMARY KEY,
        session_id    TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        upto_seq      INTEGER NOT NULL,     -- the messages up to and including this one are covered
        content       TEXT NOT NULL,        -- the account of them, as the model wrote it
        why           TEXT NOT NULL,        -- asked (by the person) or auto (it was getting too long)
        tokens_before INTEGER NOT NULL,     -- about how long the conversation was
        created_at    INTEGER NOT NULL
     ) STRICT;",
    // 5: the tools an answer used, kept with the answer; and the tasks a piece of work was split into
    "ALTER TABLE messages ADD COLUMN steps TEXT NOT NULL DEFAULT '[]';   -- JSON: each use of a tool, in order
     CREATE TABLE tasks (
        id         TEXT PRIMARY KEY,
        session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        message_id TEXT NOT NULL REFERENCES messages (id) ON DELETE CASCADE,  -- the answer it is part of
        parent_id  TEXT REFERENCES tasks (id) ON DELETE CASCADE,             -- set for a sub-task
        position   INTEGER NOT NULL,        -- its place among its siblings, from 1
        title      TEXT NOT NULL,
        state      TEXT NOT NULL,           -- pending, running, done, failed or stopped
        result     TEXT,                    -- what doing it gave, in short
        steps      TEXT NOT NULL DEFAULT '[]', -- JSON: the tools it used
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL
     ) STRICT;
     CREATE INDEX tasks_of_message ON tasks (message_id, position);",
    // 6: a session's folder and how much it may do without asking; and what each change to a file replaced
    "ALTER TABLE sessions ADD COLUMN folder TEXT;                               -- the one place its tools may read and change files
     ALTER TABLE sessions ADD COLUMN permission TEXT NOT NULL DEFAULT 'balanced'; -- cautious, balanced, smart or autonomous
     CREATE TABLE changes (
        id         TEXT PRIMARY KEY,
        session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        message_id TEXT NOT NULL,           -- the answer that made the change
        path       TEXT NOT NULL,           -- the file, inside the session's folder
        existed    INTEGER NOT NULL,        -- 0 when the change created the file
        before     BLOB,                    -- what the file held before
        undone_at  INTEGER,                 -- set when the change was undone
        created_at INTEGER NOT NULL
     ) STRICT;",
    // 7: a change made by a program: the whole folder was saved first, and this says where
    "ALTER TABLE changes ADD COLUMN checkpoint TEXT;",
    // 8: what a change changed, as a diff made at the moment of the change, and its size in a few words
    "ALTER TABLE changes ADD COLUMN diff TEXT; ALTER TABLE changes ADD COLUMN diff_stat TEXT;",
    // 9: models elsewhere the person chose, and what each request to a provider cost
    "CREATE TABLE remote_models (
        id        TEXT PRIMARY KEY,         -- provider/model, as a session names it
        provider  TEXT NOT NULL,
        facts     TEXT NOT NULL,            -- JSON: what the provider said about it when it was chosen
        chosen_at INTEGER NOT NULL
     ) STRICT;
     CREATE TABLE usage (
        seq           INTEGER PRIMARY KEY AUTOINCREMENT,
        at            INTEGER NOT NULL,     -- milliseconds since 1970
        provider      TEXT NOT NULL,
        model         TEXT NOT NULL,        -- its name at the provider
        session_id    TEXT,                 -- kept when the session is deleted: the money was spent
        message_id    TEXT,                 -- the answer it was asked for
        input         INTEGER NOT NULL,     -- tokens read at the full price
        cached        INTEGER NOT NULL,     -- tokens read from the provider's cache
        cache_written INTEGER NOT NULL,     -- tokens written to the provider's cache
        output        INTEGER NOT NULL,     -- tokens written, thinking included
        cost_usd      REAL NOT NULL,
        exact         INTEGER NOT NULL      -- 1: the provider's own figure. 0: Demido's count from tokens and prices
     ) STRICT;
     CREATE INDEX usage_at ON usage (at);
     CREATE INDEX usage_of_message ON usage (message_id);",
    // 10: a program's own session (Claude Code's, OpenCode's) for a session of Demido's, and how far it has seen it
    "CREATE TABLE program_sessions (
        session_id  TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        provider    TEXT NOT NULL,          -- claude-code or opencode
        external_id TEXT NOT NULL,          -- the program's own name for its session
        seen_seq    INTEGER NOT NULL,       -- the last message of Demido's session the program was given
        cost_so_far REAL NOT NULL DEFAULT 0, -- what the program said its session had cost so far, in dollars
        PRIMARY KEY (session_id, provider)
     ) STRICT;",
    // 11: several accounts at one provider (keys, or Claude Code's sign-ins); the one a session uses; and whose
    // account each request was paid from
    "CREATE TABLE accounts (
        id         TEXT PRIMARY KEY,
        provider   TEXT NOT NULL,
        label      TEXT NOT NULL,           -- the person's own name for it: Personal, Work
        is_default INTEGER NOT NULL,        -- 1 for the one a session uses unless it names another
        created_at INTEGER NOT NULL
     ) STRICT;
     -- null: its provider's default
     ALTER TABLE sessions ADD COLUMN account TEXT;
     ALTER TABLE usage ADD COLUMN account TEXT;
     -- whose profile the program's session is in
     ALTER TABLE program_sessions ADD COLUMN account TEXT NOT NULL DEFAULT '';",
    // 12: artifacts, the files a model makes in a session and gives the person to keep, with every version
    "CREATE TABLE artifacts (
        id         TEXT PRIMARY KEY,
        session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        name       TEXT NOT NULL,           -- as the model named it, with its ending: plan.md, page.html
        created_at INTEGER NOT NULL,
        UNIQUE (session_id, name)
     ) STRICT;
     CREATE TABLE artifact_versions (
        artifact_id TEXT NOT NULL REFERENCES artifacts (id) ON DELETE CASCADE,
        n           INTEGER NOT NULL,       -- 1 for the first
        text        TEXT NOT NULL,
        made_at     INTEGER NOT NULL,
        message_id  TEXT,                   -- the answer that made it
        PRIMARY KEY (artifact_id, n)
     ) STRICT;",
    // 13: schedules and monitors, each a session of its own, and every run of them (DECISIONS section J)
    "CREATE TABLE schedules (
        id              TEXT PRIMARY KEY,
        session_id      TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        what            TEXT NOT NULL,      -- what to do, in the person's words
        said            TEXT NOT NULL,      -- the sentence it was made from
        rule            TEXT NOT NULL,      -- JSON: when it runs (schedules::When)
        watch           TEXT,               -- JSON: what a monitor watches for, or NULL
        state           TEXT NOT NULL,      -- on, paused or done
        paused_why      TEXT,
        next_at         INTEGER,            -- milliseconds since 1970; NULL: not due again
        last_run_at     INTEGER,
        failures        INTEGER NOT NULL DEFAULT 0,   -- runs in a row that failed
        watched         TEXT,               -- JSON: a monitor's last reading
        limit_month_usd REAL,               -- the most a paid provider may cost it in a month
        created_at      INTEGER NOT NULL,
        updated_at      INTEGER NOT NULL
     ) STRICT;
     CREATE INDEX schedules_next ON schedules (state, next_at);
     CREATE TABLE schedule_runs (
        id          TEXT PRIMARY KEY,
        schedule_id TEXT NOT NULL REFERENCES schedules (id) ON DELETE CASCADE,
        due_at      INTEGER NOT NULL,
        started_at  INTEGER NOT NULL,
        ended_at    INTEGER,
        state       TEXT NOT NULL,          -- running, done, failed, told, quiet or skipped
        late        INTEGER NOT NULL,       -- 1: it ran after its time (the computer slept)
        by_hand     INTEGER NOT NULL,       -- 1: the person started it
        message_id  TEXT,                   -- the answer it wrote
        note        TEXT NOT NULL
     ) STRICT;
     CREATE INDEX schedule_runs_of ON schedule_runs (schedule_id, started_at);",
    // Email (DECISIONS Y): the person's accounts (their passwords are in the vault), and what was fetched of their
    // mail, kept so that asking again fetches only what is newer and a message's text once.
    "CREATE TABLE email_accounts (
        id         TEXT PRIMARY KEY,
        address    TEXT NOT NULL,
        label      TEXT NOT NULL,
        preset     TEXT NOT NULL,          -- gmail or other
        imap_host  TEXT NOT NULL,
        imap_port  INTEGER NOT NULL,
        smtp_host  TEXT NOT NULL,
        smtp_port  INTEGER NOT NULL,
        username   TEXT NOT NULL,
        created_at INTEGER NOT NULL
     ) STRICT;
     CREATE TABLE email_messages (
        account      TEXT NOT NULL REFERENCES email_accounts (id) ON DELETE CASCADE,
        folder       TEXT NOT NULL,
        uid_validity INTEGER NOT NULL,
        uid          INTEGER NOT NULL,
        from_who     TEXT NOT NULL,
        to_who       TEXT NOT NULL,
        subject      TEXT NOT NULL,
        date         INTEGER,
        seen         INTEGER NOT NULL,
        size         INTEGER NOT NULL,
        text         TEXT,                 -- once the message was opened
        files        TEXT,                 -- the names of its files, as JSON, once opened
        kept_at      INTEGER NOT NULL,
        PRIMARY KEY (account, folder, uid_validity, uid)
     ) STRICT;",
    // Bots for Telegram and Discord (DECISIONS G12 to G16): their owners, once paired, the session they talk in, and
    // every message they got and sent. Their tokens are in the vault.
    "CREATE TABLE bots (
        id         TEXT PRIMARY KEY,
        service    TEXT NOT NULL,          -- telegram or discord
        name       TEXT NOT NULL,
        code       TEXT,                   -- the pairing code, until the owner sent it
        owner      TEXT,                   -- the owner's account at the service
        owner_name TEXT,
        session_id TEXT,
        created_at INTEGER NOT NULL
     ) STRICT;
     CREATE TABLE bot_messages (
        bot       TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
        chat      TEXT NOT NULL,
        way       TEXT NOT NULL,           -- in or out
        from_who  TEXT NOT NULL,
        text      TEXT NOT NULL,
        state     TEXT NOT NULL,           -- answered, ignored, paired or sent
        at        INTEGER NOT NULL
     ) STRICT;
     CREATE INDEX bot_messages_of ON bot_messages (bot, at);",
    // Pine-compatible scripts of the person's, kept on this computer (DECISIONS M12, M17).
    "CREATE TABLE pine_scripts (
        id         TEXT PRIMARY KEY,
        name       TEXT NOT NULL,
        source     TEXT NOT NULL,
        updated_at INTEGER NOT NULL
     ) STRICT;",
    // Characters (DECISIONS E): a name, a model, a temperature and the person's own instructions; a session set to
    // one says so. Deleting a character leaves its sessions, set to none.
    "CREATE TABLE characters (
        id           TEXT PRIMARY KEY,
        name         TEXT NOT NULL,
        about        TEXT NOT NULL,
        model        TEXT,
        thinking     TEXT,
        temperature  REAL,
        instructions TEXT NOT NULL,
        created_at   INTEGER NOT NULL,
        updated_at   INTEGER NOT NULL
     ) STRICT;
     ALTER TABLE sessions ADD COLUMN character_id TEXT REFERENCES characters (id) ON DELETE SET NULL;",
    // Email, finished (DECISIONS Y9 to Y14): a message's star and its place in a thread, and drafts kept by Demido.
    "ALTER TABLE email_messages ADD COLUMN flagged INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE email_messages ADD COLUMN message_id TEXT;
     ALTER TABLE email_messages ADD COLUMN refs TEXT;
     CREATE TABLE email_drafts (
        id          TEXT PRIMARY KEY,
        account     TEXT NOT NULL REFERENCES email_accounts (id) ON DELETE CASCADE,
        to_who      TEXT NOT NULL,
        subject     TEXT NOT NULL,
        text        TEXT NOT NULL,
        in_reply_to TEXT,
        refs        TEXT,
        updated_at  INTEGER NOT NULL
     ) STRICT;",
    // The person's own WhatsApp, Telegram and Discord accounts (DECISIONS G17): each account, its chats, and what
    // was said in them. The secret of each is in the vault, never here.
    "CREATE TABLE linked_accounts (
        id         TEXT PRIMARY KEY,
        service    TEXT NOT NULL,
        name       TEXT NOT NULL,
        handle     TEXT NOT NULL,
        me         TEXT NOT NULL,
        state      TEXT NOT NULL,
        created_at INTEGER NOT NULL
     ) STRICT;
     CREATE TABLE linked_chats (
        account   TEXT NOT NULL REFERENCES linked_accounts (id) ON DELETE CASCADE,
        id        TEXT NOT NULL,
        name      TEXT NOT NULL,
        kind      TEXT NOT NULL,
        place     TEXT,
        last_at   INTEGER,
        last_text TEXT NOT NULL DEFAULT '',
        unread    INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (account, id)
     ) STRICT;
     CREATE TABLE linked_messages (
        account   TEXT NOT NULL REFERENCES linked_accounts (id) ON DELETE CASCADE,
        chat      TEXT NOT NULL,
        id        TEXT NOT NULL,
        from_id   TEXT NOT NULL,
        from_name TEXT NOT NULL,
        mine      INTEGER NOT NULL,
        text      TEXT NOT NULL,
        at        INTEGER NOT NULL,
        PRIMARY KEY (account, chat, id)
     ) STRICT;
     CREATE INDEX linked_messages_by_time ON linked_messages (account, chat, at);",
    // A chat app's messages in full (DECISIONS G24): what a message carries (a picture, a voice message, a file…),
    // the service's own message encoded (to fetch its file, answer it, react to it), the file once fetched, what it
    // answers, its reactions, whether it was edited, deleted or forwarded, and how far it got (sent, delivered,
    // read); a chat's pinning, archiving, muting, about text and members; and the pictures of people and chats.
    "ALTER TABLE linked_messages ADD COLUMN media TEXT;
     ALTER TABLE linked_messages ADD COLUMN raw TEXT;
     ALTER TABLE linked_messages ADD COLUMN file TEXT;
     ALTER TABLE linked_messages ADD COLUMN quote TEXT;
     ALTER TABLE linked_messages ADD COLUMN reactions TEXT NOT NULL DEFAULT '[]';
     ALTER TABLE linked_messages ADD COLUMN edited INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE linked_messages ADD COLUMN deleted INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE linked_messages ADD COLUMN forwarded INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE linked_messages ADD COLUMN state TEXT;
     ALTER TABLE linked_chats ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE linked_chats ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE linked_chats ADD COLUMN muted_until INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE linked_chats ADD COLUMN about TEXT;
     ALTER TABLE linked_chats ADD COLUMN members TEXT;
     ALTER TABLE linked_accounts ADD COLUMN send_read INTEGER NOT NULL DEFAULT 1;
     CREATE TABLE linked_pictures (
        account  TEXT NOT NULL REFERENCES linked_accounts (id) ON DELETE CASCADE,
        who      TEXT NOT NULL,
        file     TEXT,
        asked_at INTEGER NOT NULL,
        PRIMARY KEY (account, who)
     ) STRICT;",
    // A chat app's messages as its own apps show them (DECISIONS G30): what a message holds beside its words and
    // its file (its formatting, its buttons, its link's preview, the album it is in, what a service message says,
    // how many saw it), whether the person starred or pinned it; a chat marked unread by the person, and what the
    // service says of a chat beside its name (a bot, a contact, the person's own, blocked).
    "ALTER TABLE linked_messages ADD COLUMN extra TEXT;
     ALTER TABLE linked_messages ADD COLUMN starred INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE linked_messages ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE linked_chats ADD COLUMN marked INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE linked_chats ADD COLUMN extra TEXT;",
    // Stories and WhatsApp's status (DECISIONS G31): each person's, for a day, with what it carries and whether the
    // person saw it; the person's own too. WhatsApp's status came as a chat of its own: it moves here. And messages
    // the person scheduled where the service has no scheduling of its own (WhatsApp), sent by Demido at their time.
    "CREATE TABLE linked_stories (
        account  TEXT NOT NULL REFERENCES linked_accounts (id) ON DELETE CASCADE,
        who      TEXT NOT NULL,
        id       TEXT NOT NULL,
        who_name TEXT NOT NULL DEFAULT '',
        at       INTEGER NOT NULL,
        expires  INTEGER NOT NULL,
        text     TEXT NOT NULL DEFAULT '',
        media    TEXT,
        extra    TEXT,
        raw      TEXT,
        file     TEXT,
        seen     INTEGER NOT NULL DEFAULT 0,
        mine     INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (account, who, id)
     ) STRICT;
     INSERT OR IGNORE INTO linked_stories (account, who, id, who_name, at, expires, text, media, raw, mine)
        SELECT account, from_id, id, from_name, at, at + 86400000, text, media, raw, mine FROM linked_messages WHERE chat = 'status@broadcast';
     DELETE FROM linked_messages WHERE chat = 'status@broadcast';
     DELETE FROM linked_chats WHERE id = 'status@broadcast';
     CREATE TABLE linked_scheduled (
        account    TEXT NOT NULL REFERENCES linked_accounts (id) ON DELETE CASCADE,
        chat       TEXT NOT NULL,
        id         TEXT NOT NULL,
        at         INTEGER NOT NULL,
        body       TEXT NOT NULL,
        state      TEXT NOT NULL DEFAULT 'waiting',
        problem    TEXT,
        created_at INTEGER NOT NULL,
        PRIMARY KEY (account, id)
     ) STRICT;
     CREATE INDEX linked_scheduled_by_time ON linked_scheduled (state, at);",
    // 23: the pictures a person's message carries (DECISIONS L27): what each is; the files are in `pictures/`.
    "ALTER TABLE messages ADD COLUMN pictures TEXT;",
    // 24: Telegram's secret chats (DECISIONS G45): where each stands (its keys are in the vault, never here), what
    // was sent in it, kept encrypted to send again when the other side asks, and what came before its turn.
    "CREATE TABLE linked_secret (
        account TEXT NOT NULL,
        id INTEGER NOT NULL,
        access_hash TEXT NOT NULL,
        peer TEXT NOT NULL,
        creator INTEGER NOT NULL,
        state TEXT NOT NULL,
        layer INTEGER NOT NULL DEFAULT 46,
        my_in INTEGER NOT NULL DEFAULT 0,
        my_out INTEGER NOT NULL DEFAULT 0,
        his_in INTEGER NOT NULL DEFAULT 0,
        ttl INTEGER NOT NULL DEFAULT 0,
        keyed_count INTEGER NOT NULL DEFAULT 0,
        keyed_at INTEGER NOT NULL DEFAULT 0,
        pfs TEXT,
        g_a TEXT,
        created_at INTEGER NOT NULL,
        PRIMARY KEY (account, id)
     ) STRICT;
     CREATE TABLE linked_secret_out (
        account TEXT NOT NULL,
        chat INTEGER NOT NULL,
        out_seq INTEGER NOT NULL,
        random_id TEXT NOT NULL,
        data BLOB NOT NULL,
        service INTEGER NOT NULL,
        PRIMARY KEY (account, chat, out_seq)
     ) STRICT;
     CREATE TABLE linked_secret_waiting (
        account TEXT NOT NULL,
        chat INTEGER NOT NULL,
        out_seq INTEGER NOT NULL,
        data BLOB NOT NULL,
        PRIMARY KEY (account, chat, out_seq)
     ) STRICT;",
    // 25: what the person sent while the model was working (DECISIONS L25): each waits, oldest first, until the answer
    // ends, or goes at once when the person says so (`now`); after an answer stopped or failed, it waits for them
    // (`held`). Its pictures are kept already, by their ids.
    "CREATE TABLE queued (
        id TEXT PRIMARY KEY,
        session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        content TEXT NOT NULL,
        plan INTEGER NOT NULL,
        pictures TEXT NOT NULL,
        now INTEGER NOT NULL DEFAULT 0,
        held INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL
     ) STRICT;
     CREATE INDEX queued_by_session ON queued (session_id, created_at);",
    // 26: the desktop of each computer (research note 44): its windows, where they are and what they show, so the
    // desktop comes back as it was. A browser or the desktop app names itself (`device`).
    "CREATE TABLE desktop_layouts (
        device TEXT PRIMARY KEY,
        layout TEXT NOT NULL,
        updated_at INTEGER NOT NULL
     ) STRICT;",
    // 27: the places of Files (DECISIONS I8): the folders the person added, and the vaults; and, for a vault kept in
    // step with an Obsidian vault elsewhere (I10), each file's version on both sides when they were last the same.
    "CREATE TABLE places (
        id TEXT PRIMARY KEY,
        kind TEXT NOT NULL,
        name TEXT NOT NULL,
        path TEXT NOT NULL UNIQUE,
        keep_in_step TEXT,
        created_at INTEGER NOT NULL
     ) STRICT;
     CREATE TABLE vault_sync (
        place_id TEXT NOT NULL,
        path TEXT NOT NULL,
        here TEXT,
        there TEXT,
        PRIMARY KEY (place_id, path)
     ) STRICT;",
    // 28: the person's sets of sign-ins in Demido's browser (DECISIONS Z20), each a profile folder; and which a session
    // uses, when it was chosen for it.
    "CREATE TABLE browser_profiles (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        created_at INTEGER NOT NULL
     ) STRICT;
     CREATE TABLE browser_choices (
        session_id TEXT PRIMARY KEY,
        profile TEXT NOT NULL
     ) STRICT;",
    // 29: email's rest (DECISIONS Y16): how an account's mail is read (imap or pop3), and whether its server has Gmail's
    // labels (X-GM-EXT-1); a message's Cc and its Gmail
    // labels; a draft's Cc and Bcc; and, for POP3, the server's own name of each message (its UIDL) by the number
    // Demido gives it.
    "ALTER TABLE email_accounts ADD COLUMN incoming TEXT NOT NULL DEFAULT 'imap';
     ALTER TABLE email_accounts ADD COLUMN has_labels INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE email_messages ADD COLUMN cc_who TEXT NOT NULL DEFAULT '';
     ALTER TABLE email_messages ADD COLUMN labels TEXT;
     ALTER TABLE email_drafts ADD COLUMN cc TEXT NOT NULL DEFAULT '';
     ALTER TABLE email_drafts ADD COLUMN bcc TEXT NOT NULL DEFAULT '';
     CREATE TABLE email_pop_ids (
        account TEXT NOT NULL REFERENCES email_accounts (id) ON DELETE CASCADE,
        uidl    TEXT NOT NULL,
        uid     INTEGER NOT NULL,
        PRIMARY KEY (account, uidl)
     ) STRICT;",
    // 30: signing in from elsewhere (DECISIONS F24 to F26): passkeys, paired devices (a token's fingerprint, never
    // the token), and the password's Argon2id hash with the code's secret.
    "CREATE TABLE passkeys (
        id         TEXT PRIMARY KEY,
        name       TEXT NOT NULL,
        rp_id      TEXT NOT NULL,
        passkey    TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        used_at    INTEGER
     ) STRICT;
     CREATE TABLE devices (
        id         TEXT PRIMARY KEY,
        name       TEXT NOT NULL,
        token      TEXT NOT NULL UNIQUE,
        created_at INTEGER NOT NULL,
        used_at    INTEGER
     ) STRICT;
     CREATE TABLE sign_in_secrets (
        what       TEXT PRIMARY KEY,
        value      TEXT NOT NULL,
        created_at INTEGER NOT NULL
     ) STRICT;",
    // 31: a character's picture and voice (DECISIONS E6, E7): the picture kept with it, so that it goes where the
    // character goes (a file, E9), and one of voice mode's voices.
    "ALTER TABLE characters ADD COLUMN voice TEXT;
     ALTER TABLE characters ADD COLUMN picture BLOB;
     ALTER TABLE characters ADD COLUMN picture_type TEXT;",
    // 32: agents (DECISIONS O16 to O24): what kind of work each task is, which model did it, who chose it, whether
    // it was done on a fresh context, and what Demido did to make room; and the person's own model for a session's
    // agents.
    "ALTER TABLE tasks ADD COLUMN kind TEXT;
     ALTER TABLE tasks ADD COLUMN model TEXT;
     ALTER TABLE tasks ADD COLUMN chosen_by TEXT;
     ALTER TABLE tasks ADD COLUMN fresh INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE tasks ADD COLUMN note TEXT;
     ALTER TABLE sessions ADD COLUMN agent_model TEXT;",
    // 33: what the person showed a session's model with a question (DECISIONS I26): a file, a page, a chart, kept
    // with the session as someone else's words, which the model reads with read_shown.
    "CREATE TABLE shown (
        session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        n          INTEGER NOT NULL,
        kind       TEXT NOT NULL,
        title      TEXT NOT NULL,
        address    TEXT,
        text       TEXT NOT NULL,
        at         INTEGER NOT NULL,
        PRIMARY KEY (session_id, n)
     ) STRICT;",
    // 34: a message the person pinned (DECISIONS L32), given to the model word for word however short the
    // conversation is made.
    "ALTER TABLE messages ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;",
    // 35: a limit for each provider, for the month (DECISIONS U47), besides the one for all of them together.
    "CREATE TABLE provider_limits (
        provider TEXT PRIMARY KEY,
        usd      REAL NOT NULL
     ) STRICT;",
    // 36: the person's groups of sessions, and each session's tags (DECISIONS S1, S13). `title_by` and `tags_by`:
    // who gave them (`first`: the first line said; `model`; `person`; `given`: Demido, when it made the session for
    // something), null in a session older than this. `named_at`: when a model was asked for them.
    "CREATE TABLE session_groups (
        id         TEXT PRIMARY KEY,
        name       TEXT NOT NULL,
        open       INTEGER NOT NULL DEFAULT 1,
        position   INTEGER NOT NULL,
        created_at INTEGER NOT NULL
     ) STRICT;
     CREATE TABLE session_tags (
        session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        tag        TEXT NOT NULL,
        n          INTEGER NOT NULL,       -- its place among the session's tags
        PRIMARY KEY (session_id, tag)
     ) STRICT;
     CREATE INDEX session_tags_by_tag ON session_tags (tag);
     ALTER TABLE sessions ADD COLUMN group_id TEXT REFERENCES session_groups (id) ON DELETE SET NULL;
     ALTER TABLE sessions ADD COLUMN title_by TEXT;
     ALTER TABLE sessions ADD COLUMN tags_by TEXT;
     ALTER TABLE sessions ADD COLUMN named_at INTEGER;",
    // 37: Markets (DECISIONS M24, M29, M30): a symbol's history, kept once downloaded; price alerts, checked by the
    // core; the person's saved layouts of the chart.
    "CREATE TABLE market_history (
        symbol   TEXT NOT NULL,
        interval INTEGER NOT NULL,
        t        INTEGER NOT NULL,
        o        REAL NOT NULL,
        h        REAL NOT NULL,
        l        REAL NOT NULL,
        c        REAL NOT NULL,
        v        REAL NOT NULL,
        PRIMARY KEY (symbol, interval, t)
     ) STRICT, WITHOUT ROWID;
     CREATE TABLE market_histories (
        symbol     TEXT NOT NULL,
        interval   INTEGER NOT NULL,
        source     TEXT NOT NULL,
        updated_at INTEGER NOT NULL,
        PRIMARY KEY (symbol, interval)
     ) STRICT;
     CREATE TABLE market_alerts (
        id         TEXT PRIMARY KEY,
        symbol     TEXT NOT NULL,
        price      REAL NOT NULL,
        direction  TEXT NOT NULL,          -- up, down, cross
        every_time INTEGER NOT NULL,
        message    TEXT NOT NULL DEFAULT '',
        state      TEXT NOT NULL,          -- on, fired, off
        last_price REAL,
        checked_at INTEGER,
        fired_at   INTEGER,
        fired      INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL
     ) STRICT;
     CREATE TABLE market_layouts (
        id         TEXT PRIMARY KEY,
        name       TEXT NOT NULL UNIQUE,
        layout     TEXT NOT NULL,          -- JSON: symbol, timeframe, chart type, indicators, drawings, compared symbols
        updated_at INTEGER NOT NULL
     ) STRICT;",
    // 38: Where a message's sender asks for answers to go (`Reply-To`, DECISIONS Y17): a reply, the person's or a
    // model's, goes there. Null for a message kept before: read from it when it is next opened, else its sender.
    "ALTER TABLE email_messages ADD COLUMN reply_to TEXT;",
    // WhatsApp's favourite stickers, as the person's devices sync them: each as a sticker message that fetches it
    // and sends it again (`raw`), by the hex of its file's SHA-256 (DECISIONS G50).
    "CREATE TABLE linked_faved_stickers (
        account  TEXT NOT NULL REFERENCES linked_accounts (id) ON DELETE CASCADE,
        id       TEXT NOT NULL,
        raw      TEXT NOT NULL,
        width    INTEGER,
        height   INTEGER,
        lottie   INTEGER NOT NULL DEFAULT 0,
        at       INTEGER NOT NULL,
        PRIMARY KEY (account, id)
     );",
    // 40: Pinned sessions (DECISIONS S15).
    "ALTER TABLE sessions ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;",
    // 41: a mailbox's list, apart from what else is kept of its mail (DECISIONS Y3): `place` is a message's place in it,
    // the oldest first, and none for one a search found further back. What was kept before is the list until the server
    // is asked. What an earlier Demido could not read (its charset, its date) is read once more, when it is listed or
    // opened next: `head_again`, `text_again`. And a POP3 message's number is never given twice (`pop_next`).
    // Markets (M21, M24): the stretches of time a kept history's source has answered for, so that what is missing between
    // them is known; those of a history kept before are worked out from its candles when it is next used. A stock's splits,
    // and from when to when all of them are known.
    "ALTER TABLE email_messages ADD COLUMN place INTEGER;
     ALTER TABLE email_messages ADD COLUMN head_again INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE email_messages ADD COLUMN text_again INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE email_accounts ADD COLUMN pop_next INTEGER NOT NULL DEFAULT 1;
     UPDATE email_messages SET place = uid;
     UPDATE email_messages SET head_again = 1 WHERE date IS NULL
        OR instr(from_who || to_who || cc_who || subject || coalesce(reply_to, ''), char(65533)) > 0
        OR instr(from_who || to_who || cc_who || subject || coalesce(reply_to, ''), char(27)) > 0;
     UPDATE email_messages SET text_again = 1 WHERE text IS NOT NULL
        AND (instr(text || coalesce(files, ''), char(65533)) > 0 OR instr(text, char(27)) > 0 OR instr(coalesce(files, ''), '\\u001b') > 0);
     UPDATE email_accounts SET pop_next = coalesce((SELECT max(uid) + 1 FROM email_pop_ids WHERE account = email_accounts.id), 1);
     CREATE TABLE market_spans (
        symbol   TEXT NOT NULL,
        interval INTEGER NOT NULL,
        from_t   INTEGER NOT NULL,
        to_t     INTEGER NOT NULL,          -- not in it: the moment to ask from next
        PRIMARY KEY (symbol, interval, from_t)
     ) STRICT, WITHOUT ROWID;
     CREATE TABLE market_splits (
        symbol TEXT NOT NULL,
        t      INTEGER NOT NULL,            -- the first day at the new price
        factor REAL NOT NULL,               -- shares after for one before
        PRIMARY KEY (symbol, t)
     ) STRICT, WITHOUT ROWID;
     CREATE TABLE market_splits_known (
        symbol TEXT PRIMARY KEY,
        from_t INTEGER NOT NULL,
        to_t   INTEGER NOT NULL
     ) STRICT, WITHOUT ROWID;",
    // 42: Accounts and bots that stay connected, and send once. How far a bot's news was taken in, and an account's
    // (`position`, Telegram's numbering). `linked_sends`: every message sent, by its own id, and what became of it (`at`: its first try, `tried`:
    // its last; `known`: the newest message before the first).
    // `linked_gaps`: what is missing between two kept messages of a chat, or of its topic. Two chats' messages with
    // one id shared a file's name: those files are fetched again. And as nobody knows what was missed before this,
    // every chat but WhatsApp's (which gives no history) has one gap from its oldest kept message to its newest:
    // it closes page by page as the chat is read.
    "ALTER TABLE bots ADD COLUMN taken INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE bots ADD COLUMN taken_at INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE linked_accounts ADD COLUMN position TEXT;
     CREATE INDEX linked_messages_by_person ON linked_messages (account, from_id);
     CREATE INDEX linked_messages_by_id ON linked_messages (account, id, chat);
     CREATE TABLE linked_sends (
        account  TEXT NOT NULL REFERENCES linked_accounts (id) ON DELETE CASCADE,
        key      TEXT NOT NULL,
        chat     TEXT NOT NULL,
        body     TEXT NOT NULL,
        sid      TEXT NOT NULL,
        state    TEXT NOT NULL,
        msg_chat TEXT,
        msg      TEXT,
        draft    TEXT,
        note     TEXT,
        known    TEXT,
        at       INTEGER NOT NULL,
        tried    INTEGER NOT NULL,
        PRIMARY KEY (account, key)
     ) STRICT;
     CREATE INDEX linked_sends_by_sid ON linked_sends (account, sid);
     CREATE TABLE linked_gaps (
        account   TEXT NOT NULL REFERENCES linked_accounts (id) ON DELETE CASCADE,
        chat      TEXT NOT NULL,
        topic     TEXT NOT NULL DEFAULT '',
        after_at  INTEGER NOT NULL,
        after_id  TEXT NOT NULL,
        before_at INTEGER NOT NULL,
        before_id TEXT NOT NULL,
        PRIMARY KEY (account, chat, topic, after_at, after_id)
     ) STRICT;
     UPDATE linked_messages SET file = NULL WHERE (account, file) IN
        (SELECT account, file FROM linked_messages WHERE file IS NOT NULL GROUP BY account, file HAVING COUNT(*) > 1);
     INSERT INTO linked_gaps (account, chat, topic, after_at, after_id, before_at, before_id)
        SELECT account, chat, '', o_at, o_id, n_at, n_id FROM (
            SELECT DISTINCT m.account, m.chat,
                first_value(m.at) OVER oldest AS o_at, first_value(m.id) OVER oldest AS o_id,
                first_value(m.at) OVER newest AS n_at, first_value(m.id) OVER newest AS n_id
            FROM linked_messages m JOIN linked_accounts a ON a.id = m.account
            WHERE a.service IN ('telegram', 'discord') AND m.chat NOT LIKE 'secret:%' AND m.id NOT GLOB '*[^0-9]*'
            WINDOW oldest AS (PARTITION BY m.account, m.chat ORDER BY m.at, length(m.id), m.id),
                   newest AS (PARTITION BY m.account, m.chat ORDER BY m.at DESC, length(m.id) DESC, m.id DESC)
        ) WHERE o_id != n_id;
     INSERT INTO linked_gaps (account, chat, topic, after_at, after_id, before_at, before_id)
        SELECT account, chat, topic, o_at, o_id, n_at, n_id FROM (
            SELECT DISTINCT t.account, t.chat, t.topic,
                first_value(t.at) OVER oldest AS o_at, first_value(t.id) OVER oldest AS o_id,
                first_value(t.at) OVER newest AS n_at, first_value(t.id) OVER newest AS n_id
            FROM (
                SELECT m.account, m.chat, COALESCE(json_extract(m.extra, '$.topic'), '1') AS topic, m.at, m.id
                FROM linked_messages m JOIN linked_chats c ON c.account = m.account AND c.id = m.chat
                WHERE json_extract(c.extra, '$.forum') = 1 AND m.id NOT GLOB '*[^0-9]*'
            ) t
            WINDOW oldest AS (PARTITION BY t.account, t.chat, t.topic ORDER BY t.at, length(t.id), t.id),
                   newest AS (PARTITION BY t.account, t.chat, t.topic ORDER BY t.at DESC, length(t.id) DESC, t.id DESC)
        ) WHERE o_id != n_id;",
    // 43: model servers of the person's own (DECISIONS U), and their models as they were last seen. A model that is not
    // in a server's list now stays, with what the person said of it: a server may list only what is loaded.
    "CREATE TABLE own_servers (
        id             TEXT PRIMARY KEY,
        name           TEXT NOT NULL,
        address        TEXT NOT NULL,       -- where it is asked, /v1 included
        kind           TEXT NOT NULL,
        place          TEXT NOT NULL,       -- here, home or elsewhere, by the address
        unencrypted_ok INTEGER NOT NULL DEFAULT 0,  -- its key may go over the internet in the clear
        looked_at      INTEGER,
        created_at     INTEGER NOT NULL
     ) STRICT;
     CREATE TABLE own_models (
        server TEXT NOT NULL REFERENCES own_servers(id) ON DELETE CASCADE,
        name   TEXT NOT NULL,
        seen   TEXT NOT NULL,               -- JSON: what the server says of it
        said   TEXT NOT NULL,               -- JSON: what the person says of it
        chosen INTEGER NOT NULL,
        there  INTEGER NOT NULL,            -- in the last list
        PRIMARY KEY (server, name)
     ) STRICT, WITHOUT ROWID;",
    // 44: a schedule that runs only once stays due while its model cannot be used (DECISIONS J9): since when, and what
    // it waits for, in words.
    "ALTER TABLE schedules ADD COLUMN waits_since INTEGER;
     ALTER TABLE schedules ADD COLUMN waits_for TEXT;",
    // 45: schedules that end, are given what is new (DECISIONS J18 to J24), say less, and can be brought back after they
    // were deleted; and characters with a greeting, starters and tools of their own (E10, E11).
    "ALTER TABLE schedules ADD COLUMN ends_at INTEGER;     -- no run after this moment
     ALTER TABLE schedules ADD COLUMN most_runs INTEGER;   -- it is done after so many
     ALTER TABLE schedules ADD COLUMN runs_done INTEGER NOT NULL DEFAULT 0;     -- of those, done by its rule
     ALTER TABLE schedules ADD COLUMN tell TEXT NOT NULL DEFAULT 'all';         -- all, trouble or never
     ALTER TABLE schedules ADD COLUMN gives TEXT NOT NULL DEFAULT '[]';         -- JSON: where its runs get what is new
     ALTER TABLE schedules ADD COLUMN only_new INTEGER NOT NULL DEFAULT 0;      -- 1: no run when nothing is new
     ALTER TABLE schedules ADD COLUMN seen TEXT NOT NULL DEFAULT '{}';          -- JSON: how far the last good run got in each
     ALTER TABLE schedules ADD COLUMN skipped_at INTEGER;  -- the run to come that the person left out
     ALTER TABLE schedules ADD COLUMN paused_kind TEXT;    -- why it is paused: you, or a run's kind of failure
     ALTER TABLE schedules ADD COLUMN deleted_at INTEGER;  -- deleted then, and kept a while to be brought back
     ALTER TABLE schedule_runs ADD COLUMN why TEXT;        -- the kind of what went wrong: limit, server, model, ...
     ALTER TABLE characters ADD COLUMN greeting TEXT NOT NULL DEFAULT '';
     ALTER TABLE characters ADD COLUMN starters TEXT NOT NULL DEFAULT '[]';     -- JSON: what a session can begin with
     ALTER TABLE characters ADD COLUMN tools TEXT;         -- JSON: the kinds of tools it may use; NULL: all the settings allow",
    // 46: what belongs to a session is found by it (P9): without these, each task deleted with a session read the whole table
    // for tasks under it, and everything else waited. The two short ones are for the start, which closes what was still open.
    "CREATE INDEX tasks_of_session ON tasks (session_id);
     CREATE INDEX tasks_under ON tasks (parent_id);
     CREATE INDEX changes_of_session ON changes (session_id);
     CREATE INDEX summaries_of_session ON summaries (session_id);
     CREATE INDEX schedules_of_session ON schedules (session_id);
     CREATE INDEX sessions_of_group ON sessions (group_id);
     CREATE INDEX sessions_of_character ON sessions (character_id);
     CREATE INDEX sessions_in_folder ON sessions (folder) WHERE folder IS NOT NULL;
     CREATE INDEX email_drafts_of_account ON email_drafts (account);
     CREATE INDEX messages_answering ON messages (id) WHERE state = 'answering';
     CREATE INDEX tasks_running ON tasks (id) WHERE state = 'running';",
    // 47: alerts on more than a price, with an end, and a stock's that are put right when its shares are split (DECISIONS
    // M38); and the lists of what the exchanges and the central banks have prices for (M34).
    "ALTER TABLE market_alerts ADD COLUMN kind TEXT NOT NULL DEFAULT 'price';  -- price, line, percent, volume, indicator
     ALTER TABLE market_alerts ADD COLUMN about TEXT NOT NULL DEFAULT '{}';     -- JSON: what it is on, beside its level
     ALTER TABLE market_alerts ADD COLUMN ends_at INTEGER;      -- off from then on
     ALTER TABLE market_alerts ADD COLUMN note TEXT;            -- what was changed about it, or what keeps it from being looked at
     ALTER TABLE market_alerts ADD COLUMN last_value REAL;      -- what was compared at the last check
     ALTER TABLE market_alerts ADD COLUMN seen_t INTEGER;       -- the last candle looked at
     ALTER TABLE market_alerts ADD COLUMN scaled_at INTEGER;    -- its price is of the shares of then; NULL: of when it was made
     ALTER TABLE market_alerts ADD COLUMN edit INTEGER NOT NULL DEFAULT 1;      -- how often it was written: a check writes over no change made while it looked
     CREATE TABLE market_lists (
        source   TEXT PRIMARY KEY,         -- kraken, coinbase, frankfurter
        body     TEXT NOT NULL,            -- JSON: its symbols, as Demido keeps them
        asked_at INTEGER NOT NULL
     ) STRICT, WITHOUT ROWID;",
    // 48: what a browser keeps for the person (DECISIONS Z29, Z30, Z32): their bookmarks in folders (`address` NULL is a
    // folder), the pages their own tabs were on, how large each site is drawn, and the sites' own little pictures. A
    // set of sign-ins that is the person's alone (Z34).
    "CREATE TABLE browser_bookmarks (
        id      TEXT PRIMARY KEY,
        folder  TEXT REFERENCES browser_bookmarks(id) ON DELETE CASCADE,
        place   INTEGER NOT NULL,           -- its place in the folder
        address TEXT,
        site    TEXT,                       -- its host
        title   TEXT NOT NULL,
        at      INTEGER NOT NULL
     ) STRICT;
     CREATE INDEX browser_bookmarks_in ON browser_bookmarks (folder, place);
     CREATE INDEX browser_bookmarks_at ON browser_bookmarks (address);
     CREATE TABLE browser_pages (
        id      INTEGER PRIMARY KEY,
        address TEXT NOT NULL UNIQUE,
        site    TEXT NOT NULL,
        title   TEXT NOT NULL
     ) STRICT;
     CREATE INDEX browser_pages_of ON browser_pages (site);
     CREATE TABLE browser_visits (
        page    INTEGER NOT NULL REFERENCES browser_pages(id) ON DELETE CASCADE,
        at      INTEGER NOT NULL,
        profile TEXT NOT NULL,              -- the set of sign-ins it was in
        times   INTEGER NOT NULL DEFAULT 1, -- more than one: a window's own list, taken over
        PRIMARY KEY (page, at, profile)
     ) STRICT, WITHOUT ROWID;
     CREATE INDEX browser_visits_at ON browser_visits (at);
     CREATE TABLE browser_zooms (
        profile TEXT NOT NULL,
        site    TEXT NOT NULL,
        zoom    REAL NOT NULL,
        PRIMARY KEY (profile, site)
     ) STRICT, WITHOUT ROWID;
     CREATE TABLE browser_icons (
        site    TEXT PRIMARY KEY,
        id      TEXT NOT NULL,              -- of its bytes: the same picture has the same
        kind    TEXT NOT NULL,
        bytes   BLOB NOT NULL,
        at      INTEGER NOT NULL
     ) STRICT;
     CREATE INDEX browser_icons_by_id ON browser_icons (id);
     ALTER TABLE browser_profiles ADD COLUMN alone INTEGER NOT NULL DEFAULT 0;",
    // 49: mail as a mail program has it (DECISIONS Y21 to Y36). Folders by the names people read, beside the server's own
    // writing of them (`wire`), with true counts. What a list shows without a message being opened. What is being sent
    // (`email_outbox`): each mail by a key of its own, which is its `Message-ID`, with its time and what became of it.
    // Its files, and a draft's, are in `email_files`, by the mail's or the draft's id.
    "ALTER TABLE email_accounts ADD COLUMN name TEXT NOT NULL DEFAULT '';       -- the sender's name, as others see it
     ALTER TABLE email_accounts ADD COLUMN signature TEXT NOT NULL DEFAULT '';
     ALTER TABLE email_accounts ADD COLUMN also TEXT NOT NULL DEFAULT '';       -- its other addresses, with commas
     ALTER TABLE email_drafts ADD COLUMN sent_from TEXT NOT NULL DEFAULT '';    -- one of those; empty: the account's own
     ALTER TABLE email_accounts ADD COLUMN models INTEGER NOT NULL DEFAULT 1;   -- 0: never; 1: when it is named; 2: first
     ALTER TABLE email_accounts ADD COLUMN checked_at INTEGER;
     ALTER TABLE email_accounts ADD COLUMN problem TEXT;                        -- why the last look at it failed
     ALTER TABLE email_messages ADD COLUMN answered INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE email_messages ADD COLUMN forwarded INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE email_messages ADD COLUMN preview TEXT;
     ALTER TABLE email_messages ADD COLUMN has_files INTEGER;                   -- NULL: not known yet
     ALTER TABLE email_messages ADD COLUMN snoozed_until INTEGER;
     ALTER TABLE email_messages ADD COLUMN back_at INTEGER;                     -- when it came back from a snooze
     ALTER TABLE email_messages ADD COLUMN thread TEXT;                         -- the first message of its conversation
     ALTER TABLE email_messages ADD COLUMN unsubscribe TEXT;                    -- its List-Unsubscribe, as JSON
     UPDATE email_messages SET thread = coalesce(CASE WHEN json_valid(refs) THEN json_extract(refs, '$[0]') END, message_id);
     CREATE INDEX email_messages_by_thread ON email_messages (account, thread);
     CREATE TABLE email_layouts (                                               -- a mail's own HTML, once it was opened
        account      TEXT NOT NULL,
        folder       TEXT NOT NULL,
        uid_validity INTEGER NOT NULL,
        uid          INTEGER NOT NULL,
        html         TEXT NOT NULL,             -- empty: it has none
        pictures     TEXT NOT NULL,             -- JSON: the pictures that came with it, by their Content-ID
        PRIMARY KEY (account, folder, uid_validity, uid),
        FOREIGN KEY (account, folder, uid_validity, uid) REFERENCES email_messages (account, folder, uid_validity, uid) ON DELETE CASCADE ON UPDATE CASCADE
     ) STRICT;
     CREATE TABLE email_folders (
        account      TEXT NOT NULL REFERENCES email_accounts (id) ON DELETE CASCADE,
        name         TEXT NOT NULL,
        wire         TEXT NOT NULL,
        role         TEXT,
        delim        TEXT,
        place        INTEGER NOT NULL DEFAULT 0,
        unseen       INTEGER,
        total        INTEGER,
        uid_validity INTEGER,
        uid_next     INTEGER,
        counted_at   INTEGER,
        PRIMARY KEY (account, name)
     ) STRICT, WITHOUT ROWID;
     ALTER TABLE email_drafts ADD COLUMN answers TEXT;                          -- JSON: the message it answers or passes on
     CREATE TABLE email_outbox (
        id         TEXT PRIMARY KEY,
        account    TEXT NOT NULL REFERENCES email_accounts (id) ON DELETE CASCADE,
        message_id TEXT NOT NULL,
        mail       TEXT NOT NULL,               -- JSON: what was written, without its files
        state      TEXT NOT NULL,               -- waiting, sending, sent, unknown, failed or held
        due_at     INTEGER NOT NULL,
        later      INTEGER NOT NULL,            -- the person set a time for it
        late       INTEGER NOT NULL DEFAULT 0,
        made_at    INTEGER NOT NULL,
        tried_at   INTEGER,
        tries      INTEGER NOT NULL DEFAULT 0,
        looked     INTEGER NOT NULL DEFAULT 0,  -- how often it was looked for in Sent
        problem    TEXT
     ) STRICT;
     CREATE TABLE email_files (
        owner        TEXT NOT NULL,
        place        INTEGER NOT NULL,
        name         TEXT NOT NULL,
        content_type TEXT NOT NULL,
        bytes        BLOB NOT NULL,
        PRIMARY KEY (owner, place)
     ) STRICT;
     CREATE TABLE email_people (
        address  TEXT PRIMARY KEY,               -- in small letters
        name     TEXT NOT NULL DEFAULT '',
        note     TEXT NOT NULL DEFAULT '',
        mine     INTEGER NOT NULL DEFAULT 0,     -- in the person's own list
        written  INTEGER NOT NULL DEFAULT 0,     -- how many mails went to them from Demido
        last_at  INTEGER,
        pictures INTEGER NOT NULL DEFAULT 0,     -- remote pictures in their mail are loaded
        blocked  INTEGER NOT NULL DEFAULT 0
     ) STRICT, WITHOUT ROWID;
     CREATE TABLE email_pictures (               -- remote pictures the person asked for
        address TEXT PRIMARY KEY,
        kind    TEXT NOT NULL,
        bytes   BLOB NOT NULL,
        kept_at INTEGER NOT NULL
     ) STRICT;
     CREATE TABLE email_rules (
        id      TEXT PRIMARY KEY,
        account TEXT REFERENCES email_accounts (id) ON DELETE CASCADE,  -- NULL: every account
        place   INTEGER NOT NULL,
        rule    TEXT NOT NULL,                   -- JSON: what it looks for and what it does
        is_on   INTEGER NOT NULL DEFAULT 1,
        used    INTEGER NOT NULL DEFAULT 0,
        used_at INTEGER
     ) STRICT;
     CREATE INDEX email_outbox_of_account ON email_outbox (account);
     CREATE INDEX email_rules_of_account ON email_rules (account);",
    // 50: A sender's name with a comma in it was kept without quotes, and could pass for somebody else's address. The heads
    // of such mail are read once more (`head_again`, 41): any with a comma in who it is from or whom to answer, and those
    // whose other people do not have as many addresses as there are of them.
    "UPDATE email_messages SET head_again = 1 WHERE instr(from_who || coalesce(reply_to, ''), ',') > 0 OR instr(from_who || coalesce(reply_to, ''), ';') > 0
        OR (to_who != '' AND length(to_who) - length(replace(to_who, ',', '')) + 1 != length(to_who) - length(replace(to_who, '@', '')))
        OR (cc_who != '' AND length(cc_who) - length(replace(cc_who, ',', '')) + 1 != length(cc_who) - length(replace(cc_who, '@', '')));",
    // 51: saved sets of a model's settings and which one a session uses (DECISIONS K44), and the models other programs
    // may use: their keys, and who asked for what (C31)
    "CREATE TABLE model_sets (
        id         TEXT PRIMARY KEY,
        model      TEXT NOT NULL,                -- its name in the models folder
        name       TEXT NOT NULL COLLATE NOCASE,
        thinking   TEXT NOT NULL,                -- JSON: how it picks its words when it thinks first
        plain      TEXT NOT NULL,                -- and when it does not
        is_chosen  INTEGER NOT NULL DEFAULT 0,   -- the model uses it where a session says nothing
        created_at INTEGER NOT NULL,
        changed_at INTEGER NOT NULL,
        UNIQUE (model, name)
     ) STRICT;
     CREATE TABLE session_sets (
        session TEXT PRIMARY KEY REFERENCES sessions (id) ON DELETE CASCADE,
        model   TEXT NOT NULL,                   -- the model it was chosen for: another one's session says nothing
        set_id  TEXT REFERENCES model_sets (id) ON DELETE CASCADE  -- NULL: the model's usual settings
     ) STRICT, WITHOUT ROWID;
     CREATE INDEX session_sets_of_set ON session_sets (set_id);
     CREATE TABLE given_keys (
        id           TEXT PRIMARY KEY,
        name         TEXT NOT NULL,
        hash         TEXT NOT NULL UNIQUE,       -- SHA-256 of the key: the key itself is not kept
        start        TEXT NOT NULL,              -- its first characters, to know it by
        created_at   INTEGER NOT NULL,
        last_used_at INTEGER
     ) STRICT;
     CREATE TABLE given_log (                    -- who asked for what and when: never a text
        id       INTEGER PRIMARY KEY,
        at       INTEGER NOT NULL,
        key_id   TEXT,                           -- NULL: no key, or not one that is known
        key_name TEXT NOT NULL,                  -- as it was called then: a key taken back is still named
        program  TEXT NOT NULL,                  -- what the program calls itself
        source   TEXT NOT NULL,                  -- '' for this computer, or the address it asked from
        model    TEXT NOT NULL,
        what     TEXT NOT NULL,                  -- 'chat', 'text', 'embeddings' ...
        state    TEXT NOT NULL,                  -- 'going', 'done', 'stopped', 'failed' or 'refused'
        why      TEXT,                           -- of the last two, in Demido's words
        read     INTEGER,                        -- tokens
        written  INTEGER,
        took_ms  INTEGER
     ) STRICT;",
    // 52: what is switched off in one session (DECISIONS C27).
    "CREATE TABLE session_tools_off (
        session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        what       TEXT NOT NULL,               -- tool:<name>, server:<name> or skill:<name>
        PRIMARY KEY (session_id, what)
     ) STRICT, WITHOUT ROWID;",
    // 53: What the lists of chats show beside the last words (DECISIONS G63 to G68): how many unread messages name the
    // person, WhatsApp's favourites in their order, how long new messages of a chat stay; when a message disappears;
    // and Discord's servers, each with its picture, its channel groups, its roles and its own emoji (`said`, in JSON).
    "ALTER TABLE linked_chats ADD COLUMN mentions INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE linked_chats ADD COLUMN favourite INTEGER;               -- its place among them; NULL: it is none
     ALTER TABLE linked_chats ADD COLUMN lasting INTEGER NOT NULL DEFAULT 0;  -- in seconds; 0: for good
     ALTER TABLE linked_chats ADD COLUMN read_to TEXT;                    -- the message up to which it was read (Discord)
     ALTER TABLE linked_messages ADD COLUMN expires INTEGER;
     CREATE INDEX linked_messages_by_end ON linked_messages (expires) WHERE expires IS NOT NULL;
     CREATE TABLE linked_places (
        account  TEXT NOT NULL REFERENCES linked_accounts (id) ON DELETE CASCADE,
        id       TEXT NOT NULL,
        name     TEXT NOT NULL,
        position INTEGER NOT NULL DEFAULT 0,
        said     TEXT NOT NULL DEFAULT '{}',
        PRIMARY KEY (account, id)
     ) STRICT;
     -- Who has one of the person's own messages and who read it, in a WhatsApp group (DECISIONS G68).
     CREATE TABLE linked_receipts (
        account TEXT NOT NULL,
        chat    TEXT NOT NULL,
        id      TEXT NOT NULL,
        who     TEXT NOT NULL,
        state   TEXT NOT NULL,
        at      INTEGER NOT NULL,
        PRIMARY KEY (account, chat, id, who),
        FOREIGN KEY (account, chat, id) REFERENCES linked_messages (account, chat, id) ON DELETE CASCADE ON UPDATE CASCADE
     ) STRICT, WITHOUT ROWID;",
];

pub struct Db {
    conn: Mutex<Connection>,
    /// Where it is, to be read beside the connection above. None in memory.
    file: Option<PathBuf>,
}

/// How many changes this Demido knows: the number its own database carries.
pub fn known() -> i64 {
    MIGRATIONS.len() as i64
}

fn reader(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    Ok(conn)
}

fn number(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0))
}

/// How many changes a database file has had, read without changing it. `None`: there is no file yet, or nothing in it.
pub fn version_of(path: &Path) -> Result<Option<i64>> {
    match std::fs::metadata(path) {
        Ok(file) if file.len() == 0 => return Ok(None),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let read = |conn: Connection| -> Result<(i64, i64)> { Ok((number(&conn)?, conn.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?)) };
    let (version, things) = reader(path).and_then(read).map_err(|e| damaged(path, e))?;
    Ok((version > 0 || things > 0).then_some(version))
}

/// A file that is no database any more, said so that a person knows what to do.
fn damaged(path: &Path, e: Error) -> Error {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    match &e {
        Error::Db(rusqlite::Error::SqliteFailure(f, _)) if matches!(f.code, NotADatabase | DatabaseCorrupt) => {
            let copies = copies(path).into_iter().map(|(_, copy)| copy.display().to_string()).collect::<Vec<_>>().join(", ");
            let copies = if copies.is_empty() { "There is no copy of it.".to_string() } else { format!("Copies made before updates: {copies}.") };
            Error::Other(format!("Demido's database, {}, is damaged and cannot be read ({e}). It was left as it is. {copies}", path.display()))
        }
        _ => e,
    }
}

/// The copies made before a change, the newest first, each with how many changes it has had: `demido.db.v43`.
fn copies(path: &Path) -> Vec<(i64, PathBuf)> {
    let Some(start) = path.file_name().and_then(|n| n.to_str()).map(|n| format!("{n}.v")) else { return Vec::new() };
    let number = |p: &PathBuf| p.file_name()?.to_str()?.strip_prefix(&start)?.parse::<i64>().ok();
    let mut found: Vec<(i64, PathBuf)> = path.parent().and_then(|p| std::fs::read_dir(p).ok()).into_iter().flatten().flatten().map(|e| e.path()).filter_map(|p| number(&p).map(|n| (n, p))).collect();
    found.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    found
}

/// The copy a Demido that knows `knows` changes can read, and when it was made (milliseconds since 1970).
pub fn copy_for(path: &Path, knows: i64) -> Option<(PathBuf, i64)> {
    let (_, copy) = copies(path).into_iter().find(|(n, _)| *n <= knows)?;
    let made = std::fs::metadata(&copy).and_then(|m| m.modified()).ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((copy, made.as_millis() as i64))
}

/// When a copy was made, as a person reads it.
pub fn made_on(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%-d %B %Y at %H:%M").to_string()).unwrap_or_default()
}

/// Whether a disk with so much free takes a copy. One that does not say how much it has is tried.
fn fits(free: Option<u64>, needs: u64) -> Result<()> {
    let mb = |bytes: u64| bytes.div_ceil(1024 * 1024);
    match free {
        Some(free) if free < needs + SPARE => Err(Error::Other(format!("The disk has {} MB free, and it needs {} MB.", mb(free), mb(needs + SPARE)))),
        _ => Ok(()),
    }
}

/// Copies a database that has had `version` changes, as it is at this moment, also while it is written to, to a file
/// only this user may read: whole and checked, or not at all.
pub fn copy_whole(from: &Path, to: &Path, version: i64) -> Result<()> {
    let needs = [from.to_path_buf(), beside(from, "-wal")].iter().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum();
    fits(to.parent().and_then(crate::system::free_bytes), needs)?;
    let new = to.with_file_name(format!(".demido-{}.new", uuid::Uuid::new_v4().simple()));
    let made = (|| -> Result<()> {
        // SQLite writes into an empty file that is there: made here, so that nobody else can read it at any moment.
        files::write_private(&new, "")?;
        let name = new.to_str().ok_or_else(|| Error::Other("Its folder has a name SQLite cannot take.".into()))?;
        reader(from)?.execute("VACUUM INTO ?1", [name])?;
        // SQLite leaves it to the system when this reaches the disk: a copy that a power cut can empty is none.
        std::fs::OpenOptions::new().write(true).open(&new)?.sync_all()?;
        sound(&new, version)?;
        files::replace(&new, to)?;
        files::settle(to);
        Ok(())
    })();
    if made.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    made
}

/// Whether a copy is a whole database with so many changes.
fn sound(copy: &Path, version: i64) -> Result<()> {
    let conn = reader(copy)?;
    let said: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if said != "ok" || number(&conn)? != version {
        return Err(Error::Other(format!("The copy {} is not whole ({said}).", copy.display())));
    }
    Ok(())
}

/// `demido.db-wal` for `demido.db`.
fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    PathBuf::from(name)
}

/// Copies the database before this Demido changes it, and forgets the oldest copies.
fn copy_before(path: &Path, from: i64) -> Result<()> {
    if let Err(e) = copy_whole(path, &beside(path, &format!(".v{from}")), from) {
        // Another Demido (the command line beside the server) was first: it copied it, and changed it.
        if version_of(path)? != Some(from) {
            return Ok(());
        }
        return Err(Error::Other(format!("This version of Demido changes the database, and copies it first. The copy could not be made: {e} Nothing was changed.")));
    }
    // Never the one just made, whatever lies beside it.
    for (_, old) in copies(path).into_iter().filter(|(n, _)| *n != from).skip(COPIES_KEPT - 1) {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

/// Whether `put_back` has something to give: the database as it is, or a whole copy.
pub fn can_put_back(path: &Path, knows: i64) -> Result<bool> {
    if version_of(path)?.is_none_or(|now| now <= knows) {
        return Ok(true);
    }
    let whole = |copy: &Path| version_of(copy).and_then(|v| sound(copy, v.unwrap_or_default())).is_ok();
    Ok(copy_for(path, knows).is_some_and(|(copy, _)| whole(&copy)))
}

/// Gives a Demido that knows `knows` changes a database it can read. When the one that is there has had more, the copy
/// made before those takes its place, and the newer one, with all that was written since, is kept beside: where, is
/// given back. Nobody may have it open. A power cut leaves the one or the other in place, whole, and never none.
pub fn put_back(path: &Path, knows: i64) -> Result<Option<PathBuf>> {
    let Some(now) = version_of(path)?.filter(|now| *now > knows) else { return Ok(None) };
    let (copy, _) = copy_for(path, knows).ok_or_else(|| Error::Other(format!("There is no copy of the database that version can read, so {} was left as it is.", path.display())))?;
    sound(&copy, version_of(&copy)?.unwrap_or_default())?;
    // What is not in the file itself yet (`-wal`) is brought into it: it would be lost to the one that is kept, and
    // read as a part of the one that takes its place.
    let alone = {
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.query_row("PRAGMA journal_mode = DELETE", [], |r| r.get::<_, String>(0)).is_ok_and(|mode| mode == "delete")
    };
    if !alone || beside(path, "-wal").exists() {
        return Err(Error::Busy("The database is open in another Demido: stop that one first.".into()));
    }
    let kept = (1..).map(|n| beside(path, &format!(".kept-v{now}{}", if n == 1 { String::new() } else { format!("-{n}") }))).find(|p| p.symlink_metadata().is_err()).expect("a free name");
    // The same file by a second name where the disk can, which takes no room and no time; else a copy of it.
    std::fs::hard_link(path, &kept).or_else(|_| files::copy(path, &kept).map(|_| ()))?;
    files::settle(&kept);
    if let Err(e) = files::copy(&copy, path) {
        // The newer one is still in its place, and this is tried again at each start: another copy of it would stay each time.
        let _ = std::fs::remove_file(&kept);
        return Err(e.into());
    }
    Ok(Some(kept))
}

/// Makes the changes this Demido knows to a copy of a database that is thrown away after: whether it could go on with
/// it. How many changes it has had then.
pub fn try_on(copy: &Path) -> Result<i64> {
    if let Some(version) = version_of(copy)?.filter(|v| *v > known()) {
        return Err(Error::Other(too_new(copy, version)));
    }
    Db::prepare(Connection::open(copy)?)?;
    sound(copy, known())?;
    Ok(known())
}

/// Said of a database that a newer Demido changed.
fn too_new(path: &Path, version: i64) -> String {
    let program = std::env::current_exe().map_or_else(|_| "demido".to_string(), |p| format!("\"{}\"", p.display()));
    let back =
        copy_for(path, known()).map_or_else(String::new, |(_, made)| format!(" Or go on with this version from the copy made before that update, on {}: {program} update --back", made_on(made)));
    format!(
        "A newer Demido has used the database in {} (it has had {version} changes, and this Demido, {}, knows {}). It was left as it is. Install the newest Demido: {}.{back}",
        path.parent().unwrap_or(path).display(),
        crate::VERSION,
        known(),
        crate::updates::RELEASES
    )
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        match version_of(path)? {
            Some(version) if version > known() => return Err(Error::Other(too_new(path, version))),
            Some(version) if version < known() => copy_before(path, version)?,
            _ => {}
        }
        Ok(Self { file: Some(path.to_path_buf()), ..Self::prepare(Connection::open(path)?)? })
    }

    /// A database that lives in memory and vanishes with the process. For tests.
    pub fn memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(conn: Connection) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL;")?;
        while number(&conn)? < known() {
            // Asked again with the file in hand: the command line and the server may both have found it to be changed.
            let change = Transaction::new_unchecked(&conn, TransactionBehavior::Immediate)?;
            let done = number(&change)?;
            if let Some(sql) = MIGRATIONS.get(done as usize) {
                // On a line of its own: a migration that ends in a comment must not swallow what comes after it.
                change.execute_batch(&format!("{sql}\n; PRAGMA user_version = {};", done + 1))?;
            }
            change.commit()?;
        }
        Ok(Self { conn: Mutex::new(conn), file: None })
    }

    /// Runs `f` with the connection. Keep it short: one connection serves everyone.
    pub fn with<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        Ok(f(&conn)?)
    }

    /// Runs `f`, which reads for long (a search through every message), with a connection of its own that can only
    /// read: nobody waits for it. In memory there is only the one.
    pub fn reading<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T> {
        let Some(file) = &self.file else { return self.with(f) };
        Ok(f(&reader(file)?)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_file_gets_every_migration_once() {
        let db = Db::memory().unwrap();
        let version: i64 = db.with(|c| c.query_row("PRAGMA user_version", [], |r| r.get(0))).unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
        let tables: i64 =
            db.with(|c| c.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('settings', 'events', 'sessions', 'messages', 'summaries')", [], |r| r.get(0))).unwrap();
        assert_eq!(tables, 5);
    }

    /// A database as an earlier Demido left it, `behind` changes ago, with one setting in it. Its connection, so that what
    /// was written last is not in the file itself yet.
    fn earlier(path: &Path, behind: usize) -> Connection {
        let conn = Connection::open(path).unwrap();
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())).unwrap();
        for (i, sql) in MIGRATIONS[..MIGRATIONS.len() - behind].iter().enumerate() {
            conn.execute_batch(&format!("{sql}\n; PRAGMA user_version = {};", i + 1)).unwrap();
        }
        conn.execute("INSERT INTO settings (key, value, updated_at) VALUES ('a', '1', 1)", []).unwrap();
        conn
    }

    fn settings_in(path: &Path) -> Vec<String> {
        let conn = reader(path).unwrap();
        let mut read = conn.prepare("SELECT key FROM settings ORDER BY key").unwrap();
        read.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut all: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        all.sort();
        all
    }

    #[test]
    fn a_database_is_copied_whole_before_it_is_changed_and_the_two_newest_copies_stay() {
        let dir = crate::testing::TempDir::new("demido-db-copy");
        let path = dir.join("demido.db");
        let before = known() - 1;
        for old in [1, 2] {
            std::fs::write(dir.join(format!("demido.db.v{old}")), "a copy made long ago").unwrap();
        }
        let open_still = earlier(&path, 1);
        let db = Db::open(&path).unwrap();
        assert_eq!(db.with(number).unwrap(), known());
        let copy = dir.join(format!("demido.db.v{before}"));
        assert_eq!((version_of(&copy).unwrap(), settings_in(&copy)), (Some(before), vec!["a".to_string()]), "as it was, with what was written last");
        assert_eq!(copies(&path).into_iter().map(|(n, _)| n).collect::<Vec<_>>(), [before, 2]);
        assert!(!names(&dir).iter().any(|n| n.ends_with(".new")), "{:?}", names(&dir));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&copy).unwrap().permissions().mode() & 0o777, 0o600);
        }
        drop((open_still, db));
        // Nothing to change: nothing is copied. Nor is a new database.
        std::fs::remove_file(&copy).unwrap();
        drop(Db::open(&path).unwrap());
        assert!(!copy.exists());
        let fresh = crate::testing::TempDir::new("demido-db-copy");
        drop(Db::open(&fresh.join("demido.db")).unwrap());
        assert_eq!(names(&fresh), ["demido.db"]);
    }

    #[test]
    fn the_copy_just_made_stays_whatever_copies_lie_there() {
        let dir = crate::testing::TempDir::new("demido-db-copy");
        let path = dir.join("demido.db");
        // An older database was put here by hand, beside the copies of newer ones.
        for newer in [known(), known() + 1] {
            std::fs::write(dir.join(format!("demido.db.v{newer}")), "a copy of a newer one").unwrap();
        }
        drop(earlier(&path, 1));
        drop(Db::open(&path).unwrap());
        assert_eq!(copies(&path).into_iter().map(|(n, _)| n).collect::<Vec<_>>(), [known() + 1, known() - 1]);
    }

    #[test]
    fn a_copy_is_tried_on_without_another_copy_of_it() {
        let dir = crate::testing::TempDir::new("demido-db-try");
        let path = dir.join("trial.db");
        drop(earlier(&path, 2));
        assert_eq!(try_on(&path).unwrap(), known());
        assert_eq!(settings_in(&path), ["a"]);
        assert!(copies(&path).is_empty());
        // One that this Demido cannot use is said to be so.
        Connection::open(&path).unwrap().execute_batch(&format!("PRAGMA user_version = {};", known() + 1)).unwrap();
        assert!(try_on(&path).is_err());
    }

    #[test]
    fn without_a_copy_a_database_is_not_changed() {
        let dir = crate::testing::TempDir::new("demido-db-copy");
        let path = dir.join("demido.db");
        drop(earlier(&path, 1));
        // The copy cannot take its place: a folder has its name.
        std::fs::create_dir(dir.join(format!("demido.db.v{}", known() - 1))).unwrap();
        let said = Db::open(&path).err().expect("refused").to_string();
        assert!(said.contains("The copy could not be made") && said.ends_with("Nothing was changed."), "{said}");
        assert_eq!(version_of(&path).unwrap(), Some(known() - 1));
        assert!(!names(&dir).iter().any(|n| n.ends_with(".new")), "{:?}", names(&dir));
        // A disk that is too full.
        let said = fits(Some(70 * 1024 * 1024), 10 * 1024 * 1024).unwrap_err().to_string();
        assert_eq!(said, "The disk has 70 MB free, and it needs 74 MB.");
        assert!(fits(Some(75 * 1024 * 1024), 10 * 1024 * 1024).is_ok() && fits(None, u64::MAX / 2).is_ok());
    }

    #[test]
    fn a_database_of_a_newer_demido_is_refused_with_a_sentence_and_not_touched() {
        let dir = crate::testing::TempDir::new("demido-db-newer");
        let path = dir.join("demido.db");
        drop(Db::open(&path).unwrap());
        Connection::open(&path).unwrap().execute_batch(&format!("PRAGMA user_version = {};", known() + 1)).unwrap();
        let was = std::fs::read(&path).unwrap();
        let said = Db::open(&path).err().expect("refused").to_string();
        assert!(said.starts_with("A newer Demido has used the database in") && said.contains("It was left as it is.") && !said.contains("--back"), "{said}");
        assert_eq!(std::fs::read(&path).unwrap(), was);
        // With a copy it can read, it says how to go on with that one.
        drop(earlier(&dir.join(format!("demido.db.v{}", known() - 1)), 1));
        let said = Db::open(&path).err().expect("refused").to_string();
        assert!(said.contains("the copy made before that update") && said.ends_with("update --back"), "{said}");
        // What is no database is not written over either.
        std::fs::write(&path, "x".repeat(4096)).unwrap();
        let said = Db::open(&path).err().expect("refused").to_string();
        assert!(said.contains("is damaged and cannot be read") && said.contains(&format!("demido.db.v{}", known() - 1)), "{said}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "x".repeat(4096));
    }

    #[test]
    fn an_older_demido_gets_its_copy_back_and_what_was_written_since_is_kept() {
        let dir = crate::testing::TempDir::new("demido-db-back");
        let path = dir.join("demido.db");
        drop(earlier(&path, 1));
        let db = Db::open(&path).unwrap();
        db.with(|c| c.execute("INSERT INTO settings (key, value, updated_at) VALUES ('b', '2', 2)", [])).unwrap();
        // Still open: nothing is moved under it.
        assert!(matches!(put_back(&path, known() - 1), Err(Error::Busy(_))));
        assert_eq!(version_of(&path).unwrap(), Some(known()));
        drop(db);
        // One that can read it as it is keeps it.
        assert_eq!(put_back(&path, known()).unwrap(), None);
        let kept = put_back(&path, known() - 1).unwrap().expect("a copy took its place");
        assert_eq!((version_of(&path).unwrap(), settings_in(&path)), (Some(known() - 1), vec!["a".to_string()]));
        assert_eq!((version_of(&kept).unwrap(), settings_in(&kept)), (Some(known()), vec!["a".to_string(), "b".to_string()]));
        // Done again, after a power cut say: it is done already.
        assert_eq!(put_back(&path, known() - 1).unwrap(), None);
        // Without a copy nothing is moved.
        drop(Db::open(&path).unwrap());
        for (_, copy) in copies(&path) {
            std::fs::remove_file(copy).unwrap();
        }
        assert!(put_back(&path, known() - 1).unwrap_err().to_string().contains("There is no copy"));
        assert_eq!(version_of(&path).unwrap(), Some(known()));
    }

    #[test]
    fn a_way_back_that_fails_leaves_nothing_however_often_it_is_tried() {
        let dir = crate::testing::TempDir::new("demido-db-back-fails");
        let path = dir.join("demido.db");
        drop(earlier(&path, 1));
        drop(Db::open(&path).unwrap());
        Connection::open(&path).unwrap().query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(())).unwrap();
        let before = names(&dir);
        // A file marked read-only is not written over; a full disk ends the same way.
        let may_write = std::fs::metadata(&path).unwrap().permissions();
        let mut only_read = may_write.clone();
        only_read.set_readonly(true);
        std::fs::set_permissions(&path, only_read).unwrap();
        for _ in 0..2 {
            assert!(put_back(&path, known() - 1).is_err());
        }
        std::fs::set_permissions(&path, may_write).unwrap();
        assert_eq!((names(&dir), version_of(&path).unwrap()), (before, Some(known())));
    }

    #[test]
    fn two_that_find_a_database_to_change_change_it_once() {
        let dir = crate::testing::TempDir::new("demido-db-two");
        let path = dir.join("demido.db");
        drop(earlier(&path, 2));
        std::thread::scope(|s| {
            let both = [(); 2].map(|()| s.spawn(|| Db::open(&path).map(drop)));
            for opened in both {
                opened.join().unwrap().unwrap();
            }
        });
        assert_eq!(version_of(&path).unwrap(), Some(known()));
        assert_eq!(version_of(&dir.join(format!("demido.db.v{}", known() - 2))).unwrap(), Some(known() - 2), "the copy is of before, whoever came second");
    }

    #[test]
    fn a_long_read_holds_nobody_up_and_can_change_nothing() {
        let dir = crate::testing::TempDir::new("demido-db-reading");
        let db = Db::open(&dir.join("demido.db")).unwrap();
        db.with(|c| c.execute("INSERT INTO settings (key, value, updated_at) VALUES ('a', '1', 1)", [])).unwrap();
        db.reading(|c| {
            let count = |c: &Connection| c.query_row("SELECT count(*) FROM settings", [], |r| r.get::<_, i64>(0));
            assert_eq!(count(c)?, 1);
            // Written while it reads, on the one connection: it neither waits nor is waited for.
            db.with(|w| w.execute("INSERT INTO settings (key, value, updated_at) VALUES ('b', '2', 2)", [])).unwrap();
            assert_eq!(count(c)?, 2);
            assert!(c.execute("DELETE FROM settings", []).is_err(), "it only reads");
            Ok(())
        })
        .unwrap();
    }

    /// Whoever deletes a row makes SQLite look for all that hangs on it. Without an index it reads the whole table, once for
    /// each row deleted, on the one connection everybody uses.
    #[test]
    fn whatever_hangs_on_another_table_is_found_by_an_index() {
        let bare: Vec<String> = Db::memory()
            .unwrap()
            .with(|c| {
                c.prepare(
                    "SELECT m.name || '.' || f.\"from\" FROM sqlite_master m, pragma_foreign_key_list(m.name) f
                     WHERE m.type = 'table' AND f.seq = 0 AND NOT EXISTS (
                        SELECT 1 FROM pragma_index_list(m.name) i, pragma_index_info(i.name) c WHERE i.partial = 0 AND c.seqno = 0 AND c.name = f.\"from\")",
                )?
                .query_map([], |r| r.get(0))?
                .collect()
            })
            .unwrap();
        assert!(bare.is_empty(), "no index on {}", bare.join(", "));
    }

    /// Mail an earlier Demido kept: the list stays as it was until the server is asked, and only what it could not read
    /// is read once more.
    #[test]
    fn mail_kept_before_its_list_was_known_is_put_in_order() {
        let conn = Connection::open_in_memory().unwrap();
        let at = MIGRATIONS.iter().position(|m| m.contains("ADD COLUMN place INTEGER")).unwrap();
        for (i, sql) in MIGRATIONS[..at].iter().enumerate() {
            conn.execute_batch(&format!("{sql}\n; PRAGMA user_version = {};", i + 1)).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO email_accounts (id, address, label, preset, imap_host, imap_port, smtp_host, smtp_port, username, created_at) VALUES ('a', 'a@b.c', '', 'other', 'h', 1, 'h', 1, 'a', 1);
             INSERT INTO email_pop_ids (account, uidl, uid) VALUES ('a', 'x', 4), ('a', 'y', 9);
             INSERT INTO email_messages (account, folder, uid_validity, uid, from_who, to_who, subject, date, seen, size, kept_at, text, files) VALUES
                ('a', 'INBOX', 7, 1, 'Ada', 'me@x.y', 'Fine', 5, 1, 1, 1, 'Fine', '[]'),
                ('a', 'INBOX', 7, 2, 'Ada', 'me@x.y', char(27) || '$B2q5D', 5, 1, 1, 1, NULL, NULL),
                ('a', 'INBOX', 7, 3, char(65533), 'me', 'Hello', 5, 1, 1, 1, 'Fine', '[]'),
                ('a', 'INBOX', 7, 4, 'Ada', 'me', 'No date', NULL, 1, 1, 1, 'a' || char(65533), '[]'),
                ('a', 'INBOX', 7, 5, 'Ada', 'me@x.y, you@x.y', 'A file', 5, 1, 1, 1, 'Fine', '[\"\\u001b$B2q\"]'),
                ('a', 'INBOX', 7, 6, 'ada@bank.example, x <eve@evil.example>', 'me@x.y', 'A name', 5, 1, 1, 1, 'Fine', '[]'),
                ('a', 'INBOX', 7, 7, 'Ada', 'me@x.y, Lovelace, Ada <ada@x.y>', 'A name', 5, 1, 1, 1, 'Fine', '[]');",
        )
        .unwrap();
        let db = Db::prepare(conn).unwrap();
        let rows: Vec<(i64, bool, bool)> =
            db.with(|c| c.prepare("SELECT place, head_again, text_again FROM email_messages ORDER BY uid")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()).unwrap();
        assert_eq!(rows, [(1, false, false), (2, true, false), (3, true, false), (4, true, true), (5, false, true), (6, true, false), (7, true, false)]);
        assert_eq!(db.with(|c| c.query_row("SELECT pop_next FROM email_accounts", [], |r| r.get::<_, i64>(0))).unwrap(), 10);
    }

    /// Runs the migrations from one to another, as `prepare` does.
    fn migrate(conn: &Connection, from: usize, to: usize) {
        for sql in &MIGRATIONS[from..to] {
            conn.execute_batch(&format!("BEGIN; {sql}\n; COMMIT;")).unwrap();
        }
    }

    #[test]
    fn files_two_chats_shared_are_forgotten_and_what_may_be_missing_in_old_chats_is_noted() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        let this = MIGRATIONS.iter().position(|sql| sql.contains("CREATE TABLE linked_sends")).unwrap();
        migrate(&conn, 0, this);
        for (id, service) in [("t", "telegram"), ("w", "whatsapp")] {
            conn.execute("INSERT INTO linked_accounts (id, service, name, handle, me, state, created_at) VALUES (?1, ?2, 'Mia', '', '7', 'linked', 1)", [id, service]).unwrap();
        }
        let line = |account: &str, chat: &str, id: &str, at: i64, file: Option<&str>, extra: Option<&str>| {
            conn.execute(
                "INSERT INTO linked_messages (account, chat, id, from_id, from_name, mine, text, at, file, extra) VALUES (?1, ?2, ?3, '9', 'Ada', 0, 'x', ?4, ?5, ?6)",
                rusqlite::params![account, chat, id, at, file, extra],
            )
            .unwrap();
        };
        // Two channels, a message 9 and a message 10 of one second; one file's name for two of them.
        for chat in ["-1000000000001", "-1000000000002"] {
            line("t", chat, "9", 1000, Some("9.jpg"), None);
            line("t", chat, "10", 1000, None, None);
        }
        line("t", "-1000000000001", "11", 2000, Some("11.jpg"), None);
        line("t", "5", "12", 1000, None, None);
        line("t", "secret:4", "13", 1000, None, None);
        line("t", "secret:4", "14", 2000, None, None);
        line("w", "1@s.whatsapp.net", "3EB01", 1000, None, None);
        line("w", "1@s.whatsapp.net", "3EB02", 2000, None, None);
        // A forum: its topics have gaps of their own.
        conn.execute("INSERT INTO linked_chats (account, id, name, kind, extra) VALUES ('t', '-1000000000003', 'Forum', 'group', '{\"forum\":true}')", []).unwrap();
        line("t", "-1000000000003", "20", 1000, None, Some("{\"topic\":\"20\"}"));
        line("t", "-1000000000003", "21", 2000, None, Some("{\"topic\":\"20\"}"));
        line("t", "-1000000000003", "22", 3000, None, None);
        migrate(&conn, this, MIGRATIONS.len());
        let files: Vec<Option<String>> =
            conn.prepare("SELECT file FROM linked_messages WHERE account = 't' AND id IN ('9', '11') ORDER BY id, chat").unwrap().query_map([], |r| r.get(0)).unwrap().map(|f| f.unwrap()).collect();
        assert_eq!(files, [Some("11.jpg".to_string()), None, None], "a name of one message stays, one of two is forgotten");
        let gaps: Vec<(String, String, String, String)> = conn
            .prepare("SELECT chat, topic, after_id, before_id FROM linked_gaps ORDER BY chat, topic")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .map(|g| g.unwrap())
            .collect();
        let gap = |chat: &str, topic: &str, after: &str, before: &str| (chat.to_string(), topic.to_string(), after.to_string(), before.to_string());
        assert_eq!(gaps, [gap("-1000000000001", "", "9", "11"), gap("-1000000000002", "", "9", "10"), gap("-1000000000003", "", "20", "22"), gap("-1000000000003", "20", "20", "21")]);
    }
}
