//! Formulas in an answer, for the voice (DECISIONS V22): where they are, by the rule the window draws them by
//! (`apps/web/src/ui/formulas.ts`), and what is said for them. A dollar is money far more often than mathematics, so what
//! stands between two of them must also read as a formula.

/// The longest formula in a line, and the longest on lines of its own.
const MOST_IN_A_LINE: usize = 1_000;
const MOST_APART: usize = 5_000;
/// Words that stand in formulas without their backslash, as in `$O(n log n)$`.
const FUNCTIONS: [&str; 14] = ["log", "ln", "exp", "sin", "cos", "tan", "min", "max", "mod", "lim", "det", "gcd", "dim", "arg"];

/// What is said for a formula that cannot be read out as it is written.
const A_FORMULA: &str = "a formula";

#[derive(Clone, Copy, PartialEq)]
enum Signs {
    /// `$…$`
    Dollar,
    /// `\(…\)`
    Round,
    /// `$$…$$` and `\[…\]`
    Apart,
}

pub(super) struct Formula {
    pub from: usize,
    pub to: usize,
    /// Where what stands between its signs begins and ends.
    inside: (usize, usize),
    signs: Signs,
    /// Its end is there. While an answer is written, one may have begun that has none yet.
    pub whole: bool,
}

impl Formula {
    /// Whether what looks like a sentence's end at `at` belongs to this formula, whose own end has not come yet. Behind a
    /// single dollar it does only where a formula is sure, as it may be money.
    pub fn holds(&self, text: &str, at: usize, sign: char) -> bool {
        let so_far = &text[self.inside.0..at.max(self.inside.0)];
        self.signs != Signs::Dollar || sure(so_far) || (sign == '!' && reads_as_formula(so_far))
    }
}

/// A sign that ordinary words do not have.
fn sure(text: &str) -> bool {
    text.contains(['\\', '^', '_', '=', '{', '}'])
}

fn balanced(text: &str) -> bool {
    let mut open = 0i32;
    for c in text.chars() {
        match c {
            '(' | '[' | '{' => open += 1,
            ')' | ']' | '}' => open -= 1,
            _ => {}
        }
        if open < 0 {
            return false;
        }
    }
    open == 0
}

/// Whether so many letters stand together in it, besides the names of functions.
fn has_a_word(text: &str, letters: usize) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut rest = text;
    let mut together = 0;
    while let Some(c) = rest.chars().next() {
        let run = rest.find(|c| !word(c)).unwrap_or(rest.len());
        if run > 0 && FUNCTIONS.contains(&&rest[..run]) {
            rest = &rest[run..];
            continue;
        }
        let (part, after) = rest.split_at(if run > 0 { run } else { c.len_utf8() });
        for c in part.chars() {
            together = if c.is_alphabetic() { together + 1 } else { 0 };
            if together >= letters {
                return true;
            }
        }
        rest = after;
    }
    false
}

/// Whether what stands between two dollars is mathematics: `x + y` is, `5 and 10` is not.
fn reads_as_formula(text: &str) -> bool {
    sure(text) || (balanced(text) && !(text.contains(char::is_whitespace) && has_a_word(text, 2)))
}

/// Whether what stands in `\(…\)` or `\[…\]` is: in Markdown those are also plain brackets, as round a note's number.
fn reads_as_bracketed(text: &str) -> bool {
    sure(text) || !(has_a_word(text, 3) || text.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || matches!(c, ',' | '–' | '-')))
}

/// A letter or digit of a script that puts spaces between its words.
fn in_a_word(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_numeric() || (c.is_alphabetic() && matches!(c, '\0'..='\u{24F}' | '\u{1E00}'..='\u{1EFF}')))
}

fn blank_line(text: &str) -> bool {
    text.match_indices('\n').any(|(i, _)| text[i + 1..].trim_start_matches([' ', '\t', '>']).starts_with('\n'))
}

/// Whether a line's words have not begun yet: quotes, a point of a list.
fn leads(line: &str) -> bool {
    let mut rest = line.trim_start_matches([' ', '\t']);
    while !rest.is_empty() {
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let sign = &rest[digits..];
        let known = if digits == 0 { sign.starts_with(['>', '-', '*', '+']) } else { digits <= 9 && sign.starts_with(['.', ')']) };
        if !known {
            return false;
        }
        rest = sign[1..].trim_start_matches([' ', '\t']);
    }
    true
}

/// The dollars in a row, and the characters behind a backslash, from a place on: where each is, and what.
fn signs(text: &str, from: usize) -> impl Iterator<Item = (usize, &str)> {
    let mut at = from;
    std::iter::from_fn(move || {
        at += text[at..].find(['\\', '$'])?;
        let rest = &text[at..];
        let long = if rest.starts_with('$') { rest.len() - rest.trim_start_matches('$').len() } else { 1 + rest[1..].chars().next().filter(|c| *c != '\n').map_or(0, char::len_utf8) };
        let found = (at, &rest[..long]);
        at += long;
        Some(found)
    })
}

