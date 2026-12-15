//! What small models get wrong in a Pine script, mended (DECISIONS M28, as L36 does for charts): each rule for one
//! mistake seen in the trials, tried only when a script does not run as it is written, and said.

/// The script mended, and what was done, when any rule applied.
pub fn mend(source: &str) -> Option<(String, Vec<&'static str>)> {
    let mut said = Vec::new();
    let mut out = source.to_string();
    if let Some(m) = semicolons(&out) {
        out = m;
        said.push("took out the semicolons");
    }
    if let Some((m, what)) = one_declaration(&out) {
        out = m;
        said.push(what);
    }
    if let Some(m) = stray_indents(&out) {
        out = m;
        said.push("put lines indented by a stray space or two in line with their block");
    }
    (!said.is_empty()).then_some((out, said))
}

/// Where a line's code ends: before a `//` comment that is not inside a text.
fn code_end(line: &str) -> usize {
    let mut quote: Option<char> = None;
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    for (k, &(i, c)) in chars.iter().enumerate() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '/' && chars.get(k + 1).is_some_and(|n| n.1 == '/') => return i,
            None => {}
        }
    }
    line.len()
}

/// The parts of a line's code between semicolons outside texts.
fn split_outside_texts(code: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut quote: Option<char> = None;
    let mut from = 0;
    for (i, c) in code.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == ';' => {
                parts.push(&code[from..i]);
                from = i + 1;
            }
            None => {}
        }
    }
    parts.push(&code[from..]);
    parts
}

/// Pine has no semicolons: one at a line's end goes, and statements a line holds are put on lines of their own,
/// as far in as the line was.
fn semicolons(source: &str) -> Option<String> {
    let mut changed = false;
    let mut out = Vec::new();
    for line in source.lines() {
        let end = code_end(line);
        let (code, comment) = line.split_at(end);
        let parts = split_outside_texts(code);
        if parts.len() == 1 {
            out.push(line.to_string());
            continue;
        }
        changed = true;
        let indent: String = code.chars().take_while(|c| c.is_whitespace()).collect();
        let statements: Vec<&str> = parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
        for (k, statement) in statements.iter().enumerate() {
            let tail = if k + 1 == statements.len() && !comment.is_empty() { format!(" {}", comment.trim()) } else { String::new() };
            out.push(format!("{indent}{statement}{tail}"));
        }
        if statements.is_empty() && !comment.is_empty() {
            out.push(format!("{indent}{}", comment.trim()));
        }
    }
    changed.then(|| out.join("\n"))
}

/// A script declares itself once: given both `indicator(…)` and `strategy(…)`, the one it is kept (a strategy when it
/// places orders), the other taken out, with the lines it runs on while its brackets are open.
fn one_declaration(source: &str) -> Option<(String, &'static str)> {
    let lines: Vec<&str> = source.lines().collect();
    let starts = |l: &str, names: &[&str]| {
        let t = l.trim_start();
        names.iter().any(|n| t.strip_prefix(n).is_some_and(|rest| rest.trim_start().starts_with('(')))
    };
    let indicator = lines.iter().any(|l| starts(l, &["indicator", "study"]));
    let strategy = lines.iter().any(|l| starts(l, &["strategy"]));
    if !(indicator && strategy) {
        return None;
    }
    let orders = ["strategy.entry", "strategy.order", "strategy.close", "strategy.exit"].iter().any(|o| source.contains(o));
    let (drop, what): (&[&str], _) =
        if orders { (&["indicator", "study"], "took out indicator(…): a script that places orders is a strategy") } else { (&["strategy"], "took out strategy(…): the script places no orders") };
    let mut out = Vec::new();
    let mut depth = 0i32;
    for line in lines {
        if depth > 0 || starts(line, drop) {
            let code = &line[..code_end(line)];
            depth += code.matches('(').count() as i32 - code.matches(')').count() as i32;
            depth = depth.max(0);
            continue;
        }
        out.push(line);
    }
    Some((out.join("\n"), what))
}

