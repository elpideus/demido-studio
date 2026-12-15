//! What small models get wrong in a Mermaid chart, put right (DECISIONS L36; research note 62). Only its form: not a
//! word is added or changed. Each rule is for one mistake seen in the charts the four test models wrote, and is tried
//! only when a chart cannot be drawn as it is; what cannot be put right for certain is left alone.

/// A chart's kind: Mermaid's first word, after what may stand before it.
pub(super) fn kind(source: &str) -> &str {
    first_line(source).map_or("", |(_, l)| l.split(|c: char| c.is_whitespace() || c == ':' || c == ';' || c == '{').next().unwrap_or(""))
}

/// Its title: after `title`, on its first line (a pie's), on a line of its own, or before it all.
pub(super) fn title(source: &str) -> Option<String> {
    let (head, first) = first_line(source)?;
    let of = |line: &str| line.trim().strip_prefix("title").filter(|r| r.starts_with([' ', ':'])).map(|r| r.trim_matches([' ', ':', '"', '\'']).to_string()).filter(|t| !t.is_empty());
    let on_first = first.split_once(" title ").map(|(_, t)| t.trim().trim_matches('"').to_string()).filter(|t| !t.is_empty());
    on_first.or_else(|| source.lines().enumerate().filter(|(i, _)| *i != head).find_map(|(_, l)| of(l)))
}

/// The line that says what it is, and its place among the lines: after the settings and remarks.
fn first_line(source: &str) -> Option<(usize, &str)> {
    let mut front = false;
    for (i, line) in source.lines().enumerate() {
        let said = line.trim();
        if said == "---" {
            front = !front && i == 0;
            continue;
        }
        if !front && !said.is_empty() && !said.starts_with("%%") {
            return Some((i, said));
        }
    }
    None
}