/// The next formula from a place on. Code in the line is left alone. `writing`: more of the text may come, so one that has
/// no end yet counts, and goes to the end of what there is.
pub(super) fn next(text: &str, from: usize, writing: bool) -> Option<Formula> {
    let mut at = from;
    loop {
        at += text[at..].find(['\\', '$', '`'])?;
        let rest = &text[at..];
        if rest.starts_with('`') {
            let run = rest.len() - rest.trim_start_matches('`').len();
            at += code_in_a_line(rest, run).unwrap_or(run);
            continue;
        }
        let (_, sign) = signs(text, at).next()?;
        let found = match sign {
            "$" => behind_a_dollar(text, at, writing),
            "$$" | "\\[" | "\\(" => behind_a_pair(text, at, sign, writing),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
        at += sign.len();
    }
}

/// How long the code is that a text begins with, when as many backticks close it in its paragraph.
fn code_in_a_line(text: &str, run: usize) -> Option<usize> {
    let mut at = run;
    loop {
        let to = at + text[at..].find('`')?;
        if blank_line(&text[at..to]) {
            return None;
        }
        let long = text[to..].len() - text[to..].trim_start_matches('`').len();
        at = to + long;
        if long == run {
            return Some(at);
        }
    }
}

/// Amounts, price lists, a shell's variables: a dollar that opens a formula is not the end of a word, and what it opens
/// begins right behind it.
fn behind_a_dollar(text: &str, at: usize, writing: bool) -> Option<Formula> {
    let begins = at + 1;
    let mut first = text[begins..].chars();
    let opens = match (first.next()?, first.next()) {
        ('.', Some(c)) => c.is_ascii_digit(),
        (c, _) => !c.is_whitespace() && !matches!(c, ',' | ';' | ':' | '.' | '!' | '?' | ')'),
    };
    if !opens || in_a_word(text[..at].chars().next_back()) {
        return None;
    }
    let could_be = |inside: &str| inside.len() <= MOST_IN_A_LINE && !inside.contains('`') && !blank_line(inside);
    let Some((end, sign)) = signs(text, begins).find(|(_, sign)| sign.starts_with('$')) else {
        return (writing && could_be(&text[begins..])).then_some(Formula { from: at, to: text.len(), inside: (begins, text.len()), signs: Signs::Dollar, whole: false });
    };
    let (inside, behind) = (&text[begins..end], &text[end + sign.len()..]);
    let a_word_ends = |ending: &str| behind.strip_prefix(ending).is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'));
    if sign != "$" || inside.ends_with(char::is_whitespace) || (in_a_word(behind.chars().next()) && !["th", "st", "nd", "rd", "s", "D"].into_iter().any(a_word_ends)) {
        return None;
    }
    (could_be(inside) && reads_as_formula(inside)).then_some(Formula { from: at, to: end + 1, inside: (begins, end), signs: Signs::Dollar, whole: true })
}

/// `$$…$$`, `\[…\]` and `\(…\)`.
fn behind_a_pair(text: &str, at: usize, sign: &str, writing: bool) -> Option<Formula> {
    let begins = at + 2;
    let (ends, signs_are, most) = match sign {
        "\\(" => ("\\)", Signs::Round, MOST_IN_A_LINE),
        "\\[" => ("\\]", Signs::Apart, MOST_APART),
        _ => ("$$", Signs::Apart, MOST_APART),
    };
    let alone = leads(&text[text[..at].rfind('\n').map_or(0, |i| i + 1)..at]);
    let end = signs(text, begins).take_while(|(to, _)| to - begins <= most).find(|(_, s)| *s == ends).map(|(to, _)| to);
    let Some(end) = end else {
        let inside = &text[begins..];
        let begun = writing && inside.len() < most && !inside.contains('`') && if sign == "$$" { alone } else { signs_are == Signs::Apart || !blank_line(inside) };
        return begun.then_some(Formula { from: at, to: text.len(), inside: (begins, text.len()), signs: signs_are, whole: false });
    };
    let (inside, behind) = (&text[begins..end], &text[end + 2..]);
    if inside.trim().is_empty() || inside.contains('`') {
        return None;
    }
    let is = match sign {
        "$$" => (alone && rest_is_blank(behind)) || (!blank_line(inside) && reads_as_formula(inside)),
        _ => !behind.starts_with('(') && (signs_are == Signs::Apart || !blank_line(inside)) && reads_as_bracketed(inside),
    };
    is.then_some(Formula { from: at, to: end + 2, inside: (begins, end), signs: signs_are, whole: true })
}

fn rest_is_blank(behind: &str) -> bool {
    behind.trim_start_matches([' ', '\t', '\r']).chars().next().is_none_or(|c| c == '\n')
}

/// A formula that is said as it is written: letters, digits and the signs a text has too, with a power of one digit.
fn plain(inside: &str) -> bool {
    let mut all = inside.chars().peekable();
    while let Some(c) = all.next() {
        let said = match c {
            '^' => all.next_if(char::is_ascii_digit).is_some() && all.peek().is_none_or(|c| !c.is_ascii_digit()),
            '+' | '-' | '−' | '=' | '(' | ')' | ',' | '.' | '/' | ':' | '!' | '%' | '<' | '>' => true,
            c => c.is_alphanumeric() || c.is_whitespace(),
        };
        if !said {
            return false;
        }
    }
    true
}

/// The text with words in the place of its formulas: a plain one in a line is said without its signs, any other is
/// "a formula", once, however many lines it has.
pub(super) fn said(text: &str) -> String {
    let (mut out, mut kept) = (String::new(), 0);
    while let Some(f) = next(text, kept, false) {
        let line = text[..f.from].rfind('\n').map_or(0, |i| i + 1);
        out.push_str(&text[kept..f.from]);
        let inside = &text[f.inside.0..f.inside.1];
        if f.signs != Signs::Apart && plain(inside) {
            out.push_str(&inside.split_whitespace().collect::<Vec<_>>().join(" "));
        } else {
            out.push_str(A_FORMULA);
            // On lines of its own it is a sentence of its own.
            if f.signs == Signs::Apart && leads(&text[line..f.from]) && rest_is_blank(&text[f.to..]) {
                out.push('.');
            }
        }
        kept = f.to;
    }
    out.push_str(&text[kept..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_formula_is_said_and_any_other_is_a_formula() {
        for (written, heard) in [
            ("ties the period $T$ of a planet", "ties the period T of a planet"),
            ("so $x + y = 3$, and \\(a - b\\) too", "so x + y = 3, and a - b too"),
            ("$T^2$ grows as $a^3$ does", "T^2 grows as a^3 does"),
            ("sorted in $O(n log n)$ steps", "sorted in O(n log n) steps"),
            ("the $n$th and the 3$D$ one", "the nth and the 3$D$ one"),
            ("then $\\frac{a}{b}$ and \\(\\sqrt{2}\\) are", "then a formula and a formula are"),
            ("where $x_{1}$ and $x^{10}$ and $2*3$ are", "where a formula and a formula and a formula are"),
            ("$$T$$", "a formula."),
            ("Then $$x = 1$$ holds", "Then a formula holds"),
            ("$$\nT^2 = \\frac{4\\pi^2}{G M} a^3\n$$\nwhere", "a formula.\nwhere"),
            ("It is:\n\\[\na = b\n\n+ c\n\\]", "It is:\na formula."),
            ("> $$\n> x\n> $$", "> a formula."),
        ] {
            assert_eq!(said(written), heard, "{written}");
        }
    }

    #[test]
    fn money_code_and_brackets_stay_as_they_are() {
        for written in [
            "It costs $5 and $10.",
            "From $5–$10, or US$20 and US$30.",
            "It is $5, not 5$.",
            "$ 5 and 6 $",
            "Use `$x$` or `$$y$$` there",
            "Set $HOME and $PATH first",
            "A note \\[1\\] and \\[see below\\]",
            "Pay \\$5 or \\$6",
            "$$ is the process, and $$ again is the process",
            "One $x that never ends",
        ] {
            assert_eq!(said(written), written);
        }
    }

    #[test]
    fn a_formula_being_written_counts_once_it_can_be_one() {
        let begun = |text: &str| next(text, 0, true).is_some_and(|f| !f.whole);
        assert!(begun("$$\nT^2 =") && begun("\\[ a") && begun("\\( a") && begun("$n! = "));
        assert!(!begun("Then $$ x") && !begun("5$ and") && next("$$\nT^2 =", 0, false).is_none());
        let dollar = next("$5 and more. ", 0, true).unwrap();
        assert!(!dollar.holds("$5 and more. ", 11, '.'));
        let factorial = next("$n! = n", 0, true).unwrap();
        assert!(factorial.holds("$n! = n", 2, '!'));
    }

    /// The window draws what it takes for a formula: what the voice takes for one is the same.
    #[test]
    fn the_rule_is_the_windows() {
        let window = include_str!("../../../../../apps/web/src/ui/formulas.ts");
        for part in [
            format!("(?:{})", FUNCTIONS.join("|")),
            format!("MOST_IN_A_LINE = {MOST_IN_A_LINE}"),
            format!("MOST_APART = {MOST_APART}"),
            "const SURE = /[\\\\^_={}]/".into(),
            "(?:th|st|nd|rd|s|D)".into(),
        ] {
            assert!(window.contains(&part), "the window's rule for formulas has changed: {part}");
        }
    }
}
