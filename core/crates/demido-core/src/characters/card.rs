//! A character as a file (DECISIONS E9): a character card, the form people share characters in between chat apps.
//!
//! - **Out**: a card of the second version (`chara_card_v2`), with Demido's own fields under its extensions
//!   (`extensions.demido`: what it is, its instructions word for word, its model, thinking, temperature, voice, starters and
//!   tools), and its greeting where every app has it (`first_mes`). With
//!   a PNG picture it is that PNG, the card written into it as the apps do (a `tEXt` chunk named `chara`, the card's
//!   JSON in base64), so the file is its picture too; otherwise the card's JSON, the picture in it as a `data:` address.
//! - **In**: the same, or any card of the first, second or third version (`chara_card_v3`, read from its `ccv3` chunk
//!   first), as JSON or as a PNG. A card from another app has no instructions of Demido's: they are made from its
//!   system prompt, description, personality, scenario and examples, in that order, `{{char}}` and `{{user}}` written out,
//!   and cut to a page (E1) if longer. Its first message is its greeting. Its picture is the PNG it came in.

use base64::Engine;
use serde_json::{Value, json};

use super::{Character, LARGEST_PICTURE, LONGEST_GREETING, LONGEST_INSTRUCTIONS, LONGEST_NAME, NewCharacter, TOOL_KINDS, picture_kind};
use crate::error::{Error, Result};

/// The largest file taken in.
pub const LARGEST_FILE: usize = 12_000_000;

/// A character brought in: what to make, its picture, and what was changed on the way, in words.
pub struct Brought {
    pub new: NewCharacter,
    pub picture: Option<Vec<u8>>,
    pub notes: Vec<String>,
}

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

/// The card of a character, as JSON.
pub fn card(c: &Character, picture: Option<&(Vec<u8>, String)>) -> Value {
    let mut demido = json!({
        "about": c.about,
        "instructions": c.instructions,
        "model": c.model,
        "thinking": c.thinking,
        "temperature": c.temperature,
        "voice": c.voice,
        "starters": c.starters,
        "tools": c.tools,
    });
    // In a JSON card the picture goes inside it; in a PNG card it is the file itself.
    if let Some((bytes, kind)) = picture.filter(|(_, kind)| kind != "image/png") {
        demido["picture"] = json!(format!("data:{kind};base64,{}", b64().encode(bytes)));
    }
    json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "data": {
            "name": c.name,
            "description": c.instructions,
            "personality": "",
            "scenario": "",
            "first_mes": c.greeting,
            "mes_example": "",
            "creator_notes": c.about,
            "system_prompt": "",
            "post_history_instructions": "",
            "alternate_greetings": [],
            "tags": [],
            "creator": "",
            "character_version": "",
            "extensions": { "demido": demido },
        }
    })
}

/// A file name for it: its name, with what a file name cannot hold taken out.
pub fn file_name(c: &Character, png: bool) -> String {
    let base: String = c.name.chars().map(|ch| if ch.is_alphanumeric() || matches!(ch, ' ' | '-' | '_' | '.') { ch } else { '_' }).collect();
    let base = base.trim().trim_matches('.');
    format!("{}.{}", if base.is_empty() { "character" } else { base }, if png { "png" } else { "json" })
}

/// The file of a character: its bytes, and what they are (`image/png` or `application/json`).
pub fn export(c: &Character, picture: Option<&(Vec<u8>, String)>) -> Result<(Vec<u8>, &'static str)> {
    let card = card(c, picture);
    match picture {
        Some((bytes, kind)) if kind == "image/png" => Ok((with_text(bytes, "chara", &b64().encode(serde_json::to_vec(&card)?))?, "image/png")),
        _ => Ok((serde_json::to_vec_pretty(&card)?, "application/json")),
    }
}

/// Brings a character in from a file: a card as JSON or as a PNG.
pub fn import(bytes: &[u8]) -> Result<Brought> {
    if bytes.len() > LARGEST_FILE {
        return Err(Error::Invalid("That file is too large to be a character (12 MB at most).".into()));
    }
    let (card, picture) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let texts = texts(bytes)?;
        let found = texts
            .iter()
            .find(|(k, _)| k == "ccv3")
            .or_else(|| texts.iter().find(|(k, _)| k == "chara"))
            .ok_or_else(|| Error::Invalid("This picture holds no character card (no `chara` or `ccv3` in it).".into()))?;
        let json = b64().decode(found.1.trim()).map_err(|_| Error::Invalid("The card in this picture cannot be read.".into()))?;
        let card: Value = serde_json::from_slice(&json).map_err(|_| Error::Invalid("The card in this picture is not JSON.".into()))?;
        (card, Some(bytes.to_vec()))
    } else {
        let card: Value = serde_json::from_slice(bytes).map_err(|_| Error::Invalid("This is not a character card: neither a PNG with a card in it nor a card's JSON.".into()))?;
        (card, None)
    };
    from_card(&card, picture)
}

