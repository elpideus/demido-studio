//! The words of a Markdown text without its marks, for the places that show a line of an answer as it is: what a run of a
//! schedule gave, a notice in the window or on the computer's desktop.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// What a text written in Markdown says, on one line: no marks of bold, headings, links or code. The points of a list
/// stay apart (` · `), and a heading ends with a colon. What is no Markdown stays as it is.
pub fn words(markdown: &str) -> String {
    let mut out = String::new();
    for event in Parser::new_ext(markdown, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS) {
        match event {
            Event::Text(t) | Event::Code(t) | Event::InlineMath(t) | Event::DisplayMath(t) => out.push_str(&t),
            // Written as a tag, meant as a word: `a <b> c`.
            Event::InlineHtml(t) | Event::Html(t) => out.push_str(&t),
            Event::SoftBreak | Event::HardBreak | Event::Rule => out.push(' '),
            Event::TaskListMarker(done) => out.push_str(if done { "✓ " } else { "" }),
            Event::Start(Tag::Item | Tag::TableRow | Tag::TableCell) => apart(&mut out),
            Event::End(TagEnd::Heading(_)) => {
                if out.trim_end().ends_with(|c: char| c.is_alphanumeric() || c == ')') {
                    out.truncate(out.trim_end().len());
                    out.push(':');
                }
                out.push(' ');
            }
            Event::End(TagEnd::Paragraph | TagEnd::CodeBlock | TagEnd::Item | TagEnd::List(_) | TagEnd::Table | TagEnd::TableHead) => out.push(' '),
            _ => {}
        }
    }
    // A heading with nothing after it is not an opening.
    out.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches([':', '·', ' ']).to_string()
}

/// Between two points of a list, and not before the first or after a colon.
fn apart(out: &mut String) {
    let so_far = out.trim_end();
    if !so_far.is_empty() && !so_far.ends_with([':', '·']) {
        out.push_str(" · ");
    }
}

#[cfg(test)]
mod tests {
    use super::words;

    #[test]
    fn an_answer_is_said_without_its_marks() {
        for (written, said) in [
            ("**The Slow Gardener** — newsletter: work party *Saturday*.\n**Niamh** — new `gate` code.", "The Slow Gardener — newsletter: work party Saturday. Niamh — new gate code."),
            ("## Today\n\n- milk\n- [the lease](https://example.com/lease)\n- ~~bread~~\n\nThat is all.", "Today: milk · the lease · bread That is all."),
            ("1. First\n2. Second", "First · Second"),
            ("| Name | Price |\n|---|---|\n| Oats | 2 € |", "Name · Price · Oats · 2 €"),
            ("- [x] Water the beans\n- [ ] Call Ana", "✓ Water the beans · Call Ana"),
            // Nothing that only looks like a mark is lost.
            ("2 * 3 * 4 = 24, and snake_case_name stays.", "2 * 3 * 4 = 24, and snake_case_name stays."),
            ("The price is below 5 < 6 and a <b> c", "The price is below 5 < 6 and a <b> c"),
            ("It answered.", "It answered."),
            ("  \n ", ""),
        ] {
            assert_eq!(words(written), said, "{written:?}");
        }
    }
}
