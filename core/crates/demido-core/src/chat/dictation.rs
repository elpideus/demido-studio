//! Dictation tidied with a model as well (brief 4.22; DECISIONS V17; research note 65): Demido's rules take out the
//! sounds and the slips' repeats; a model on this computer, when the person chose it, takes out what rules cannot
//! tell (a false start, a word corrected right after, "you know" without its commas). What the model gives is used
//! only when it took words out and did nothing else: no word added, changed, moved or translated, and most left.

use std::sync::atomic::AtomicBool;

use serde_json::json;

use super::Chat;
use crate::sessions::Session;
use crate::voice::tidy::{Tidied, by_rules, only_cut};

/// What the model is told. Measured with the four test models (research note 65).
const ROLE: &str = "You tidy text a person dictated, before they send it. Take out only: sounds made while thinking (uh, um, ehm), words said twice by a slip, \"you know\" and \"I mean\" used as fillers, and the first words of a false start or of a slip corrected right after (\"at five, no, at six\" becomes \"at six\"). Keep every other word exactly as it was said: keep an answer that opens a sentence (yes, yeah, no, uh-huh, oh, well), keep \"I\" and every word that carries meaning, and when unsure, keep the word. Keep them in their order and language: change no word, add none, answer nothing, translate nothing. Reply with JSON: {\"text\": the tidied text}.";

/// The words of `heard` that are not in `tidied`, read in order.
fn cut_between(heard: &str, tidied: &str) -> Vec<String> {
    let bare = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_lowercase();
    let kept: Vec<String> = tidied.split_whitespace().map(bare).filter(|w| !w.is_empty()).collect();
    let mut at = 0;
    let mut cut = Vec::new();
    for w in heard.split_whitespace().map(bare).filter(|w| !w.is_empty()) {
        if kept.get(at) == Some(&w) {
            at += 1;
        } else {
            cut.push(w);
        }
    }
    cut
}

/// Words that answer what the other person said: small models take one out when it opens the text, though it was
/// meant ("Yeah, I think so" becomes "I think so"; research note 65), so it is put back.
const ANSWERS: &[&str] = &["yeah", "yes", "no", "nope", "yep", "okay", "ok", "uh-huh", "right", "sure"];

/// `tidied`, with the answer that opened `heard` put back if the model took it out.
fn answer_kept(heard: &str, tidied: &str) -> String {
    let bare = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-').to_lowercase();
    let (Some(first), Some(now)) = (heard.split_whitespace().next(), tidied.split_whitespace().next()) else { return tidied.to_string() };
    if !ANSWERS.contains(&bare(first).as_str()) || bare(first) == bare(now) {
        return tidied.to_string();
    }
    // The word after it is written as it was heard: the model gave it a capital as the first ("we" became "We").
    let ends = first.ends_with(['.', '?', '!']);
    let lower = now.to_lowercase();
    let heard_lower = heard.split_whitespace().skip(1).any(|w| w == lower) && !heard.split_whitespace().skip(1).any(|w| w == now);
    let rest = if !ends && heard_lower { format!("{lower}{}", &tidied[now.len()..]) } else { tidied.to_string() };
    format!("{first} {rest}")
}

impl Chat {
    /// How dictation is tidied (setting `voice.tidy`): `words` (Demido's rules, the default), `model` (and a model on
    /// this computer), `off` (word for word).
    pub fn dictation_tidied(&self) -> String {
        self.settings.value::<String>("voice.tidy").unwrap_or_else(|_| "words".into())
    }

    /// What dictation heard, tidied as the person chose (`with_model`: also by a model). The model: `model` when given
    /// (it is loaded if it must be), else the session's own when it is on this computer and loaded, else one that is
    /// loaded; with none, Demido's rules alone. Never a provider's or a program's: that would cost, and send it out.
    pub async fn tidy_dictation(&self, heard: &str, session: Option<&str>, model: Option<&str>, with_model: bool) -> Tidied {
        let rules = by_rules(heard);
        if !with_model || heard.split_whitespace().count() < 3 {
            return rules;
        }
        let Some(model) = self.tidier(session, model).await else { return rules };
        let asked = Session { model: model.clone(), ..Default::default() };
        let shape = json!({ "type": "object", "additionalProperties": false, "required": ["text"], "properties": { "text": { "type": "string" } } });
        let at_most = (heard.split_whitespace().count() * 3 + 40) as u32;
        let messages = vec![json!({ "role": "system", "content": ROLE }), json!({ "role": "user", "content": heard })];
        let reply = self.quietly(&asked, messages, Some(shape), at_most, &AtomicBool::new(false)).await;
        let said = reply.ok().and_then(|r| serde_json::from_str::<serde_json::Value>(&r).ok()).and_then(|v| v["text"].as_str().map(str::to_string));
        match said {
            Some(text) if only_cut(heard, &text) => {
                // What the model left of the sounds, the rules take out.
                let again = by_rules(&answer_kept(heard, text.trim()));
                Tidied { cut: cut_between(heard, &again.text), text: again.text, by: model }
            }
            _ => rules,
        }
    }

    async fn tidier(&self, session: Option<&str>, model: Option<&str>) -> Option<String> {
        let here = self.engine.list().await.ok()?.models;
        if let Some(model) = model {
            if crate::providers::split(model).is_some() || !here.iter().any(|m| m.id == model) {
                return None;
            }
            self.ready(&Session { model: model.to_string(), ..Default::default() }).await.ok()?;
            return Some(model.to_string());
        }
        let own = session.and_then(|id| self.sessions.get(id).ok()).map(|s| s.model);
        if let Some(own) = own.filter(|m| crate::providers::split(m).is_none() && here.iter().any(|h| &h.id == m && h.state == "loaded")) {
            return Some(own);
        }
        here.iter().find(|m| m.state == "loaded").map(|m| m.id.clone())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_opening_answer_is_put_back() {
        assert_eq!(super::answer_kept("Yeah, I think so.", "I think so."), "Yeah, I think so.");
        assert_eq!(super::answer_kept("No, we well, the weeds come up.", "We the weeds come up."), "No, we the weeds come up.");
        assert_eq!(super::answer_kept("Uh-huh. Well, it was funny.", "It was funny."), "Uh-huh. It was funny.");
        assert_eq!(super::answer_kept("Yeah, I think so.", "Yeah, I think so."), "Yeah, I think so.");
        assert_eq!(super::answer_kept("So uh we had it.", "So we had it."), "So we had it.");
        assert_eq!(super::answer_kept("Yes, Anna called.", "Anna called."), "Yes, Anna called.");
    }

    #[test]
    fn what_was_cut_is_read_in_order() {
        assert_eq!(super::cut_between("I want, uh, to go at five, no, at six.", "I want to go at six."), ["uh", "five", "no", "at"]);
    }
}