/// A line indented by other than steps of four, after a line that is whole, is taken by Pine for the one before
/// going on, and the script fails: it goes in line with the line before, or under it when that opens a block.
fn stray_indents(source: &str) -> Option<String> {
    let mut changed = false;
    let mut out: Vec<String> = Vec::new();
    let mut depth = 0i32;
    // The last line of code: its indentation, whether it opens a block, whether it is whole.
    let mut before: Option<(usize, bool, bool)> = None;
    for line in source.lines() {
        let code = line[..code_end(line)].trim_end();
        if code.trim().is_empty() {
            out.push(line.to_string());
            continue;
        }
        let width = code.chars().take_while(|c| *c == ' ').count();
        let body = code.trim_start();
        let mut indent = width;
        if depth == 0
            && !width.is_multiple_of(4)
            && let Some((at, opens, whole)) = before
            && whole
        {
            indent = if opens { at + 4 } else { at };
            changed = true;
        }
        depth = (depth + code.matches(['(', '[']).count() as i32 - code.matches([')', ']']).count() as i32).max(0);
        let opens = body.starts_with("if ") || body == "else" || body.starts_with("else ");
        let whole = depth == 0 && !body.ends_with([',', '+', '-', '*', '/', '?', ':', '=', '(']) && !body.ends_with(" and") && !body.ends_with(" or");
        before = Some((indent, opens, whole));
        out.push(format!("{}{}", " ".repeat(indent), &line[width..]));
    }
    changed.then(|| out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semicolons_go_and_statements_get_lines_of_their_own() {
        let (m, said) = mend("indicator(\"x\");\nfast = ta.ema(close, 9); slow = ta.ema(close, 21) // the two\nplot(fast, \"a;b\");").unwrap();
        assert_eq!(m, "indicator(\"x\")\nfast = ta.ema(close, 9)\nslow = ta.ema(close, 21) // the two\nplot(fast, \"a;b\")");
        assert_eq!(said, ["took out the semicolons"]);
        let (m, _) = mend("if close > open\n    strategy.entry(\"L\", strategy.long); strategy.close(\"S\");").unwrap();
        assert_eq!(m, "if close > open\n    strategy.entry(\"L\", strategy.long)\n    strategy.close(\"S\")");
        assert!(mend("plot(close) // a; b").is_none(), "a semicolon in a comment is left");
    }

    #[test]
    fn a_script_declares_itself_once() {
        let both = "//@version=6\nindicator(\"A\", overlay=true)\nstrategy(\"A\",\n     overlay=true)\nif close > open\n    strategy.entry(\"L\", strategy.long)";
        let (m, said) = mend(both).unwrap();
        assert_eq!(m, "//@version=6\nstrategy(\"A\",\n     overlay=true)\nif close > open\n    strategy.entry(\"L\", strategy.long)");
        assert!(said[0].starts_with("took out indicator"));
        let (m, said) = mend("strategy(\"A\", overlay=true,\n     initial_capital=1000)\nindicator(\"A\")\nplot(close)").unwrap();
        assert_eq!(m, "indicator(\"A\")\nplot(close)");
        assert!(said[0].starts_with("took out strategy"));
        assert!(mend("strategy(\"A\")\nif close > open\n    strategy.entry(\"L\", strategy.long)").is_none());
    }

    #[test]
    fn a_line_indented_by_a_stray_space_goes_in_line_with_its_block() {
        let (m, said) = mend("length = input.int(20)\n deviation = 2\nif close > open\n  strategy.entry(\"L\", strategy.long)\nplot(close,\n     \"c\")").unwrap();
        assert_eq!(m, "length = input.int(20)\ndeviation = 2\nif close > open\n    strategy.entry(\"L\", strategy.long)\nplot(close,\n     \"c\")");
        assert_eq!(said.len(), 1);
        assert!(mend("x = close +\n     open\nplot(x)").is_none(), "a line going on from an operator is left");
    }
}
