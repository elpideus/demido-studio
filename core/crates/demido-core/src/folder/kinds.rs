//! What a file is, in the words the window says it with (`features/files/kinds.ts`): a folder sorted by kind stands in
//! the order of the words in that column. A test holds the two lists together.

const KINDS: [(&str, &[&str]); 43] = [
    ("Markdown", &["md", "markdown"]),
    ("Plain text", &["txt", "text"]),
    ("Log", &["log"]),
    ("Rich text", &["rtf"]),
    ("Word document", &["doc", "docx", "odt"]),
    ("Pages document", &["pages"]),
    ("PDF", &["pdf"]),
    ("Book", &["epub", "mobi"]),
    ("Table", &["csv", "tsv"]),
    ("Spreadsheet", &["xls", "xlsx", "ods", "numbers"]),
    ("Slides", &["ppt", "pptx", "odp", "key"]),
    ("JSON", &["json", "jsonc", "json5", "jsonl", "ndjson"]),
    ("YAML", &["yaml", "yml"]),
    ("TOML", &["toml"]),
    ("XML", &["xml"]),
    ("Settings", &["ini", "conf", "cfg", "env", "properties"]),
    ("Database", &["db", "sqlite", "sqlite3"]),
    ("SQL", &["sql"]),
    ("Archive", &["zip", "gz", "tgz", "tar", "xz", "txz", "zst", "tzst", "bz2", "tbz", "tbz2", "7z", "rar"]),
    ("Shell script", &["sh", "bash", "zsh", "fish", "bat", "ps1"]),
    ("Web page", &["html", "htm"]),
    ("Style sheet", &["css", "scss", "less"]),
    ("JavaScript", &["js", "mjs", "cjs", "jsx"]),
    ("TypeScript", &["ts", "tsx"]),
    ("Python", &["py"]),
    ("Rust", &["rs"]),
    ("Go", &["go"]),
    ("Java", &["java"]),
    ("Kotlin", &["kt"]),
    ("Swift", &["swift"]),
    ("C", &["c", "h"]),
    ("C++", &["cpp", "hpp", "cc"]),
    ("C#", &["cs"]),
    ("Ruby", &["rb"]),
    ("PHP", &["php"]),
    ("Lua", &["lua"]),
    ("Notebook", &["ipynb"]),
    ("Chart", &["mmd", "mermaid"]),
    ("Canvas", &["canvas"]),
    ("Font", &["ttf", "otf", "woff", "woff2"]),
    ("Program", &["exe", "msi", "appimage", "deb", "rpm", "dmg", "apk"]),
    ("Library", &["so", "dll", "dylib", "a", "o"]),
    ("Disk image", &["iso", "img"]),
];

/// The endings of files whose text is not looked for in a folder of thousands: each is what its name says.
const TEXT: [&str; 21] = [
    "Markdown",
    "Plain text",
    "Log",
    "Table",
    "JSON",
    "YAML",
    "TOML",
    "XML",
    "Settings",
    "SQL",
    "Shell script",
    "Style sheet",
    "JavaScript",
    "TypeScript",
    "Python",
    "Rust",
    "Go",
    "Java",
    "Kotlin",
    "C",
    "C++",
];

/// A name's ending, in small letters; none for a name that only begins with a dot.
pub fn ending(name: &str) -> String {
    name.rfind('.').filter(|at| *at > 0).map(|at| name[at + 1..].to_lowercase()).unwrap_or_default()
}

fn known(ending: &str) -> Option<&'static str> {
    KINDS.iter().find(|(_, ends)| ends.contains(&ending)).map(|(words, _)| *words)
}

/// `Folder`, `Markdown`, `PNG picture`.
pub fn words(name: &str, folder: bool, shown_as: Option<&str>) -> String {
    if folder {
        return "Folder".into();
    }
    let ending = ending(name);
    if let Some(words) = known(&ending) {
        return words.into();
    }
    let words = match shown_as.unwrap_or("other") {
        "markdown" => "Markdown",
        "html" => "Web page",
        "text" => "Text",
        "image" => "Picture",
        "svg" => "Drawing",
        "pdf" => "PDF",
        "video" => "Video",
        "audio" => "Sound",
        _ => "File",
    };
    if ending.is_empty() || ending.encode_utf16().count() > 5 || matches!(words, "Markdown" | "Web page" | "Text" | "Drawing" | "PDF") {
        return words.into();
    }
    format!("{} {}", ending.to_uppercase(), words.to_lowercase())
}

/// What a file is shown as by its name, where nobody has the time to look into it: text, something else, or not known.
pub fn guess(name: &str) -> Option<super::Kind> {
    let words = known(&ending(name))?;
    Some(if TEXT.contains(&words) { super::Kind::Text } else { super::Kind::Other })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_are_the_windows_own() {
        let window = include_str!("../../../../../apps/web/src/features/files/kinds.ts");
        let mut seen = 0;
        for (at, _) in window.match_indices("...of('").chain(window.match_indices("...code('")) {
            let line = &window[at..at + window[at..].find(')').unwrap()];
            let mut quoted = line.split('\'').skip(1).step_by(2);
            let words = quoted.next().unwrap();
            for ending in quoted {
                assert_eq!(known(ending), Some(words), "{ending}");
                seen += 1;
            }
        }
        assert_eq!(seen, KINDS.iter().map(|(_, ends)| ends.len()).sum::<usize>(), "and no other");
        assert!(TEXT.iter().all(|t| KINDS.iter().any(|(words, _)| words == t)));
    }

    #[test]
    fn a_file_of_no_known_ending_is_said_by_what_it_is() {
        assert_eq!(words("a.png", false, Some("image")), "PNG picture");
        assert_eq!(words("README", false, Some("text")), "Text");
        assert_eq!(words("x.svg", false, Some("svg")), "Drawing");
        assert_eq!(words("x.blend", false, None), "BLEND file");
        assert_eq!(words(".env", false, Some("text")), "Text");
        assert_eq!(words("x.zip", true, None), "Folder");
    }
}