/// A card (any version) made into a character.
fn from_card(card: &Value, picture: Option<Vec<u8>>) -> Result<Brought> {
    let data = if card["data"].is_object() && card["spec"].as_str().is_some_and(|s| s.starts_with("chara_card_v")) { &card["data"] } else { card };
    let text = |key: &str| data[key].as_str().map(str::trim).unwrap_or_default().to_string();
    let name = text("name");
    if name.is_empty() {
        return Err(Error::Invalid("This card has no name: it is not a character.".into()));
    }
    let mut notes = Vec::new();
    let name: String = if name.chars().count() > LONGEST_NAME {
        notes.push(format!("Its name was cut to {LONGEST_NAME} characters."));
        name.chars().take(LONGEST_NAME).collect()
    } else {
        name
    };
    let demido = &data["extensions"]["demido"];
    let mut picture = picture;
    let new = if demido.is_object() {
        // One of Demido's own: as it was.
        if picture.is_none()
            && let Some(address) = demido["picture"].as_str()
        {
            picture = address.split_once(";base64,").and_then(|(_, b)| b64().decode(b).ok());
        }
        NewCharacter {
            name,
            about: demido["about"].as_str().unwrap_or_default().to_string(),
            model: demido["model"].as_str().map(str::to_string),
            thinking: demido["thinking"].as_str().map(str::to_string),
            temperature: demido["temperature"].as_f64(),
            instructions: demido["instructions"].as_str().unwrap_or_default().to_string(),
            voice: demido["voice"].as_str().filter(|v| crate::voice::VOICES.iter().any(|x| x.id == *v)).map(str::to_string),
            greeting: text("first_mes"),
            starters: demido["starters"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect(),
            // A kind this Demido does not know is left out: it has fewer tools for it, never more.
            tools: demido["tools"].as_array().map(|all| all.iter().filter_map(Value::as_str).filter(|k| TOOL_KINDS.contains(k)).map(str::to_string).collect()),
        }
    } else {
        // Another app's: its instructions made from what the card says, in its order; `{{char}}` is its nickname
        // where it has one (the third version's).
        let called = data["nickname"].as_str().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&name).to_string();
        let fill = |s: &str| {
            s.replace("{{char}}", &called).replace("{{Char}}", &called).replace("{{user}}", "the person").replace("{{User}}", "the person").replace("<USER>", "the person").replace("<BOT>", &called)
        };
        let mut parts = Vec::new();
        for (key, said) in [("system_prompt", ""), ("description", ""), ("personality", "Personality: "), ("scenario", "Scenario: "), ("mes_example", "How it talks, for example:\n")] {
            let value = text(key);
            if !value.is_empty() {
                parts.push(format!("{said}{}", fill(&value)));
            }
        }
        let mut instructions = parts.join("\n\n");
        if instructions.chars().count() > LONGEST_INSTRUCTIONS {
            instructions = instructions.chars().take(LONGEST_INSTRUCTIONS).collect();
            notes.push(format!("Its instructions were longer than a page, and were cut to {LONGEST_INSTRUCTIONS} characters: read them through."));
        }
        let about: String = text("creator_notes").lines().next().unwrap_or_default().chars().take(200).collect();
        let lore = data["character_book"]["entries"].as_array().map_or(0, Vec::len);
        if lore > 0 {
            notes.push(format!("Its lore book ({lore} entries) was left out: Demido keeps no lore books."));
        }
        // Said to the person themselves, so "Hold fast, {{user}}!" has no name for them to say.
        let mut greeting = fill(&text("first_mes").replace(", {{user}}", "").replace(", {{User}}", "").replace("{{user}}", "you").replace("{{User}}", "You"));
        if greeting.chars().count() > LONGEST_GREETING {
            greeting = greeting.chars().take(LONGEST_GREETING).collect();
            notes.push(format!("Its greeting was cut to {LONGEST_GREETING} characters."));
        }
        let others = data["alternate_greetings"].as_array().map_or(0, Vec::len);
        if others > 0 {
            notes.push(format!("It has {others} other greetings, which were left out: a character of Demido's has one."));
        }
        NewCharacter { name, about, instructions, greeting, ..NewCharacter::default() }
    };
    let picture = picture.filter(|p| picture_kind(p).is_some() && p.len() <= LARGEST_PICTURE);
    Ok(Brought { new, picture, notes })
}

