//! A note read as Obsidian writes it (research note 46): its properties (YAML at the very top), its headings and
//! block ids, its links of both forms (`[[Name#Heading|shown]]`, `[shown](Folder/Name%20two.md)`) and the links in its
//! properties, its embeds (`![[...]]`), its tags (`#tag/nested` in the text and the `tags` property) and its words.
//! Links and tags inside code are not links or tags. Each link keeps where it is in the text, so that a rename can
//! rewrite it in place.

use pulldown_cmark::{Event, LinkType, MetadataBlockKind, Options, Parser, Tag, TagEnd};
use serde::Serialize;
use serde_json::{Map, Value};
use utoipa::ToSchema;

/// How a link is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Form {
    /// `[[Name]]`
    Wiki,
    /// `[shown](Name.md)`
    Markdown,
    /// `"[[Name]]"` in a property.
    Property,
}

/// One link in a note.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = NoteLink)]
pub struct Link {
    /// What it points at, as written, without its heading or block: `Folder/Name`, `Name.md`, `a.png`. Empty for a
    /// link to a heading of the same note.
    pub target: String,
    /// `Heading#Sub` after the first `#`.
    pub heading: Option<String>,
    /// The block's id after `#^`.
    pub block: Option<String>,
    /// The text shown in its place, when it has one of its own.
    pub shown: Option<String>,
    /// `![[...]]` or `![](...)`: shown inside the note.
    pub embed: bool,
    pub form: Form,
    /// Where the whole link is in the note's text, in bytes.
    pub start: usize,
    pub end: usize,
    /// Its line, from 1.
    pub line: usize,
    /// Where its target alone is in the text, in bytes: what a rename writes anew, so that the text shown, a title or a
    /// table's `\|` stay as they were written. None for a link whose address is given elsewhere in the note (`[a][b]`).
    #[serde(skip)]
    pub target_at: Option<(usize, usize)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    pub line: usize,
}

/// What a note holds, read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    pub properties: Map<String, Value>,
    /// The YAML of its properties could not be read: what was wrong, in the parser's words.
    pub properties_problem: Option<String>,
    pub aliases: Vec<String>,
    /// Without `#`, each once, as first written.
    pub tags: Vec<String>,
    pub headings: Vec<Heading>,
    pub blocks: Vec<String>,
    pub links: Vec<Link>,
    pub words: usize,
}

/// The line of a byte in a text, from 1.
pub fn line_of(starts: &[usize], at: usize) -> usize {
    match starts.binary_search(&at) {
        Ok(i) => i + 1,
        Err(i) => i,
    }
}

fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect()
}

/// A link's target split into what it points at, its heading and its block: `Name#A#B`, `Name#^id`, `#A`.
pub fn split_target(dest: &str) -> (String, Option<String>, Option<String>) {
    match dest.split_once('#') {
        None => (dest.trim().to_string(), None, None),
        Some((name, rest)) => {
            let rest = rest.trim();
            match rest.strip_prefix('^') {
                Some(block) => (name.trim().to_string(), None, Some(block.to_string())),
                None => (name.trim().to_string(), (!rest.is_empty()).then(|| rest.to_string()), None),
            }
        }
    }
}

/// `%20` and the like, as a Markdown link's address writes them.
pub fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = text.get(i + 1..i + 3).and_then(|two| u8::from_str_radix(two, 16).ok())
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// An address that is not inside the vault: it has a scheme (`https:`, `mailto:`), or is only a heading of this note
/// in Markdown's form (`#a`, which is kept as a same-note link).
fn elsewhere(dest: &str) -> bool {
    let d = dest.trim();
    d.contains("://") || d.starts_with("mailto:") || d.starts_with("data:") || (d.contains(':') && !d.contains('/') && !d.contains('.') && !d.starts_with('#'))
}

/// Whether a character may be in a tag (Obsidian's rules: letters, digits, `_`, `-`, `/`, and other Unicode).
fn in_a_tag(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-' || c == '/' || (!c.is_ascii() && !c.is_whitespace() && !c.is_control() && !"，。、；：！？（）".contains(c))
}

/// The tags written in a run of text: `#` after the start or a space, then at least one character that is not a
/// digit.
fn tags_in(text: &str, into: &mut Vec<String>) {
    let mut before: Option<char> = None;
    for (i, c) in text.char_indices() {
        if c == '#' && before.is_none_or(|b| b.is_whitespace() || b == '(' || b == ',') {
            let rest = &text[i + 1..];
            let end = rest.char_indices().find(|(_, c)| !in_a_tag(*c)).map_or(rest.len(), |(j, _)| j);
            let tag = rest[..end].trim_end_matches('/');
            if !tag.is_empty() && tag.chars().any(|c| !c.is_ascii_digit()) {
                add_tag(into, tag);
            }
        }
        before = Some(c);
    }
}

