//! Dictation tidied (brief 4.22; DECISIONS V16, V17; research note 65): what the person says is written without the
//! sounds people make while thinking ("uh", "ehm"), the words said twice by a slip ("the the", "I don't I don't")
//! and, in English, "you know" and "I mean" set off by commas. Only words are taken out: nothing is added, moved or
//! changed but the capital and the commas next to a word taken out. Parakeet writes many languages, so a word that is
//! a word in one of them ("um" in German and Portuguese, "er" in German) is taken out only from English.

use serde::Serialize;
use utoipa::ToSchema;

/// What dictation writes, and what was taken out of what was heard.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
pub struct Tidied {
    pub text: String,
    /// The words taken out, in the order they were said.
    pub cut: Vec<String>,
    /// `words` (Demido's rules) or the model that tidied it as well.
    pub by: String,
}

/// Sounds that are no word in any language Parakeet writes.
const SOUNDS: &[&str] = &["uh", "uhh", "uhm", "umm", "ehm", "ehh", "erm", "hmm", "hm", "mm", "mmm", "äh", "ähm", "öhm", "euh", "eeh"];
/// Sounds that are a word in another language: taken out only from English.
const ENGLISH_SOUNDS: &[&str] = &["um", "er"];
/// Words said twice on purpose ("had had", "very very", "no no"), and in other languages ("sì sì", "die die").
const TWICE_ON_PURPOSE: &[&str] = &[
    "had", "that", "is", "very", "really", "no", "yes", "so", "bye", "ha", "now", "there", "what", "far", "more", "much", "many", "again", "over", "on", "out", "round", "sì", "si", "molto", "più",
    "piano", "così", "très", "si", "sehr", "ja", "nein", "die", "das", "der", "sie", "muy", "sí", "não", "sim",
];
/// Words common in English and in no other language Parakeet writes much, to tell an English sentence.
const ENGLISH: &[&str] = &[
    "the", "and", "you", "that", "is", "was", "it", "of", "to", "i", "we", "they", "have", "this", "but", "with", "for", "are", "just", "what", "my", "your", "be", "been", "know", "think", "like",
    "would", "could", "there", "their", "it's", "don't", "i'm",
];

/// Words a comma rightly follows ("Well, it's fine"), which keep theirs when "you know" after them goes.
const AFTER_A_COMMA: &[&str] = &["well", "so", "oh", "yes", "yeah", "no", "ok", "okay", "and", "but", "now", "see"];

struct Word<'a> {
    /// As written, with its punctuation.
    raw: &'a str,
    /// Its letters, lowercase.
    bare: String,
}

fn bare(raw: &str) -> String {
    raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_lowercase()
}

fn ends_sentence(raw: &str) -> bool {
    raw.ends_with(['.', '?', '!'])
}

/// Whether a sentence is English: more of its words are among the commonest English ones than one in six.
fn english(words: &[Word]) -> bool {
    let n = words.len().max(1);
    words.iter().filter(|w| ENGLISH.contains(&w.bare.as_str())).count() * 6 >= n
}

/// What dictation heard, tidied by Demido's own rules.
pub fn by_rules(heard: &str) -> Tidied {
    let mut words: Vec<Word> = heard.split_whitespace().map(|raw| Word { raw, bare: bare(raw) }).collect();
    let english = english(&words);
    let mut cut: Vec<String> = Vec::new();
    let mut kept: Vec<String> = Vec::new();
    // Sounds: a sentence's end on one is kept on the word before; a capital it began with goes to the word after.
    let mut capital_next = false;
    for w in words.drain(..) {
        let sound = SOUNDS.contains(&w.bare.as_str()) || (english && ENGLISH_SOUNDS.contains(&w.bare.as_str()));
        if sound && !w.bare.is_empty() {
            cut.push(w.bare.clone());
            if ends_sentence(w.raw)
                && let Some(last) = kept.last_mut()
            {
                *last = format!("{}{}", last.trim_end_matches([',', ';']), &w.raw[w.raw.len() - 1..]);
            }
            if w.raw.starts_with(|c: char| c.is_uppercase()) {
                capital_next = true;
            }
            continue;
        }
        let mut raw = w.raw.to_string();
        if capital_next {
            raw = capitalised(&raw);
            capital_next = false;
        }
        kept.push(raw);
    }
    // Words said twice by a slip: three, two, then one at a time, never across a sentence's end, never numbers.
    let mut changed = true;
    while changed {
        changed = false;
        'n: for n in [3, 2, 1] {
            for i in 0..(kept.len() + 1).saturating_sub(2 * n) {
                let a: Vec<String> = kept[i..i + n].iter().map(|r| bare(r)).collect();
                let b: Vec<String> = kept[i + n..i + 2 * n].iter().map(|r| bare(r)).collect();
                let numbers = a.iter().any(|w| w.chars().any(|c| c.is_ascii_digit()));
                if a == b && a.iter().all(|w| !w.is_empty()) && !numbers && !(n == 1 && TWICE_ON_PURPOSE.contains(&a[0].as_str())) && !ends_sentence(&kept[i + n - 1]) {
                    cut.extend(a);
                    let capital = kept[i].starts_with(|c: char| c.is_uppercase());
                    kept.drain(i..i + n);
                    if capital {
                        kept[i] = capitalised(&kept[i]);
                    }
                    changed = true;
                    break 'n;
                }
            }
        }
    }
    // English's "you know" and "I mean" when set off by commas, or opening a sentence with one after them.
    if english {
        for phrase in [["you", "know"], ["i", "mean"]] {
            let mut i = 0;
            while i + 1 < kept.len() {
                let here = [bare(&kept[i]), bare(&kept[i + 1])];
                let opens = i == 0 || ends_sentence(&kept[i - 1]) || kept[i - 1].ends_with(',');
                let set_off = kept[i + 1].ends_with(',') || (ends_sentence(&kept[i + 1]) && i > 0 && kept[i - 1].ends_with(','));
                if here == phrase && opens && set_off && !kept[i + 1].ends_with('?') {
                    cut.extend(here);
                    let capital = kept[i].starts_with(|c: char| c.is_uppercase()) && (i == 0 || ends_sentence(&kept[i - 1]));
                    let end = kept[i + 1].chars().last().filter(|c| ['.', '!'].contains(c));
                    kept.drain(i..i + 2);
                    // Set off on both sides, it went with its commas: "was, you know, made" is "was made".
                    let both = i > 0 && kept[i - 1].ends_with(',') && end.is_none() && !AFTER_A_COMMA.contains(&bare(&kept[i - 1]).as_str());
                    if both {
                        kept[i - 1] = kept[i - 1].trim_end_matches(',').to_string();
                    }
                    if let Some(end) = end
                        && i > 0
                    {
                        kept[i - 1] = format!("{}{end}", kept[i - 1].trim_end_matches(','));
                    }
                    if capital && i < kept.len() {
                        kept[i] = capitalised(&kept[i]);
                    }
                    continue;
                }
                i += 1;
            }
        }
    }
    let text = kept.join(" ");
    // A comma left at the start, or two in a row.
    let text = text.trim_start_matches([',', ' ']).replace(", ,", ",").replace(",,", ",");
    Tidied { text: capitalised_if(&text, heard.starts_with(|c: char| c.is_uppercase())), cut, by: "words".into() }
}