type Rule = (&'static str, fn(&str, &str) -> Option<String>);

const RULES: [Rule; 12] = [
    ("straight quotes", straight_quotes),
    ("the braces around it left out", braces),
    ("its rows given their colon", pie_rows),
    ("quotes around its labels", labels),
    ("a line between two boxes written as one", open_links),
    ("its rows written as tasks", gantt_rows),
    ("its dates written whole", gantt_dates),
    ("its lines between classes", class_lines),
    ("its states given names without spaces", state_names),
    ("its axes and bars", xy_lines),
    ("its joins", er_joins),
    ("one root for the whole map", one_root),
];

/// Puts a chart right, one rule after another, until it can be drawn. `None`: it cannot be.
pub(super) fn mend<T>(source: &str, drawn: impl Fn(&str) -> Option<T>) -> Option<(String, Vec<&'static str>, T)> {
    let mut text = source.to_string();
    let mut done = Vec::new();
    for (what, rule) in RULES {
        let Some(next) = rule(&text, kind(&text)).filter(|next| *next != text) else { continue };
        text = next;
        done.push(what);
        if let Some(drawing) = drawn(&text) {
            return Some((text, done, drawing));
        }
    }
    // An answer that was cut off ends in the middle of a line: what is whole is drawn.
    let mut lines: Vec<&str> = text.lines().collect();
    for _ in 0..2 {
        lines.pop();
        if lines.len() < 3 {
            break;
        }
        let shorter = lines.join("\n");
        if let Some(drawing) = drawn(&shorter) {
            done.push("its last line, cut off, left out");
            return Some((shorter, done, drawing));
        }
    }
    None
}

fn is_flowchart(kind: &str) -> bool {
    matches!(kind, "graph" | "flowchart")
}

fn each_line(text: &str, mut change: impl FnMut(&str) -> Option<String>) -> Option<String> {
    let head = first_line(text)?.0;
    let mut changed = false;
    let lines: Vec<String> = text
        .lines()
        .enumerate()
        .map(|(i, line)| match (i > head).then(|| change(line)).flatten() {
            Some(new) if new != line => {
                changed = true;
                new
            }
            _ => line.to_string(),
        })
        .collect();
    changed.then(|| lines.join("\n"))
}

fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

fn straight_quotes(text: &str, _: &str) -> Option<String> {
    Some(text.replace(['“', '”', '„', '«', '»'], "\"").replace(['‘', '’'], "'").replace(['–', '—'], "-").replace('→', "-->"))
}

/// `graph TB { … }`.
fn braces(text: &str, kind: &str) -> Option<String> {
    let (head, line) = first_line(text)?;
    if !line.ends_with('{') || kind.is_empty() {
        return None;
    }
    let mut lines: Vec<&str> = text.lines().collect();
    if lines.last()?.trim() == "}" {
        lines.pop();
    }
    let opened = line.trim_end_matches('{').trim_end();
    lines[head] = opened;
    Some(lines.join("\n"))
}

// ───────── pies ─────────

/// `rent 900`, `Rent: 900`, `"Rent" 900`, `A["Rent: 900"]`, `A[Rent] 900`, each a row of a pie as Mermaid has it.
fn pie_rows(text: &str, kind: &str) -> Option<String> {
    if kind != "pie" {
        return None;
    }
    each_line(text, |line| {
        let row = line.trim();
        if row.is_empty() || row.starts_with("%%") || ["title", "showdata", "acctitle", "accdescr"].iter().any(|w| row.to_lowercase().starts_with(w)) {
            return None;
        }
        // The last number, with at most a short unit after it.
        let bytes = row.as_bytes();
        let last = bytes.iter().rposition(u8::is_ascii_digit)?;
        let unit = row[last + 1..].trim().trim_matches(['"', ']', ')', '}', ';', ',', '.']).trim();
        if unit.chars().count() > 8 || unit.contains(' ') {
            return None;
        }
        let first = row[..last].rfind(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').map_or(0, |i| i + row[i..].chars().next().map_or(1, char::len_utf8));
        let number = whole_number(&row[first..=last])?;
        let mut label = row[..first].trim().trim_end_matches([':', '=', '-', ',', '(', '$', '€', '£', ' ', '\'']).trim();
        // A box's name is not the row's: what is in it is.
        if let Some(open) = label.find(['[', '(', '{']).filter(|i| label[..*i].trim().chars().all(char::is_alphanumeric)) {
            label = label[open + 1..].trim_start_matches(['[', '(', '{']);
        }
        let label = label.trim_matches([' ', '"', ']', ')', '}', ':', '[', '(']).replace('"', "'");
        (!label.is_empty()).then(|| format!("{}\"{label}\" : {number}", if indent(line).is_empty() { "    " } else { indent(line) }))
    })
}

/// `1,200` is a thousand and two hundred; `7,5` is seven and a half.
fn whole_number(text: &str) -> Option<String> {
    let text = text.trim_matches([',', '.']);
    let plain = match text.rsplit_once(',') {
        Some((_, after)) if after.len() == 3 => text.replace(',', ""),
        Some(_) => text.replacen(',', ".", 1),
        None => text.to_string(),
    };
    plain.parse::<f64>().ok().filter(|n| n.is_finite())?;
    Some(plain)
}

// ───────── flowcharts ─────────

const SHAPES: [(&str, &str); 14] =
    [("(((", ")))"), ("((", "))"), ("([", "])"), ("[[", "]]"), ("[(", ")]"), ("[/", "/]"), ("[/", "\\]"), ("[\\", "\\]"), ("[\\", "/]"), ("{{", "}}"), ("[", "]"), ("(", ")"), ("{", "}"), (">", "]")];

/// Where the next line between boxes begins, outside quotes.
fn next_link(text: &str) -> Option<usize> {
    let mut quoted = false;
    text.char_indices()
        .find(|(i, c)| {
            if *c == '"' {
                quoted = !quoted;
            }
            !quoted && ["--", "==", "-.", "~~~", "<--", "<=="].iter().any(|l| text[*i..].starts_with(l))
        })
        .map(|(i, _)| i)
}

fn structural(label: &str) -> bool {
    label.contains(['(', ')', '[', ']', '{', '}', '<', '>', '"', '|', ';', '#', '@', '`'])
}

fn quoted(label: &str) -> String {
    format!("\"{}\"", label.trim().trim_matches('"').replace('"', "'"))
}

/// Labels that hold a bracket or another mark Mermaid reads as its own, in quotes: `F[Add milk (optional)]`.
fn labels(text: &str, kind: &str) -> Option<String> {
    if !is_flowchart(kind) {
        return None;
    }
    each_line(text, |line| {
        let said = line.trim();
        if ["style ", "classDef ", "class ", "click ", "linkStyle ", "direction ", "%%", "end"].iter().any(|w| said.starts_with(w)) {
            return None;
        }
        if let Some(name) = said.strip_prefix("subgraph ") {
            let bare = !name.starts_with('"') && !name.contains('[') && name.contains(['(', ')', ':', '&', '/']);
            return bare.then(|| format!("{}subgraph {}", indent(line), quoted(name)));
        }
        let (mut out, mut rest) = (String::new(), line);
        loop {
            let link = next_link(rest);
            let (part, after) = rest.split_at(link.unwrap_or(rest.len()));
            out.push_str(&boxes(part));
            if link.is_none() {
                return Some(out);
            }
            // The link itself, and the words on it between bars.
            let end = after.find(|c: char| !matches!(c, '-' | '=' | '.' | '>' | '<' | '~')).unwrap_or(after.len());
            out.push_str(&after[..end]);
            rest = &after[end..];
            let words = rest.trim_start();
            if let Some(inner) = words.strip_prefix('|')
                && let Some(close) = inner.find('|')
            {
                let label = &inner[..close];
                let bare = !label.trim().starts_with('"') && structural(label);
                out.push_str(&format!("|{}|", if bare { quoted(label) } else { label.to_string() }));
                rest = &inner[close + 1..];
            }
        }
    })
}

/// The boxes of one part of a line, each with its label in quotes when it needs them.
fn boxes(part: &str) -> String {
    let Some(open_at) = part.find(['[', '(', '{', '>']) else { return part.to_string() };
    // A box is a name and what is in it. With no name before the bracket it is none.
    let name = part[..open_at].trim_start();
    if name.trim().is_empty() || name.contains('"') {
        return part.to_string();
    }
    for (open, close) in SHAPES {
        let Some(inside) = part[open_at..].strip_prefix(open) else { continue };
        let Some(close_at) = inside.rfind(close) else { continue };
        let tail = &inside[close_at + close.len()..];
        if !tail.trim().trim_end_matches(';').is_empty() && !tail.trim().starts_with(":::") && !tail.trim().starts_with('&') && !tail.trim().starts_with(|c: char| c.is_alphanumeric()) {
            continue;
        }
        let label = &inside[..close_at];
        let whole = label.trim();
        if whole.len() > 1 && whole.starts_with('"') && whole.ends_with('"') && !whole[1..whole.len() - 1].contains('"') {
            return part.to_string();
        }
        // Two labels one after the other, `B[1] [Pour the milk]`: one label of both.
        let both = whole.replace(&format!("{close} {open}"), " ").replace(&format!("{close}{open}"), " ");
        if structural(&both) || both != whole {
            return format!("{}{open}{}{close}{tail}", &part[..open_at], quoted(&both));
        }
        return part.to_string();
    }
    part.to_string()
}

/// `A -- B`, a line with no end: `A --- B`.
fn open_links(text: &str, kind: &str) -> Option<String> {
    if !is_flowchart(kind) {
        return None;
    }
    each_line(text, |line| {
        let at = next_link(line)?;
        let after = line[at..].strip_prefix("--")?;
        (!after.starts_with(['-', '>', '|', 'x', 'o']) && next_link(after).is_none()).then(|| format!("{}---{after}", &line[..at]))
    })
}

// ───────── Gantt charts ─────────

const GANTT_WORDS: [&str; 14] =
    ["title", "dateformat", "axisformat", "tickinterval", "section", "excludes", "includes", "todaymarker", "weekday", "weekend", "inclusiveenddates", "topaxis", "acctitle", "accdescr"];

fn is_date(word: &str) -> bool {
    let parts: Vec<&str> = word.split('-').collect();
    parts.len() == 3 && parts[0].len() == 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 4 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// `2d`, or the two words `2 days`: how many words it took, and Mermaid's form of it.
fn duration(words: &[&str]) -> Option<(usize, String)> {
    let first = words.first()?;
    let digits = first.len() - first.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.').len();
    if digits == 0 {
        return None;
    }
    let (number, unit, took) = if digits == first.len() { (*first, *words.get(1)?, 2) } else { (&first[..digits], &first[digits..], 1) };
    let unit = match unit.to_lowercase().trim_end_matches(['s', '.']) {
        "d" | "day" | "giorno" | "giorni" => "d",
        "w" | "week" | "settimana" | "settimane" => "w",
        "h" | "hour" | "ora" | "ore" => "h",
        "min" | "minute" | "minuto" | "minuti" => "m",
        _ => return None,
    };
    Some((took, format!("{number}{unit}")))
}

/// A row with its name, its day and how long it takes in whatever order, as a task: `Paint : 2027-03-04, 2d`.
fn gantt_rows(text: &str, kind: &str) -> Option<String> {
    if kind != "gantt" {
        return None;
    }
    each_line(text, |line| {
        let row = line.trim();
        let first = row.split(|c: char| c.is_whitespace() || c == ':').next()?.to_lowercase();
        if row.is_empty() || row.starts_with("%%") || GANTT_WORDS.contains(&first.as_str()) {
            return None;
        }
        // A task as Mermaid has it has its day or its length after the colon.
        if let Some((name, after)) = row.split_once(':')
            && !name.trim().is_empty()
            && !name.split([' ', ',']).any(|w| is_date(w.trim()))
            && after.split([',', ' ']).any(|w| is_date(w.trim()) || duration(&[w.trim()]).is_some() || w.trim() == "after")
        {
            return None;
        }
        let words: Vec<&str> = row.split([' ', ',', ':', '"', '\t', '(', ')', '[', ']']).filter(|w| !w.is_empty()).collect();
        let (mut name, mut date, mut long) = (Vec::new(), None, None);
        let mut i = 0;
        while i < words.len() {
            if date.is_none() && is_date(words[i]) {
                date = Some(words[i]);
            } else if long.is_none()
                && let Some((took, form)) = duration(&words[i..])
            {
                long = Some(form);
                i += took - 1;
            } else {
                name.push(words[i]);
            }
            i += 1;
        }
        let long = long?;
        (!name.is_empty()).then(|| format!("{}{} : {}{long}", if indent(line).is_empty() { "    " } else { indent(line) }, name.join(" "), date.map(|d| format!("{d}, ")).unwrap_or_default()))
    })
}

/// `3/2/2027` where `MM/DD/YYYY` was said: `03/02/2027`.
fn gantt_dates(text: &str, kind: &str) -> Option<String> {
    if kind != "gantt" || !text.contains("MM/DD") && !text.contains("DD/MM") {
        return None;
    }
    each_line(text, |line| {
        let words: Vec<String> = line
            .split(' ')
            .map(|word| {
                let (core, tail) = word.split_at(word.trim_end_matches([',', ';']).len());
                let parts: Vec<&str> = core.split('/').collect();
                let a_date = parts.len() == 3 && parts[2].len() == 4 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
                if a_date { format!("{:0>2}/{:0>2}/{}{tail}", parts[0], parts[1], parts[2]) } else { word.to_string() }
            })
            .collect();
        Some(words.join(" "))
    })
}

// ───────── classes, states, axes, joins, maps ─────────

/// `Author "1" * "many" Book`: a line.
fn class_lines(text: &str, kind: &str) -> Option<String> {
    if !kind.starts_with("classDiagram") {
        return None;
    }
    const LINES: [&str; 16] = ["<|--", "--|>", "*--", "--*", "o--", "--o", "-->", "<--", "--", "..>", "<..", "..|>", "<|..", "..", "<-->", "()--"];
    each_line(text, |line| {
        let new = line.to_string();
        // A name, perhaps how many in quotes, marks, perhaps how many, a name.
        let said = new.trim();
        let marks = said.find(['*', '<', '>', '|', '-', '.', '='])?;
        let before = said[..marks].trim();
        let rest = &said[marks..];
        let after = rest.trim_start_matches(|c: char| matches!(c, '*' | '<' | '>' | '|' | '-' | '.' | '=' | 'o') && !c.is_alphanumeric() || c == ' ');
        let mark = rest[..rest.len() - after.len()].trim();
        let side = |s: &str| {
            let name = s.split('"').next_back().unwrap_or("").trim();
            let first = s.split('"').next().unwrap_or("").trim();
            !s.contains(['{', '}', '(', ':', '+', '#']) && (s.matches('"').count() == 2 || s.matches('"').count() == 0) && (name.split(' ').count() == 1 && first.split(' ').count() == 1)
        };
        let to = after.split(':').next().unwrap_or("").trim();
        if before.is_empty() || to.is_empty() || !side(before) || !side(to) || LINES.contains(&mark) {
            return Some(new);
        }
        Some(format!(
            "{}{before} {} {after}",
            indent(line),
            if mark.contains("<|") {
                "<|--"
            } else if mark.contains("|>") {
                "--|>"
            } else {
                "--"
            }
        ))
    })
}

/// `Order placed --> Paid : pays`: a state's name has no spaces, and is shown as it was written.
fn state_names(text: &str, kind: &str) -> Option<String> {
    if !kind.starts_with("stateDiagram") {
        return None;
    }
    let mut named: Vec<String> = Vec::new();
    let mut name = |said: &str| {
        let said = said.trim().trim_matches('"').trim();
        if said == "[*]" || said.is_empty() {
            return "[*]".to_string();
        }
        let said = said.trim_matches(['[', ']']);
        let id: String = said.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect();
        if id != said && !named.iter().any(|n| n == said) {
            named.push(said.to_string());
        }
        id
    };
    let body = each_line(text, |line| {
        let arrow = ["-->", "->", "--"].into_iter().find(|a| line.contains(a))?;
        let (from, rest) = line.split_once(arrow)?;
        let (to, label) = rest.split_once(':').map_or((rest, None), |(to, l)| (to, Some(l.trim())));
        if from.contains(['{', '}']) || to.contains("--") {
            return None;
        }
        Some(format!("{}{} --> {}{}", indent(line), name(from), name(to), label.map(|l| format!(" : {l}")).unwrap_or_default()))
    })?;
    let head = first_line(&body)?.0;
    let mut lines: Vec<String> = body.lines().map(str::to_string).collect();
    for said in named.iter().rev() {
        let id: String = said.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect();
        lines.insert(head + 1, format!("    state \"{}\" as {id}", said.replace('"', "'")));
    }
    Some(lines.join("\n"))
}

/// `xaxis`, `y-axis ["km"]`, `bar "Monday" 5, "Wednesday" 8`, `bar 5, 8`.
fn xy_lines(text: &str, kind: &str) -> Option<String> {
    if !kind.starts_with("xychart") {
        return None;
    }
    each_line(text, |line| {
        let said = line.trim();
        let said = said.strip_prefix("xaxis").map(|r| format!("x-axis{r}")).or_else(|| said.strip_prefix("yaxis").map(|r| format!("y-axis{r}"))).unwrap_or_else(|| said.to_string());
        let said = said.replacen("-axis label ", "-axis ", 1);
        if let Some(one) = said.strip_prefix("y-axis").map(str::trim)
            && one.starts_with('[')
            && !one.contains(',')
        {
            return Some(format!("{}y-axis {}", indent(line), quoted(one.trim_matches(['[', ']']))));
        }
        for word in ["bar", "line"] {
            if let Some(values) = said.strip_prefix(word).filter(|v| v.starts_with([' ', ':'])) {
                let values = values.trim_start_matches([' ', ':']);
                if values.starts_with('[') && values.ends_with(']') && !values.contains('"') {
                    break;
                }
                // Only the numbers outside quotes.
                let bare: String = values.split('"').step_by(2).collect::<Vec<_>>().join(" ");
                let numbers: Vec<&str> = bare.split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-').filter(|n| n.parse::<f64>().is_ok()).collect();
                return (!numbers.is_empty()).then(|| format!("{}{word} [{}]", indent(line), numbers.join(", ")));
            }
        }
        Some(format!("{}{said}", indent(line)))
    })
}

/// `||--o--o{`: a join is two ends and one line.
fn er_joins(text: &str, kind: &str) -> Option<String> {
    if kind != "erDiagram" {
        return None;
    }
    each_line(text, |line| {
        let words: Vec<String> = line
            .split(' ')
            .map(|w| {
                let parts: Vec<&str> = w.split("--").collect();
                if parts.len() > 2 && w.starts_with(['|', '}', 'o']) { format!("{}--{}", parts[0], parts[parts.len() - 1]) } else { w.to_string() }
            })
            .collect();
        Some(words.join(" "))
    })
}

/// A mind map whose branches stand beside its root, put under it.
fn one_root(text: &str, kind: &str) -> Option<String> {
    if kind != "mindmap" {
        return None;
    }
    let head = first_line(text)?.0;
    let lines: Vec<&str> = text.lines().collect();
    let root = lines.iter().skip(head + 1).position(|l| !l.trim().is_empty())? + head + 1;
    let depth = indent(lines[root]).len();
    if !lines.iter().skip(root + 1).any(|l| !l.trim().is_empty() && indent(l).len() <= depth) {
        return None;
    }
    let moved: Vec<String> = lines.iter().enumerate().map(|(i, l)| if i > root && !l.trim().is_empty() { format!("{}{l}", " ".repeat(depth + 2)) } else { l.to_string() }).collect();
    Some(moved.join("\n"))
}

// ───────── as it was meant ─────────

/// What can be drawn, and would say something else than was meant. Done to every chart, whoever wrote it.
pub(super) fn as_meant(source: &str) -> (String, Vec<&'static str>) {
    let mut text = inks(source);
    let mut done = Vec::new();
    for (what, rule) in [("its tasks joined by their names", after_names as fn(&str, &str) -> Option<String>), ("its types kept", class_types), ("its bars counted from zero", from_zero)] {
        if let Some(next) = rule(&text, kind(&text)).filter(|next| *next != text) {
            text = next;
            done.push(what);
        }
    }
    (plan_axis(&text).unwrap_or(text), done)
}

/// The days under a plan: each once, and as short as they can be. Mermaid writes whole dates as often as they fit,
/// half days among them, so that each is there twice.
fn plan_axis(text: &str) -> Option<String> {
    if kind(text) != "gantt" || !text.contains("YYYY-MM-DD") {
        return None;
    }
    let (mut first, mut last, mut long) = (i64::MAX, i64::MIN, 0.0f64);
    for rest in text.lines().filter_map(|l| l.split_once(':')).map(|(_, rest)| rest) {
        for part in rest.split(',').map(str::trim) {
            if is_date(part) {
                let parts: Vec<i64> = part.split('-').filter_map(|n| n.parse().ok()).collect();
                // Near enough to tell days from months: a month is thirty days and a half.
                let day = parts[0] * 365 + (parts[1] * 61) / 2 + parts[2];
                (first, last) = (first.min(day), last.max(day));
            } else if let Some((_, form)) = duration(&[part]) {
                let number: f64 = form[..form.len() - 1].parse().unwrap_or(0.0);
                long += number
                    * match &form[form.len() - 1..] {
                        "w" => 7.0,
                        "d" => 1.0,
                        "h" => 1.0 / 24.0,
                        _ => 1.0 / 1440.0,
                    };
            }
        }
    }
    // Between its days, and at most as long as all its tasks one after another.
    let span = long.max(if last >= first { (last - first) as f64 } else { 0.0 });
    let head = first_line(text)?.0;
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    if !text.contains("axisFormat") && span >= 2.0 {
        lines.insert(head + 1, format!("    axisFormat {}", if span > 400.0 { "%b %Y" } else { "%-d %b" }));
    }
    if !text.contains("tickInterval") && (2.0..=16.0).contains(&span) {
        lines.insert(head + 1, "    tickInterval 1day".into());
    }
    Some(lines.join("\n"))
}

/// `cover : after buy paint, 1d`, where the other task is named and has no id: Mermaid would not find it, and put the
/// task at the beginning of time. The tasks are given ids. One that comes after nothing here comes after the one above.
fn after_names(text: &str, kind: &str) -> Option<String> {
    if kind != "gantt" || !text.contains("after ") {
        return None;
    }
    const MARKS: [&str; 5] = ["done", "active", "crit", "milestone", "vert"];
    // Each task's name and its id, if it has one, by its line.
    let mut tasks: Vec<(usize, String, Option<String>)> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let Some((name, after)) = line.split_once(':') else { continue };
        let first = name.split_whitespace().next().unwrap_or("").to_lowercase();
        if name.trim().is_empty() || GANTT_WORDS.contains(&first.as_str()) || line.trim().starts_with("%%") {
            continue;
        }
        let own = after
            .split(',')
            .map(str::trim)
            .find(|p| !MARKS.contains(p))
            .filter(|p| !p.is_empty() && !p.starts_with("after ") && !p.starts_with("until ") && !is_date(p) && !p.contains('/') && duration(&[p]).is_none() && !p.contains(' '));
        tasks.push((i, name.trim().to_lowercase(), own.map(str::to_string)));
    }
    let known = |id: &str| tasks.iter().any(|t| t.2.as_deref() == Some(id));
    let unknown = text.lines().filter_map(|l| l.split_once(':')?.1.split(',').map(str::trim).find_map(|p| p.strip_prefix("after "))).any(|ids| !known(ids.trim()) && !ids.split(' ').all(known));
    if !unknown {
        return None;
    }
    let id = |i: usize| tasks.iter().find(|t| t.0 == i).map(|t| t.2.clone().unwrap_or_else(|| format!("task{i}")));
    let lines: Vec<String> = text
        .lines()
        .enumerate()
        .map(|(i, line)| {
            let Some(task) = tasks.iter().find(|t| t.0 == i) else { return line.to_string() };
            let (name, rest) = line.split_once(':').expect("a task has one");
            let mut parts: Vec<String> = Vec::new();
            for part in rest.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                match part.strip_prefix("after ").map(str::trim) {
                    Some(ids) if ids.split(' ').all(known) => parts.push(part.to_string()),
                    Some(said) => {
                        let said = said.trim_matches('"').to_lowercase();
                        if let Some(other) = tasks.iter().find(|t| t.0 != i && t.1 == said).and_then(|t| id(t.0)) {
                            parts.push(format!("after {other}"));
                        }
                    }
                    None => parts.push(part.to_string()),
                }
            }
            if task.2.is_none() {
                let at = parts.iter().take_while(|p| MARKS.contains(&p.as_str())).count();
                parts.insert(at, id(i).expect("it is a task"));
            }
            format!("{name}: {}", parts.join(", "))
        })
        .collect();
    Some(lines.join("\n"))
}

/// `List<Book>` in a class: Mermaid writes it `List~Book~`, and draws the other with the `<Book>` gone.
fn class_types(text: &str, kind: &str) -> Option<String> {
    if !kind.starts_with("classDiagram") || !text.contains('<') {
        return None;
    }
    each_line(text, |line| {
        if line.contains("<<") || line.contains("--") || line.contains("..") || line.contains("<|") {
            return None;
        }
        let mut new = line.to_string();
        while let Some(open) = new.find('<') {
            let close = new[open..].find('>').map(|i| open + i)?;
            new = format!("{}~{}~{}", &new[..open], new[open + 1..close].replace(", ", ","), &new[close + 1..]);
        }
        Some(new)
    })
}

/// Bars stand for how much, so they begin at zero. Mermaid begins its axis at the smallest, which then looks like none.
fn from_zero(text: &str, kind: &str) -> Option<String> {
    if !kind.starts_with("xychart") || text.contains("-->") {
        return None;
    }
    let values = |line: &str| -> Option<Vec<f64>> {
        let said = line.trim();
        let rest = said.strip_prefix("bar").or_else(|| said.strip_prefix("line"))?;
        let inside = rest.split_once('[')?.1.split_once(']')?.0;
        inside.split(',').map(|n| n.trim().parse::<f64>().ok()).collect()
    };
    let all: Vec<f64> = text.lines().filter_map(values).flatten().collect();
    let bars = text.lines().any(|l| l.trim().starts_with("bar") && values(l).is_some());
    let (least, most) = all.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    if !bars || least < 0.0 || most <= 0.0 {
        return None;
    }
    let range = format!("0 --> {}", a_round_top(most));
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| {
            if !found && line.trim().starts_with("y-axis") {
                found = true;
                return format!("{} {range}", line.trim_end());
            }
            line.to_string()
        })
        .collect();
    if !found {
        lines.insert(first_line(text)?.0 + 1, format!("    y-axis {range}"));
    }
    Some(lines.join("\n"))
}