// ───────── a PNG's text ─────────

/// A chunk of a PNG: its kind, its data, and where the whole of it is in the file.
type Chunk<'a> = (&'a [u8], &'a [u8], std::ops::Range<usize>);

fn chunks(png: &[u8]) -> Result<Vec<Chunk<'_>>> {
    let bad = || Error::Invalid("This PNG is damaged.".into());
    let mut at = 8;
    let mut all = Vec::new();
    while at + 8 <= png.len() {
        let length = u32::from_be_bytes(png[at..at + 4].try_into().map_err(|_| bad())?) as usize;
        let end = at.checked_add(12).and_then(|e| e.checked_add(length)).filter(|e| *e <= png.len()).ok_or_else(bad)?;
        all.push((&png[at + 4..at + 8], &png[at + 8..at + 8 + length], at..end));
        if &png[at + 4..at + 8] == b"IEND" {
            break;
        }
        at = end;
    }
    Ok(all)
}

/// A PNG's `tEXt` chunks: each keyword and its text.
fn texts(png: &[u8]) -> Result<Vec<(String, String)>> {
    Ok(chunks(png)?
        .into_iter()
        .filter(|(kind, _, _)| *kind == b"tEXt")
        .filter_map(|(_, data, _)| {
            let zero = data.iter().position(|b| *b == 0)?;
            Some((String::from_utf8_lossy(&data[..zero]).into_owned(), String::from_utf8_lossy(&data[zero + 1..]).into_owned()))
        })
        .collect())
}