fn capitalised(word: &str) -> String {
    let mut c = word.chars();
    match c.next() {
        Some(first) => first.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

fn capitalised_if(text: &str, yes: bool) -> String {
    if yes { capitalised(text) } else { text.to_string() }
}

/// Whether a model's tidying only took words out of what was heard (its words, in order, among those heard), and
/// left most of them: anything else, it answered, rewrote or translated, and is not used.
pub fn only_cut(heard: &str, tidied: &str) -> bool {
    let heard: Vec<String> = heard.split_whitespace().map(bare).filter(|w| !w.is_empty()).collect();
    let tidied: Vec<String> = tidied.split_whitespace().map(bare).filter(|w| !w.is_empty()).collect();
    let mut at = heard.iter();
    let subsequence = tidied.iter().all(|w| at.any(|h| h == w));
    subsequence && !tidied.is_empty() && tidied.len() * 2 >= heard.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(heard: &str) -> String {
        by_rules(heard).text
    }

    #[test]
    fn sounds_go_in_every_language_and_um_only_from_english() {
        assert_eq!(t("And uh she said, hey, go for the uh, the blue one."), "And she said, hey, go for the blue one.");
        assert_eq!(t("Uh it's like in Richardson."), "It's like in Richardson.");
        assert_eq!(t("I think we should um wait."), "I think we should wait.");
        assert_eq!(t("Allora ehm domani vengo alle cinque."), "Allora domani vengo alle cinque.");
        assert_eq!(t("Wir treffen uns um fünf Uhr, äh, im Büro."), "Wir treffen uns um fünf Uhr, im Büro.");
        assert_eq!(t("Er hat um drei angerufen."), "Er hat um drei angerufen.");
        assert_eq!(t("Eu comprei um carro novo."), "Eu comprei um carro novo.");
        assert_eq!(t("That was good, uh."), "That was good.");
        let tidied = by_rules("I want uh the the red one");
        assert_eq!((tidied.text.as_str(), tidied.cut.len()), ("I want the red one", 2));
    }

    #[test]
    fn words_said_twice_by_a_slip_go_and_those_meant_stay() {
        assert_eq!(t("from the from the banks of the Nile"), "from the banks of the Nile");
        assert_eq!(t("I don't want to I don't want this to be long."), "I don't want to I don't want this to be long.");
        assert_eq!(t("I I like all of them."), "I like all of them.");
        assert_eq!(t("He had had enough, it was very very good, no no."), "He had had enough, it was very very good, no no.");
        assert_eq!(t("Call 3 3 4 5 5 now."), "Call 3 3 4 5 5 now.");
        assert_eq!(t("It ended. It ended well."), "It ended. It ended well.");
        assert_eq!(t("Sì sì, ho capito."), "Sì sì, ho capito.");
    }

    #[test]
    fn you_know_and_i_mean_go_when_set_off_by_commas() {
        assert_eq!(t("It was, you know, made of bamboo."), "It was made of bamboo.");
        assert_eq!(t("Well, you know, it's fine."), "Well, it's fine.");
        assert_eq!(t("It was made of, you know."), "It was made of.");
        assert_eq!(t("You know, that has been her dream."), "That has been her dream.");
        assert_eq!(t("I mean, I can't think of one."), "I can't think of one.");
        assert_eq!(t("Do you know the way?"), "Do you know the way?");
        assert_eq!(t("I mean it."), "I mean it.");
        assert_eq!(t("You know what I mean?"), "You know what I mean?");
    }

    #[test]
    fn a_model_may_only_cut() {
        assert!(only_cut("I want to go at five, no, at six.", "I want to go at six."));
        assert!(!only_cut("What is the capital of France?", "The capital of France is Paris."));
        assert!(!only_cut("Send it to Anna tomorrow.", "Invia domani ad Anna."));
        assert!(!only_cut("one two three four five six", "six"), "too much taken out");
    }
}