/// The next of 1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6 or 8 times a power of ten: where an axis ends well.
fn a_round_top(most: f64) -> f64 {
    let power = 10f64.powf(most.log10().floor());
    let top = [1.0, 1.2, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0].into_iter().map(|s| s * power).find(|t| *t >= most * 0.9999).unwrap_or(most);
    // Not 0.30000000000000004.
    (top * 1e6 / power).round() / 1e6 * power
}

/// A box a model coloured by itself, with no colour for its words, given one that reads on it: Demido's dark theme
/// writes light words, which a pale pink box swallows.
fn inks(source: &str) -> String {
    if !source.contains("fill:") && !source.contains("fill :") {
        return source.to_string();
    }
    let lines: Vec<String> = source
        .lines()
        .map(|line| {
            let said = line.trim_start();
            if !(said.starts_with("style ") || said.starts_with("classDef ")) || said.contains(",color:") || said.contains(" color:") {
                return line.to_string();
            }
            let Some(fill) = said.split("fill:").nth(1).map(|f| f.trim_start().split([',', ';', ' ']).next().unwrap_or("")) else { return line.to_string() };
            let Some(light) = lightness(fill) else { return line.to_string() };
            format!("{},color:{}", line.trim_end().trim_end_matches(';'), if light > 0.2 { "#161616" } else { "#ffffff" })
        })
        .collect();
    lines.join("\n")
}

