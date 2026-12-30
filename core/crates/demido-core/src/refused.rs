//! What a chat service answers when something does not go, in words for the person (`connection` does it for a connection
//! that breaks). The services and the computers speak to programs: `CHAT_WRITE_FORBIDDEN`, `(403 Forbidden)`, `os error
//! 104`. A person is told what it means for them and what they can do about it, and never that text: it goes to Demido's own
//! log, for whoever helps them.

use serde_json::Value;

use crate::Error;
use crate::connection::in_words;

/// An error with everything it came from: what the system said is in the last of them.
pub(crate) fn whole(e: &(dyn std::error::Error + 'static)) -> String {
    let (mut said, mut at) = (e.to_string(), e.source());
    while let Some(cause) = at {
        said.push_str(": ");
        said.push_str(&cause.to_string());
        at = cause.source();
    }
    said
}

/// Words for the person where a program gave its own: those go to the log.
pub(crate) fn logged(words: impl Into<String>, said: &dyn std::fmt::Display) -> String {
    let words = words.into();
    tracing::warn!("{words} {said}");
    words
}

/// A service that was not reached, or that broke off. An error of `reqwest` is given without its address: a bot's has its
/// token in it.
pub(crate) fn not_reached(service: &str, e: &(dyn std::error::Error + 'static)) -> Error {
    let said = whole(e);
    tracing::info!("{service} was not reached: {said}");
    Error::Net(in_words(service, false, &Error::Net(said)))
}

/// The connection broke while a message was on its way: nobody knows whether it arrived.
pub(crate) fn broke_sending(service: &str, said: &str, then: &str) -> Error {
    tracing::info!("the connection to {service} broke while a message was being sent: {said}");
    Error::Unsure(format!("The connection to {service} broke while the message was being sent, so it is not known whether it arrived. {then}"))
}

/// A file that did not reach a service.
pub(crate) fn not_uploaded(service: &str, e: &(dyn std::error::Error + 'static)) -> Error {
    tracing::info!("a file could not be uploaded to {service}: {}", whole(e));
    Error::Net(format!("The file could not be uploaded to {service}. Try again."))
}

/// Telegram's word for why not, and its number.
pub(crate) fn telegram(name: &str, code: i32) -> String {
    tracing::info!("Telegram said no: {name} ({code})");
    let words = match name {
        "CHAT_WRITE_FORBIDDEN" | "CHAT_SEND_PLAIN_FORBIDDEN" | "CHAT_GUEST_SEND_FORBIDDEN" | "CHAT_RESTRICTED" => "You may not write in this chat.",
        "USER_BANNED_IN_CHANNEL" => "Telegram does not let this account write in public groups now. Telegram's own SpamBot says why, and until when.",
        "PEER_FLOOD" => "Telegram limits this account now, because it wrote to too many people who do not know it. Telegram's own SpamBot says until when.",
        "USER_IS_BLOCKED" => "This person has blocked you.",
        "YOU_BLOCKED_USER" => "You have blocked this person. Unblock them first.",
        "INPUT_USER_DEACTIVATED" => "This person has deleted their account.",
        "PRIVACY_PREMIUM_REQUIRED" => "This person takes messages only from their contacts, and from people with Telegram Premium.",
        "ALLOW_PAYMENT_REQUIRED" => "This person asks for Telegram Stars from people they do not know. Write to them in Telegram's own app.",
        "VOICE_MESSAGES_FORBIDDEN" => "This person does not take voice messages.",
        "USER_PRIVACY_RESTRICTED" | "USER_NOT_MUTUAL_CONTACT" => "This person's privacy settings do not allow it.",
        "CHAT_ADMIN_REQUIRED" | "RIGHT_FORBIDDEN" | "CHAT_ADMIN_INVITE_REQUIRED" | "ADMIN_RANK_INVALID" => "Only an admin of this chat with the right for it can do that.",
        "CHANNEL_PRIVATE" | "CHAT_FORBIDDEN" | "USER_NOT_PARTICIPANT" | "CHANNEL_INVALID" | "CHAT_ID_INVALID" | "PEER_ID_INVALID" => "You are not in this chat any more, or it is gone.",
        "TOPIC_CLOSED" => "This topic is closed.",
        "TOPIC_DELETED" => "This topic is gone.",
        "MESSAGE_TOO_LONG" | "MEDIA_CAPTION_TOO_LONG" => "This is too long for one message.",
        "MESSAGE_EDIT_TIME_EXPIRED" => "This message is too old to be changed.",
        "MESSAGE_NOT_MODIFIED" => "The message says that already.",
        "MESSAGE_AUTHOR_REQUIRED" => "Only the person who wrote it can change it.",
        "MESSAGE_ID_INVALID" | "MSG_ID_INVALID" | "MESSAGE_IDS_EMPTY" | "REPLY_MESSAGE_ID_INVALID" => "That message is no longer there.",
        "MESSAGE_DELETE_FORBIDDEN" => "You may not delete this message.",
        "CHAT_FORWARDS_RESTRICTED" => "This chat does not let its messages be forwarded.",
        "REACTION_INVALID" | "REACTIONS_TOO_MANY" | "REACTION_EMPTY" => "This chat does not take that reaction.",
        "PREMIUM_ACCOUNT_REQUIRED" => "That needs Telegram Premium.",
        "PHOTO_INVALID_DIMENSIONS" | "PHOTO_EXT_INVALID" | "PHOTO_INVALID" | "IMAGE_PROCESS_FAILED" | "PHOTO_SAVE_FILE_INVALID" | "PHOTO_CROP_SIZE_SMALL" => {
            "Telegram cannot use this picture. It can be sent as a document."
        }
        "MEDIA_INVALID" | "MEDIA_EMPTY" | "VIDEO_CONTENT_TYPE_INVALID" => "Telegram cannot use this file in this way. It can be sent as a document.",
        "FILE_PARTS_INVALID" | "FILE_PART_SIZE_INVALID" | "FILE_PART_X_MISSING" | "FILE_PART_MISSING" => "The file did not arrive whole. Try again.",
        "SCHEDULE_DATE_TOO_LATE" => "Telegram takes messages for a year ahead at most.",
        "SCHEDULE_TOO_MUCH" => "As many messages are planned in this chat as Telegram allows.",
        "MESSAGE_POLL_CLOSED" => "This poll is closed.",
        "REVOTE_NOT_ALLOWED" => "A vote in this poll cannot be changed.",
        "PINNED_DIALOGS_TOO_MUCH" => "As many chats are pinned as Telegram allows.",
        "USERS_TOO_MUCH" => "This group is full.",
        "USER_ALREADY_PARTICIPANT" => "They are in this chat already.",
        "CHANNELS_TOO_MUCH" => "You are in as many groups and channels as Telegram allows.",
        "USER_CHANNELS_TOO_MUCH" => "That person is in as many groups and channels as Telegram allows.",
        "INVITE_HASH_EXPIRED" | "INVITE_HASH_INVALID" | "INVITE_HASH_EMPTY" => "That invite link does not work any more.",
        "INVITE_REQUEST_SENT" => "You have asked to join. An admin decides.",
        "CHAT_NOT_MODIFIED" => "It is that way already.",
        "ABOUT_TOO_LONG" | "CHAT_ABOUT_TOO_LONG" => "That description is too long.",
        "STICKERSET_INVALID" | "STICKER_DOCUMENT_INVALID" => "That sticker is no longer there.",
        "PARTICIPANT_VERSION_OUTDATED" => "The other person's Telegram is too old for this call.",
        "PHONE_NUMBER_INVALID" => "Telegram does not know this phone number. Write it with its country code.",
        "PHONE_NUMBER_BANNED" => "Telegram has closed the account of this number.",
        "PHONE_NUMBER_UNOCCUPIED" => "This number has no Telegram account. Make one in Telegram's own app first.",
        "API_ID_INVALID" | "API_ID_PUBLISHED_FLOOD" => "The api_id and the api_hash do not belong together. Copy both again from my.telegram.org.",
        "PHONE_CODE_EXPIRED" | "PHONE_CODE_EMPTY" | "PHONE_CODE_HASH_EMPTY" => "That code is too old. Remove the account here, and ask for a new code.",
        "PHONE_CODE_INVALID" => "That code is not the one Telegram sent.",
        "PASSWORD_HASH_INVALID" => "That password is not the account's.",
        "Timeout" | "TIMEOUT" => "Telegram did not answer in time.",
        _ if code.abs() >= 500 => "Telegram has a problem of its own now. Try again in a little while.",
        _ => {
            // `CHAT_SEND_PHOTOS_FORBIDDEN`: what this group does not take.
            let kind = name.strip_prefix("CHAT_SEND_").and_then(|rest| rest.strip_suffix("_FORBIDDEN")).map(|kind| match kind {
                "PHOTOS" => "pictures",
                "VIDEOS" => "videos",
                "ROUNDVIDEOS" => "round videos",
                "AUDIOS" => "music",
                "VOICES" => "voice messages",
                "DOCS" => "documents",
                "STICKERS" => "stickers",
                "GIFS" => "GIFs",
                "POLL" | "POLLS" => "polls",
                _ => "files",
            });
            return match kind {
                Some(kind) => format!("You may not send {kind} in this chat."),
                None => "Telegram did not allow it. Its own app may say why.".into(),
            };
        }
    };
    words.into()
}

/// What Telegram answers a bot: a number, and a line for who made the bot.
pub(crate) fn telegram_bot(code: i64, said: &str) -> String {
    tracing::info!("Telegram said no to a bot: {code}: {said}");
    let lower = said.to_lowercase();
    let any = |of: &[&str]| of.iter().any(|w| lower.contains(w));
    let words = if any(&["blocked by the user"]) {
        "You stopped this bot in Telegram. Open its chat there, and press Start."
    } else if any(&["initiate conversation"]) {
        "A bot cannot write first. Open its chat in Telegram, and press Start."
    } else if any(&["deactivated"]) {
        "This person has deleted their account."
    } else if any(&["chat not found", "kicked", "not a member"]) {
        "This bot is not in that chat any more, or the chat is gone."
    } else if any(&["too long"]) {
        "This is too long for one message."
    } else if code >= 500 {
        "Telegram has a problem of its own now. Try again in a little while."
    } else {
        "Telegram did not allow it."
    };
    words.into()
}

/// Discord's answer that something is not done. Its own words are in English and mostly for a person; the numbers beside
/// them are not.
pub(crate) fn discord(status: u16, body: &Value) -> String {
    let (code, said) = (body["code"].as_i64().unwrap_or(0), body["message"].as_str().unwrap_or_default().trim());
    tracing::info!("Discord said no: {status}, {code}: {said}");
    // It puts a test before somebody who may be a program: only its own app can show it.
    if body["captcha_key"].is_array() {
        return "Discord wants to see that you are a person. Do this in Discord's own app.".into();
    }
    let words = match (code, status) {
        (50_007 | 50_278, _) => "This person takes messages only from their friends, or from people in a server they are in.",
        (50_001, _) => "You cannot see this channel any more.",
        (50_013, _) => "You are not allowed to do that here.",
        (50_005, _) => "Only the person who wrote it can change it.",
        (50_021 | 50_068, _) => "This is a note of Discord's own: it cannot be changed.",
        (10_008, _) => "That message is no longer there.",
        (10_003 | 10_004, _) => "That chat is no longer there.",
        (10_013, _) => "Discord knows nobody by that name.",
        (10_014, _) => "That emoji is no longer there.",
        (20_016 | 20_028, _) => "This channel has slow mode on. Wait a little before you write again.",
        (30_003, _) => "As many messages are pinned here as Discord allows.",
        (30_010, _) => "This message has as many different reactions as Discord allows.",
        (90_001, _) => "This person does not take reactions from you.",
        (50_083, _) => "This thread is archived.",
        (160_005, _) => "This thread is locked.",
        (200_000 | 200_001, _) => "This server's own rules for messages stopped it.",
        (240_000, _) => "Discord stopped it: it takes the link in it for a harmful one.",
        (40_002, _) => "Discord wants this account to be verified first. Open Discord's own app.",
        (40_005, _) | (_, 413) => "The file is larger than Discord takes from this account.",
        (50_035, _) => "Discord cannot use this as it is.",
        (_, 500..) => "Discord has a problem of its own now. Try again in a little while.",
        // Its own words, where they are a sentence and not the name of the number.
        _ if said.contains(' ') && !said.contains(['{', '<']) && !said.starts_with(|c: char| c.is_ascii_digit()) => return format!("Discord said no: {}.", said.trim_end_matches('.')),
        (_, 403) => "You are not allowed to do that on Discord.",
        (_, 404) => "It is no longer there on Discord.",
        _ => "Discord did not allow it. Its own app may say why.",
    };
    words.into()
}

/// What the WhatsApp helper says of an order that was not done: its own words, or its library's.
pub(crate) fn whatsapp(why: &str) -> String {
    tracing::info!("WhatsApp did not do it: {why}");
    let said = why.to_lowercase();
    let any = |of: &[&str]| of.iter().any(|w| said.contains(w));
    // The number WhatsApp gives with a refusal, wherever the library writes it.
    let number = |of: &[&str]| said.split(|c: char| !c.is_ascii_digit()).any(|n| of.contains(&n));
    let words = if number(&["463"]) {
        "WhatsApp does not let this account write to this person now: they have to write first."
    } else if any(&["could not be read"]) {
        "The file could not be read."
    } else if any(&["could not be kept"]) {
        "The file could not be kept on this computer."
    } else if any(&["not connected", "not logged in", "disconnected"]) {
        "WhatsApp is not connected now."
    } else if any(&["timed out", "timeout", "did not answer"]) {
        "WhatsApp did not answer in time."
    } else if any(&["could not be uploaded"]) {
        "The file could not be uploaded to WhatsApp. Try again."
    } else if any(&["could not be fetched"]) {
        "WhatsApp does not have this file any more, and the phone did not send it again."
    } else if number(&["429"]) || any(&["rate-overlimit", "rate limit"]) {
        "WhatsApp says this was too fast. Wait a few minutes."
    } else if number(&["404", "410"]) || any(&["item-not-found", "is not a chat or a person"]) {
        "WhatsApp does not know this chat, or what this was about is no longer there."
    } else if number(&["401", "403"]) || any(&["not-authorized", "forbidden"]) {
        "WhatsApp does not allow you to do that here."
    } else if number(&["500", "503"]) {
        "WhatsApp has a problem of its own now. Try again in a little while."
    } else {
        "WhatsApp did not take it. Try it on the phone: it may say why."
    };
    words.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// No number in brackets, no name of an error, and always a whole sentence.
    fn plain(words: &str) {
        assert!(words.ends_with('.') && words.starts_with(char::is_uppercase), "{words}");
        assert!(!words.contains(['(', '{', '_']) || words.contains("api_id"), "{words}");
        assert!(!words.contains("rror"), "{words}");
    }

    #[test]
    fn what_a_service_refuses_is_said_in_plain_words() {
        for (name, code, words) in [
            ("CHAT_WRITE_FORBIDDEN", 403, "You may not write in this chat."),
            ("CHAT_SEND_PHOTOS_FORBIDDEN", 403, "You may not send pictures in this chat."),
            ("CHAT_SEND_SOMETHING_NEW_FORBIDDEN", 403, "You may not send files in this chat."),
            ("RPC_CALL_FAIL", 500, "Telegram has a problem of its own now. Try again in a little while."),
            ("Timeout", -503, "Telegram did not answer in time."),
            ("NEVER_HEARD_OF_IT", 400, "Telegram did not allow it. Its own app may say why."),
        ] {
            assert_eq!(telegram(name, code), words);
            plain(&telegram(name, code));
        }
        for (status, body, words) in [
            (403, json!({ "code": 50_007, "message": "Cannot send messages to this user" }), "This person takes messages only from their friends, or from people in a server they are in."),
            (400, json!({ "code": 40_060, "message": "Interaction has already been acknowledged." }), "Discord said no: Interaction has already been acknowledged."),
            (403, json!({ "code": 0, "message": "403: Forbidden" }), "You are not allowed to do that on Discord."),
            (413, Value::Null, "The file is larger than Discord takes from this account."),
            (502, json!({ "message": "<html><head> Bad gateway" }), "Discord has a problem of its own now. Try again in a little while."),
            (418, Value::Null, "Discord did not allow it. Its own app may say why."),
            (400, json!({ "captcha_key": ["captcha-required"] }), "Discord wants to see that you are a person. Do this in Discord's own app."),
        ] {
            assert_eq!(discord(status, &body), words);
            plain(&discord(status, &body));
        }
        for (why, words) in [
            ("WhatsApp does not let this account write to this person now (463): they have to write first", "WhatsApp does not let this account write to this person now: they have to write first."),
            ("the file could not be read (No such file or directory (os error 2))", "The file could not be read."),
            ("it could not be uploaded (request failed: 403)", "The file could not be uploaded to WhatsApp. Try again."),
            ("WhatsApp is not connected now", "WhatsApp is not connected now."),
            ("received a server error response: code=403, text='forbidden'", "WhatsApp does not allow you to do that here."),
            ("request 1463 went wrong", "WhatsApp did not take it. Try it on the phone: it may say why."),
        ] {
            assert_eq!(whatsapp(why), words);
            plain(&whatsapp(why));
        }
    }

    /// What the system says of it is in the error the error came from.
    #[test]
    fn a_service_that_is_not_reached_is_said_so_once_and_the_same_way_everywhere() {
        #[derive(Debug)]
        struct Outer(std::io::Error);
        impl std::fmt::Display for Outer {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("error sending request")
            }
        }
        impl std::error::Error for Outer {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }
        for (system, words) in [
            (std::io::Error::other("dns error: failed to lookup address information"), "Telegram cannot be found. This computer may not be connected to the internet."),
            (std::io::Error::other("operation timed out"), "Telegram did not answer in time."),
            (std::io::Error::other("connection refused"), "Telegram could not be reached."),
        ] {
            let e = not_reached("Telegram", &Outer(system));
            assert_eq!(e.to_string(), words);
            // The loop that keeps a connection says it once more, and says the same.
            assert_eq!(in_words("Telegram", false, &e), words);
        }
    }
}