fn add_tag(into: &mut Vec<String>, tag: &str) {
    let tag = tag.trim().trim_start_matches('#');
    if !tag.is_empty() && !into.iter().any(|t| t.eq_ignore_ascii_case(tag) || t.to_lowercase() == tag.to_lowercase()) {
        into.push(tag.to_string());
    }
}

/// A property's value as a list of texts: a list, or one text (`tags: a, b` and `tags: a b` as Obsidian reads them).
fn texts(value: &Value, split: bool) -> Vec<String> {
    match value {
        Value::Array(items) => items.iter().filter_map(|v| v.as_str().map(str::to_string).or_else(|| (v.is_number()).then(|| v.to_string()))).collect(),
        Value::String(s) if split => s.split([',', ' ']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect(),
        Value::String(s) => vec![s.clone()],
        _ => Vec::new(),
    }
}

/// Where a wikilink's target is: what is between `[[` and its heading, its text or its end.
fn wiki_target(text: &str, start: usize, end: usize, embed: bool) -> Option<(usize, usize)> {
    let from = start + if embed { 3 } else { 2 };
    let inside = text.get(from..end)?.strip_suffix("]]")?;
    let to = inside.find(['#', '|']).unwrap_or(inside.len());
    // In a table the bar is written `\|`.
    let to = if inside[to..].starts_with('|') && inside[..to].ends_with('\\') { to - 1 } else { to };
    Some((from, from + to))
}

/// Where a Markdown link's target is, after the text it shows (which ends at `shown_to`): `](Name.md#A "title")`.
fn address_target(text: &str, shown_to: usize, end: usize) -> Option<(usize, usize)> {
    let after = text.get(shown_to..end)?.strip_suffix(')')?;
    let open = after.find("](").filter(|open| after[..*open].trim().is_empty())? + 2;
    let address = after[open..].trim_start();
    let from = shown_to + after.len() - address.len();
    let (from, address) = match address.strip_prefix('<') {
        Some(inner) => (from + 1, inner.split_once('>')?.0),
        None => (from, address.split_whitespace().next()?),
    };
    Some((from, from + address.find('#').unwrap_or(address.len())))
}

/// The wikilinks written in a run of text that Markdown does not read (a property's YAML): `[[...]]`, each with where
/// it is, from `offset`.
fn wikilinks_in(text: &str, offset: usize, starts: &[usize], form: Form, into: &mut Vec<Link>) {
    let mut from = 0;
    while let Some(open) = text[from..].find("[[") {
        let at = from + open;
        let Some(close) = text[at + 2..].find("]]") else { break };
        let inner = &text[at + 2..at + 2 + close];
        let end = at + 2 + close + 2;
        if !inner.contains('\n') && !inner.is_empty() {
            let embed = at > 0 && text.as_bytes()[at - 1] == b'!';
            let (dest, shown) = match inner.split_once('|') {
                Some((d, s)) => (d, Some(s.trim().to_string())),
                None => (inner, None),
            };
            let (target, heading, block) = split_target(dest);
            let start = offset + at - usize::from(embed);
            let target_at = Some((offset + at + 2, offset + at + 2 + dest.find('#').unwrap_or(dest.len())));
            into.push(Link { target, heading, block, shown, embed, form, start, end: offset + end, line: line_of(starts, start), target_at });
        }
        from = end;
    }
}

/// Reads a note.
pub fn read(text: &str) -> Read {
    let starts = line_starts(text);
    let mut out = Read::default();
    let options = Options::ENABLE_WIKILINKS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM;
    // What is being read inside: the properties, a heading, a link's shown text, code.
    let mut in_properties = false;
    let mut properties = String::new();
    let mut properties_at = 0;
    let mut heading: Option<(u8, String, usize)> = None;
    // The links being read, one in another (a picture that is a link), each with whether its own text is the one shown,
    // that text, and where what is in it ends.
    let mut open: Vec<(Link, bool, String, usize)> = Vec::new();
    let mut in_code = 0usize;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        if !matches!(event, Event::End(TagEnd::Link | TagEnd::Image)) {
            for (_, _, _, to) in &mut open {
                *to = (*to).max(range.end);
            }
        }
        match event {
            Event::Start(Tag::MetadataBlock(MetadataBlockKind::YamlStyle)) => {
                in_properties = true;
                properties_at = range.start;
            }
            Event::End(TagEnd::MetadataBlock(_)) => in_properties = false,
            Event::Text(t) if in_properties => properties.push_str(&t),
            Event::Start(Tag::Heading { level, .. }) => heading = Some((level as u8, String::new(), line_of(&starts, range.start))),
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, words, line)) = heading.take() {
                    let words = words.trim();
                    // A heading's own block id is not part of it.
                    let words = words.rsplit_once(" ^").filter(|(_, id)| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).map_or(words, |(h, _)| h.trim_end());
                    out.headings.push(Heading { level, text: words.to_string(), line });
                }
            }
            Event::Start(Tag::CodeBlock(_)) => in_code += 1,
            Event::End(TagEnd::CodeBlock) => in_code = in_code.saturating_sub(1),
            Event::Start(Tag::Link { link_type, dest_url, .. }) | Event::Start(Tag::Image { link_type, dest_url, .. }) if in_code == 0 => {
                let embed = text[range.start..].starts_with('!');
                let (wiki, piped) = match link_type {
                    LinkType::WikiLink { has_pothole } => (true, has_pothole),
                    _ => (false, false),
                };
                if !wiki && (elsewhere(&dest_url) || dest_url.trim().is_empty()) {
                    continue;
                }
                let (target, heading, block) = if wiki {
                    // In a table the bar is written `\|`, and the parser leaves the `\` in the name.
                    split_target(dest_url.strip_suffix('\\').filter(|_| piped).unwrap_or(&dest_url))
                } else {
                    // Taken apart first: a `%23` is a `#` of the name.
                    let (target, heading, block) = split_target(&dest_url);
                    (decoded(&target), heading.map(|h| decoded(&h)), block.map(|b| decoded(&b)))
                };
                let item = Link {
                    target,
                    heading,
                    block,
                    shown: None,
                    embed,
                    form: if wiki { Form::Wiki } else { Form::Markdown },
                    start: range.start,
                    end: range.end,
                    line: line_of(&starts, range.start),
                    target_at: if wiki { wiki_target(text, range.start, range.end, embed) } else { None },
                };
                // A wikilink's own text is the shown one only when it was piped; a Markdown link's always is.
                open.push((item, piped || !wiki, String::new(), range.start + 1 + usize::from(embed)));
            }
            // The end of a link to elsewhere is not the end of one that was kept.
            Event::End(TagEnd::Link) | Event::End(TagEnd::Image) => {
                if let Some((mut item, shown, words, to)) = open.pop_if(|(l, ..)| (l.start, l.end) == (range.start, range.end)) {
                    if item.form == Form::Markdown {
                        item.target_at = address_target(text, to, item.end);
                    }
                    if shown && !words.trim().is_empty() {
                        item.shown = Some(words.trim().to_string());
                    }
                    out.links.push(item);
                }
            }
            Event::Text(t) => {
                if let Some((_, words, _)) = &mut heading {
                    words.push_str(&t);
                }
                for (_, _, words, _) in &mut open {
                    words.push_str(&t);
                }
                if in_code == 0 {
                    out.words += t.split_whitespace().count();
                    if open.is_empty() {
                        tags_in(&t, &mut out.tags);
                    }
                    // A block's id ends its paragraph or its line: ` ^id`.
                    for line in t.lines() {
                        if let Some((_, id)) = line.trim_end().rsplit_once(" ^")
                            && !id.is_empty()
                            && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                            && !out.blocks.iter().any(|b| b == id)
                        {
                            out.blocks.push(id.to_string());
                        }
                    }
                }
            }
            Event::Code(t) => {
                for (_, _, words, _) in &mut open {
                    words.push_str(&t);
                }
            }
            _ => {}
        }
    }
    if !properties.trim().is_empty() {
        match serde_saphyr::from_str::<Value>(&properties) {
            Ok(Value::Object(map)) => out.properties = map,
            Ok(Value::Null) => {}
            Ok(_) => out.properties_problem = Some("The properties at the top are not names with values.".into()),
            Err(e) => out.properties_problem = Some(e.to_string().lines().next().unwrap_or_default().to_string()),
        }
        // Its links, where they are in the text: after the first `---` line.
        let body_at = text[properties_at..].find('\n').map_or(properties_at, |n| properties_at + n + 1);
        let end = text[body_at..].find("\n---").map_or(text.len(), |n| body_at + n);
        wikilinks_in(&text[body_at..end], body_at, &starts, Form::Property, &mut out.links);
    }
    for key in ["aliases", "alias"] {
        if let Some(v) = out.properties.get(key) {
            for a in texts(v, false) {
                if !out.aliases.contains(&a) {
                    out.aliases.push(a);
                }
            }
        }
    }
    let mut from_properties = Vec::new();
    for key in ["tags", "tag"] {
        if let Some(v) = out.properties.get(key) {
            for t in texts(v, true) {
                add_tag(&mut from_properties, &t);
            }
        }
    }
    for t in std::mem::take(&mut out.tags) {
        add_tag(&mut from_properties, &t);
    }
    out.tags = from_properties;
    out.links.sort_by_key(|l| l.start);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "---\naliases:\n  - Newton's laws\ntags: [physics, school/notes]\nsource: \"[[Principia]]\"\nyear: 1687\n---\n# Three laws of motion ^top\n\nAn object at rest stays at rest. See [[Inertia]] and [[Forces#Net force|net force]], and [the second](Second%20law.md#Statement).\n\n![[diagram.png|300]] and ![[Forces#^summary]] #physics #mechanics/classical #1687 not#atag\n\n```\n[[Not a link]] #not-a-tag\n```\n\n- An item `[[code]]` [[#Three laws of motion]] ^item-1\n\n[out](https://example.org/a.md) [mail](mailto:a@b.c)\n";

    #[test]
    fn a_note_is_read_as_obsidian_writes_it() {
        let r = read(NOTE);
        assert_eq!(r.aliases, ["Newton's laws"]);
        assert_eq!(r.tags, ["physics", "school/notes", "mechanics/classical"], "from the properties first, then the text; #1687 and not#atag are not tags, code holds none");
        assert_eq!(r.properties["year"], 1687);
        assert_eq!(r.headings, [Heading { level: 1, text: "Three laws of motion".into(), line: 8 }]);
        assert_eq!(r.blocks, ["top", "item-1"]);
        #[allow(clippy::type_complexity)]
        let links: Vec<(&str, Option<&str>, Option<&str>, Option<&str>, bool, Form)> =
            r.links.iter().map(|l| (l.target.as_str(), l.heading.as_deref(), l.block.as_deref(), l.shown.as_deref(), l.embed, l.form)).collect();
        assert_eq!(
            links,
            [
                ("Principia", None, None, None, false, Form::Property),
                ("Inertia", None, None, None, false, Form::Wiki),
                ("Forces", Some("Net force"), None, Some("net force"), false, Form::Wiki),
                ("Second law.md", Some("Statement"), None, Some("the second"), false, Form::Markdown),
                ("diagram.png", None, None, Some("300"), true, Form::Wiki),
                ("Forces", None, Some("summary"), None, true, Form::Wiki),
                ("", Some("Three laws of motion"), None, None, false, Form::Wiki),
            ]
        );
        // Each link knows where it is: what a rename rewrites.
        let inertia = &r.links[1];
        assert_eq!(&NOTE[inertia.start..inertia.end], "[[Inertia]]");
        assert_eq!(inertia.line, 10);
        let second = &r.links[3];
        assert_eq!(&NOTE[second.start..second.end], "[the second](Second%20law.md#Statement)");
        let principia = &r.links[0];
        assert_eq!(&NOTE[principia.start..principia.end], "[[Principia]]");
        let embed = &r.links[4];
        assert_eq!(&NOTE[embed.start..embed.end], "![[diagram.png|300]]");
    }

    #[test]
    fn properties_that_cannot_be_read_are_said_and_the_rest_is_still_read() {
        let r = read("---\ntitle: [unclosed\n---\nText with [[A link]].\n");
        assert!(r.properties_problem.is_some() && r.properties.is_empty());
        assert_eq!(r.links.iter().map(|l| l.target.as_str()).collect::<Vec<_>>(), ["A link"]);
        let plain = read("No properties, a #tag, and [[B]].");
        assert_eq!((plain.tags.as_slice(), plain.links.len()), (["tag".to_string()].as_slice(), 1));
        assert!(plain.words >= 5);
        assert_eq!(split_target("Name#A#B"), ("Name".into(), Some("A#B".into()), None));
        assert_eq!(decoded("Second%20law.md"), "Second law.md");
        assert_eq!((decoded("100%aé.md"), decoded("50%")), ("100%aé.md".into(), "50%".into()), "a percent sign that writes nothing stays");
    }
}