/// How light a colour is, from 0 to 1: its relative luminance.
fn lightness(colour: &str) -> Option<f64> {
    let named = match colour.to_lowercase().as_str() {
        "white" => "#ffffff",
        "black" => "#000000",
        "red" => "#ff0000",
        "green" => "#008000",
        "blue" => "#0000ff",
        "yellow" => "#ffff00",
        "orange" => "#ffa500",
        "purple" => "#800080",
        "pink" => "#ffc0cb",
        "gray" | "grey" => "#808080",
        "brown" => "#a52a2a",
        "cyan" | "aqua" => "#00ffff",
        "gold" => "#ffd700",
        "teal" => "#008080",
        "navy" => "#000080",
        "lime" => "#00ff00",
        "tomato" | "coral" => "#ff7f50",
        c if c.starts_with("light") || c.starts_with("pale") => "#dddddd",
        c if c.starts_with("dark") => "#333333",
        _ => "",
    };
    let hex = if named.is_empty() { colour.strip_prefix('#')?.to_string() } else { named[1..].to_string() };
    let hex: String = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex };
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let part = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok().map(|v| f64::from(v) / 255.0).map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
    Some(0.2126 * part(0)? + 0.7152 * part(2)? + 0.0722 * part(4)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::{Look, draw};

    fn mended(source: &str) -> Vec<String> {
        draw(source, &Look::default()).unwrap_or_else(|e| panic!("{e}\n{source}")).mended.clone()
    }

    /// Each as one of the test models wrote it (research note 62).
    #[test]
    fn what_small_models_get_wrong_is_put_right() {
        for source in [
            "pie\n    title Spending\n    rent 900\n    food 400",
            "pie\n  A[\"Rent: 900\"]\n  B[\"Food: 400\"]",
            "pie\n    A[Rent] 900\n    A[Food] 400",
            "pie title Monthly\n    Rent : 900\n    Food : 400.5",
            "pie\nWork: 8 hours\nSleep: 7 hours",
        ] {
            assert_eq!(mended(source), ["its rows given their colon"], "{source}");
        }
        assert_eq!(pie_rows("pie\n    A[\"Rent: 1,200 €\"]\n    \"Two words\" 7,5", "pie").unwrap(), "pie\n    \"Rent\" : 1200\n    \"Two words\" : 7.5");
        for source in [
            "graph TD\n    A[Stir] --> B[Add milk (optional)]\n    B --> C{Leaves (Cups: 1-2, Time: 3-5 mins)}",
            "graph TD\n    A[Start] --> B[1] [Pour milk into a cup]\n    B --> C[2] [Heat water]",
            "graph TD\n    D[Think] --> E[Take it? (Yes) -> A1]\n    E -->|if (wet)| F((Go))",
            "flowchart TD\n    subgraph Kitchen (small)\n    A --> B\n    end\n    B --> C[a \"quoted\" word]",
        ] {
            assert_eq!(mended(source), ["quotes around its labels"], "{source}");
        }
        assert_eq!(
            labels("graph TD\n    A[Stir] --> B[Add milk (optional)]:::warm\n    B -->|if (wet)| C", "graph").unwrap(),
            "graph TD\n    A[Stir] --> B[\"Add milk (optional)\"]:::warm\n    B -->|\"if (wet)\"| C"
        );
        assert_eq!(mended("graph TB {\n    A[One] --> B[Two]\n}"), ["the braces around it left out"]);
        assert_eq!(mended("graph TD\n    A[\"label\"] -- B\n    A -- C"), ["a line between two boxes written as one"]);
        assert_eq!(mended("gantt\n    title Painting\n    dateFormat YYYY-MM-DD\n    Paint 1 day, 2026-03-21\n    Dry 2 days, 2026-03-22"), ["its rows written as tasks"]);
        assert_eq!(mended("gantt\n    dateFormat  MM/DD/YYYY\n    section Room\n    Buy paint : 2/2/2027, 1d\n    Paint : 2/4/2027, 2d"), ["its dates written whole"]);
        assert_eq!(mended("classDiagram\n    class Author {\n        -string name\n    }\n    Author \"1\" * \"many\" Book"), ["its lines between classes"]);
        assert_eq!(mended("mindmap\n  Learning Italian\n  Words\n    Food\n  Grammar"), ["one root for the whole map"]);
        assert_eq!(mended("xychart-beta\n    x-axis [\"Mon\", \"Wed\"]\n    y-axis [\"Distance (km)\"]\n    bar \"Mon\" 5, \"Wed\" 8"), ["its axes and bars"]);
        assert_eq!(mended("erDiagram\n    USERS ||--o--o{ POSTS : wrote"), ["its joins"]);
        assert_eq!(mended("graph TD\n    A[One] --> B[Two]\n    B --> C[Three]\n    C --> D[Fo"), ["its last line, cut off, left out"]);
    }

    #[test]
    fn what_is_right_is_left_as_it_is() {
        for source in [
            "flowchart TD\n    A[\"Stir (well)\"] -->|Yes| B{Is it? Yes}\n    B -- no --> C((Round))\n    C -.-> D[(Data)] & E([Pill])\n    E ==> F[/Lean/]",
            "pie title Fruit\n    \"Apples\" : 40\n    \"Pears: ripe\" : 25",
            "stateDiagram-v2\n    [*] --> Closed\n    Closed --> Open : push\n    Open --> [*]",
            "classDiagram\n    class Car {\n        +List~Door~ doors\n        +drive(int km) bool\n    }\n    Driver \"1\" --> \"many\" Car : drives\n    Car <|-- Van",
            "sequenceDiagram\n    Ann->>Shop: Open (now)?\n    loop daily\n    Shop-->>Ann: Until six\n    end",
        ] {
            assert!(mended(source).is_empty(), "{source}: {:?}", mended(source));
            // Nor does any rule change it, were it tried.
            for (what, rule) in RULES {
                assert!(rule(source, kind(source)).is_none_or(|new| new == source), "{what}: {source}\n{:?}", rule(source, kind(source)));
            }
        }
    }

    #[test]
    fn a_chart_says_what_was_meant() {
        // Named by its name: Mermaid draws this, with the later tasks in 1970.
        let plan = "gantt\n    dateFormat YYYY-MM-DD\n    buy paint : 2027-03-01, 1d\n    cover : after Buy paint, 1d\n    dry : done, after nothing here, 1d";
        let (text, done) = as_meant(plan);
        assert_eq!(done, ["its tasks joined by their names"]);
        assert!(text.contains("buy paint : task2, 2027-03-01, 1d\n    cover : task3, after task2, 1d\n    dry : done, task4, 1d"), "{text}");
        assert!(text.contains("tickInterval 1day") && text.contains("axisFormat %-d %b"), "{text}");
        assert!(as_meant("gantt\n    dateFormat YYYY-MM-DD\n    A task : a, 2027-03-01, 1d\n    B : b, after a, 3d\n    C : after a b, 1d").1.is_empty());
        // Bars from zero, up to a round number; what says its own range is let be, and so is a line alone.
        let (text, done) = as_meant("xychart-beta\n    y-axis \"km\"\n    bar [5, 8, 3, 11]");
        assert_eq!((text.as_str(), done.len()), ("xychart-beta\n    y-axis \"km\" 0 --> 12\n    bar [5, 8, 3, 11]", 1));
        assert!(as_meant("xychart-beta\n    bar [0.2, 0.31]").0.contains("y-axis 0 --> 0.4"));
        for own in ["xychart-beta\n    y-axis 2 --> 9\n    bar [5, 8]", "xychart-beta\n    line [5, 8]", "xychart-beta\n    bar [-5, 8]"] {
            assert_eq!(as_meant(own).0, own);
        }
        // A type in angle brackets, which would be drawn without it.
        let (text, done) = as_meant("classDiagram\n    class Book {\n        +List<Author> authors\n        +Map<String, Int> count\n    }\n    Book <|-- Novel\n    <<interface>> Book");
        assert_eq!(
            (text.as_str(), done.len()),
            ("classDiagram\n    class Book {\n        +List~Author~ authors\n        +Map~String,Int~ count\n    }\n    Book <|-- Novel\n    <<interface>> Book", 1)
        );
        assert!(draw(&text, &Look::default()).unwrap().svg.contains("List&lt;Author"));
        // Words that can be read on a box of the model's own colour.
        assert!(as_meant("graph TD\n  A-->B\n  style A fill:#f9f,stroke:#333").0.ends_with("stroke:#333,color:#161616"));
        assert!(as_meant("graph TD\n  A-->B\n  classDef cold fill:navy;").0.ends_with("fill:navy,color:#ffffff"));
        assert!(!as_meant("graph TD\n  A-->B\n  style A fill:#f9f,color:#000").0.contains("#161616"));
    }
}