/// The PNG with a `tEXt` chunk of this keyword in place of any it had (and of a `ccv3`, which would be read first), before
/// its end.
fn with_text(png: &[u8], keyword: &str, text: &str) -> Result<Vec<u8>> {
    let all = chunks(png)?;
    let end = all.iter().find(|(kind, _, _)| *kind == b"IEND").map(|(_, _, range)| range.start).ok_or_else(|| Error::Invalid("This PNG has no end.".into()))?;
    let mut out = png[..8].to_vec();
    for (kind, data, range) in &all {
        let card = *kind == b"tEXt" && (data.starts_with(format!("{keyword}\0").as_bytes()) || data.starts_with(b"ccv3\0"));
        if range.start < end && !card {
            out.extend_from_slice(&png[range.clone()]);
        }
    }
    let mut data = keyword.as_bytes().to_vec();
    data.push(0);
    data.extend_from_slice(text.as_bytes());
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut crc = crc32fast::Hasher::new();
    crc.update(b"tEXt");
    crc.update(&data);
    out.extend_from_slice(b"tEXt");
    out.extend_from_slice(&data);
    out.extend_from_slice(&crc.finalize().to_be_bytes());
    out.extend_from_slice(&png[end..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The smallest PNG: one transparent pixel.
    fn pixel() -> Vec<u8> {
        b64().decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==").unwrap()
    }

    fn mira() -> Character {
        Character {
            id: "c1".into(),
            name: "Mira".into(),
            about: "Reads long documents.".into(),
            model: Some("qwen3-4b".into()),
            thinking: Some("on".into()),
            temperature: Some(0.3),
            instructions: "Answer with sources.".into(),
            voice: Some(crate::voice::VOICES[1].id.into()),
            picture: Some("image/png".into()),
            greeting: "What shall we read?".into(),
            starters: vec!["Summarise a file".into()],
            tools: Some(vec!["files".into()]),
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn a_character_goes_out_as_a_png_card_and_comes_back_as_it_was() {
        let picture = (pixel(), "image/png".to_string());
        let (bytes, kind) = export(&mira(), Some(&picture)).unwrap();
        assert_eq!(kind, "image/png");
        assert!(texts(&bytes).unwrap().iter().any(|(k, _)| k == "chara"), "the card is in the picture");
        assert_eq!(picture_kind(&bytes), Some("image/png"));
        let back = import(&bytes).unwrap();
        assert_eq!(back.new.name, "Mira");
        assert_eq!(
            (back.new.about.as_str(), back.new.instructions.as_str(), back.new.model.as_deref(), back.new.temperature),
            ("Reads long documents.", "Answer with sources.", Some("qwen3-4b"), Some(0.3))
        );
        assert_eq!(back.new.voice.as_deref(), Some(crate::voice::VOICES[1].id));
        assert_eq!((back.new.greeting.as_str(), back.new.starters, back.new.tools), ("What shall we read?", vec!["Summarise a file".to_string()], Some(vec!["files".to_string()])));
        assert!(back.picture.is_some() && back.notes.is_empty());
        // Sent out again, the card in it is replaced, not added to.
        let (again, _) = export(&mira(), Some(&(back.picture.unwrap(), "image/png".into()))).unwrap();
        assert_eq!(texts(&again).unwrap().iter().filter(|(k, _)| k == "chara").count(), 1);
    }

    #[test]
    fn a_character_without_a_png_goes_out_as_json_with_its_picture_inside() {
        let jpeg = (vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3], "image/jpeg".to_string());
        let (bytes, kind) = export(&mira(), Some(&jpeg)).unwrap();
        assert_eq!(kind, "application/json");
        let card: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!((card["spec"].as_str(), card["data"]["name"].as_str(), card["data"]["description"].as_str()), (Some("chara_card_v2"), Some("Mira"), Some("Answer with sources.")));
        let back = import(&bytes).unwrap();
        assert_eq!(back.picture, Some(jpeg.0));
        assert_eq!(file_name(&Character { name: "Mira / the: reader".into(), ..mira() }, false), "Mira _ the_ reader.json");
    }

    #[test]
    fn another_apps_card_becomes_a_character_with_instructions_made_from_it() {
        let v2 = json!({ "spec": "chara_card_v2", "spec_version": "2.0", "data": {
            "name": "Captain Vale", "description": "{{char}} is a ship's captain who talks to {{user}} like crew.",
            "personality": "Gruff, kind.", "scenario": "On deck in a storm.", "first_mes": "Hold fast, {{user}}!",
            "mes_example": "", "creator_notes": "A sea captain.\nMore notes.", "system_prompt": "Stay in character.",
            "alternate_greetings": ["Ahoy.", "Who goes there?"]
        } });
        let png = with_text(&pixel(), "chara", &b64().encode(v2.to_string())).unwrap();
        let back = import(&png).unwrap();
        assert_eq!(back.new.name, "Captain Vale");
        assert_eq!(back.new.about, "A sea captain.");
        assert_eq!(back.new.instructions, "Stay in character.\n\nCaptain Vale is a ship's captain who talks to the person like crew.\n\nPersonality: Gruff, kind.\n\nScenario: On deck in a storm.");
        assert_eq!((back.new.greeting.as_str(), back.new.tools), ("Hold fast!", None), "its first message is what it greets with");
        assert!(back.notes.iter().any(|n| n.contains("2 other greetings")), "{:?}", back.notes);
        assert!(back.new.model.is_none() && back.picture.is_some());
        // The third version, read first; and a card of the first version, as plain JSON.
        let v3 = json!({ "spec": "chara_card_v3", "spec_version": "3.0", "data": { "name": "Newer", "description": "From ccv3." } });
        // Written beside the second version's card, as some apps write both.
        let both = with_text(&png, "ccv3", &b64().encode(v3.to_string())).unwrap();
        assert_eq!(texts(&both).unwrap().len(), 2);
        assert_eq!(import(&both).unwrap().new.name, "Newer");
        assert_eq!(import(br#"{"name":"Old","description":"First version.","personality":"Calm."}"#).unwrap().new.instructions, "First version.\n\nPersonality: Calm.");
        // What is not a card is said so.
        for (bad, says) in [(&b"not json"[..], "not a character card"), (&pixel()[..], "no character card"), (&br#"{"description":"x"}"#[..], "no name")] {
            let e = import(bad).err().unwrap().to_string();
            assert!(e.contains(says), "{e}");
        }
        let long = json!({ "name": "Long", "description": "x".repeat(9000) });
        let back = import(long.to_string().as_bytes()).unwrap();
        assert_eq!(back.new.instructions.chars().count(), LONGEST_INSTRUCTIONS);
        assert_eq!(back.notes.len(), 1);
    }
}
