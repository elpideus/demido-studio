//! A changed file of the window, compiled as it is changed (DECISIONS I21): TypeScript and JSX into JavaScript with oxc,
//! in the core, with no Node and nothing downloaded. Every element is marked with where it is written, as the build marks
//! Demido's own (`data-d`), and every import is asked of the window as it runs (`__demido.need`): the same React, the
//! same stores and the same parts as the window the file is swapped into.

use oxc::allocator::Allocator;
use oxc::ast::ast::{
    ExportFromDeclaration, ImportDeclaration, ImportDeclarationSpecifier, ImportExpression, ImportMeta, JSXAttributeItem, JSXAttributeName, JSXElementName, JSXOpeningElement, ModuleExportName,
    Statement,
};
use oxc::ast_visit::{Visit, walk};
use oxc::codegen::Codegen;
use oxc::parser::Parser;
use oxc::semantic::SemanticBuilder;
use oxc::span::SourceType;
use oxc::transformer::{TransformOptions, Transformer};

/// Elements too small or too many to mark, as the build leaves them (apps/web/changeable.ts).
const UNMARKED: [&str; 25] = [
    "path",
    "circle",
    "rect",
    "line",
    "polyline",
    "polygon",
    "ellipse",
    "g",
    "defs",
    "linearGradient",
    "radialGradient",
    "stop",
    "use",
    "clipPath",
    "mask",
    "symbol",
    "title",
    "desc",
    "tspan",
    "br",
    "wbr",
    "style",
    "script",
    "option",
    "col",
];

/// What the window has, for the names a changed file imports.
pub trait Finds {
    /// Whether a path is a file of the window as it is now (Demido's, or one a change made).
    fn has(&self, path: &str) -> bool;
    /// What a file of the window exports, when that is known (`*` among them: it passes on another's).
    fn exports(&self, path: &str) -> Option<Vec<String>>;
    /// A part the window has by name (a package, one of Demido's pictures), with the names it imports from it (`*`:
    /// all of it).
    fn part(&self, name: &str) -> Option<Vec<String>>;
    /// The parts there are, to say when one is not.
    fn parts(&self) -> Vec<String>;
}

/// Where an import leads.
#[derive(Debug, PartialEq)]
enum Led {
    File(String),
    Part(String),
    /// A style sheet of Demido's: already in the page.
    Style,
}

/// `a/b/../c` as `a/c`.
fn tidy(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            p => out.push(p),
        }
    }
    out.join("/")
}

fn lead(from: &str, spec: &str, finds: &dyn Finds) -> Result<Led, String> {
    let base = if let Some(rest) = spec.strip_prefix("@/") {
        format!("src/{rest}")
    } else if spec.starts_with('.') {
        let dir = from.rsplit_once('/').map_or("", |(d, _)| d);
        tidy(&format!("{dir}/{spec}"))
    } else {
        return match finds.part(spec) {
            Some(_) => Ok(Led::Part(spec.to_string())),
            None => {
                let has = finds.parts().into_iter().filter(|p| !p.contains('?')).collect::<Vec<_>>().join(", ");
                Err(format!("\"{spec}\" is not something Demido's window has, so a change cannot import it. It has: {has}; and its own files (src/…)."))
            }
        };
    };
    // One of the window's own pictures, which the build gives as a part by its path.
    if finds.part(&base).is_some() {
        return Ok(Led::Part(base));
    }
    if base.ends_with(".css") {
        return if finds.has(&base) { Ok(Led::Style) } else { Err(format!("\"{spec}\" is not one of Demido's style sheets: a change adds its styles to src/styles/changes.css instead.")) };
    }
    for c in [base.clone(), format!("{base}.tsx"), format!("{base}.ts"), format!("{base}/index.tsx"), format!("{base}/index.ts")] {
        if finds.has(&c) {
            return Ok(Led::File(c));
        }
    }
    Err(format!("\"{spec}\" is not a file of the window (looked for {base}.tsx, {base}.ts and {base}/index.tsx)."))
}

/// A string as JavaScript has it, as Rust text (a lone half of a pair of UTF-16 units is replaced).
fn text_of(s: oxc::str::JSStr) -> String {
    s.as_str().map_or_else(|| s.display().to_string(), str::to_string)
}

/// The line an offset is on, counted from 1.
fn line_of(text: &str, at: usize) -> usize {
    text.as_bytes()[..at.min(text.len())].iter().filter(|b| **b == b'\n').count() + 1
}

fn said(path: &str, text: &str, d: &oxc::diagnostics::OxcDiagnostic) -> String {
    match d.labels.first() {
        Some(l) => format!("{path}, line {}: {}", line_of(text, l.offset() as usize), d.message),
        None => format!("{path}: {}", d.message),
    }
}

/// Where each element is written: the offsets at which its mark goes, and the line it is on.
struct Marker<'t> {
    text: &'t str,
    marks: Vec<(usize, usize)>,
}

impl<'a> Visit<'a> for Marker<'_> {
    fn visit_jsx_opening_element(&mut self, it: &JSXOpeningElement<'a>) {
        if let JSXElementName::Identifier(id) = &it.name
            && id.name.starts_with(|c: char| c.is_ascii_lowercase())
            && !UNMARKED.contains(&id.name.as_str())
            && !it.attributes.iter().any(|a| matches!(a, JSXAttributeItem::Attribute(a) if matches!(&a.name, JSXAttributeName::Identifier(n) if n.name == "data-d")))
        {
            self.marks.push((id.span.end as usize, line_of(self.text, it.span.start as usize)));
        }
        walk::walk_jsx_opening_element(self, it);
    }
}

/// What a file exports, read from its text: the names, `default`, and `*` when it passes on another file's.
pub fn exports(path: &str, text: &str) -> Option<Vec<String>> {
    let alloc = Allocator::default();
    let parsed = Parser::new(&alloc, text, SourceType::from_path(path).ok()?).parse();
    if !parsed.diagnostics.is_empty() {
        return None;
    }
    let m = &parsed.module_record;
    let mut out: Vec<String> = m
        .local_export_entries
        .iter()
        .chain(m.indirect_export_entries.iter())
        .filter_map(|e| match &e.export_name {
            oxc::syntax::module_record::ExportExportName::Name(n) => Some(n.name.to_string()),
            oxc::syntax::module_record::ExportExportName::Default(_) => Some("default".to_string()),
            _ => None,
        })
        .collect();
    if !m.star_export_entries.is_empty() {
        out.push("*".into());
    }
    Some(out)
}

/// The imports and the rest of the module that must change in the JavaScript: by offset, what goes there.
struct Rewrites<'f> {
    path: &'f str,
    finds: &'f dyn Finds,
    edits: Vec<(usize, usize, String)>,
    problems: Vec<String>,
    n: usize,
}

impl Rewrites<'_> {
    fn key(&mut self, spec: &str) -> Option<Led> {
        match lead(self.path, spec, self.finds) {
            Ok(led) => Some(led),
            Err(e) => {
                self.problems.push(e);
                None
            }
        }
    }

    /// Whether the names imported are there: in a part, only those the window imports from it; in a file, those it
    /// exports.
    fn check(&mut self, led: &Led, spec: &str, names: &[String]) {
        let (has, what) = match led {
            Led::Part(p) => (self.finds.part(p), format!("\"{spec}\" in Demido's window")),
            Led::File(f) => (self.finds.exports(f), f.clone()),
            Led::Style => return,
        };
        let Some(has) = has else { return };
        if has.iter().any(|h| h == "*") {
            return;
        }
        for name in names {
            if !has.contains(name) {
                let listed = if has.len() > 60 { format!("{}, and {} more", has[..60].join(", "), has.len() - 60) } else { has.join(", ") };
                self.problems.push(match led {
                    Led::Part(_) => format!("{what} has no \"{name}\": a change can use only what the window itself imports from it, which is {listed}."),
                    _ => format!("{what} does not export \"{name}\"; it exports {listed}."),
                });
            }
        }
    }

    fn import(&mut self, it: &ImportDeclaration) {
        let spec = &text_of(it.source.value);
        let (from, to) = (it.span.start as usize, it.span.end as usize);
        let Some(led) = self.key(spec) else { return };
        let key = match &led {
            Led::Style => {
                self.edits.push((from, to, String::new()));
                return;
            }
            Led::File(k) | Led::Part(k) => k.clone(),
        };
        let ns = format!("__d{}", self.n);
        self.n += 1;
        let mut out = format!("const {ns} = await __demido.need({});", serde_json::to_string(&key).unwrap_or_default());
        let mut named = Vec::new();
        let mut wanted = Vec::new();
        for s in it.specifiers.iter().flatten() {
            match s {
                ImportDeclarationSpecifier::ImportDefaultSpecifier(d) => {
                    wanted.push("default".to_string());
                    out.push_str(&format!(" const {} = {ns}.default;", d.local.name));
                }
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(n) => out.push_str(&format!(" const {} = {ns};", n.local.name)),
                ImportDeclarationSpecifier::ImportSpecifier(n) => {
                    let name = n.imported.name().to_string();
                    wanted.push(name.clone());
                    named.push(format!("{}: {}", serde_json::to_string(&name).unwrap_or_default(), n.local.name));
                }
            }
        }
        if !named.is_empty() {
            out.push_str(&format!(" const {{ {} }} = {ns};", named.join(", ")));
        }
        self.check(&led, spec, &wanted);
        self.edits.push((from, to, out));
    }

    fn export_from(&mut self, it: &ExportFromDeclaration) {
        let spec = &text_of(it.source.value);
        let Some(led) = self.key(spec) else { return };
        let (Led::File(key) | Led::Part(key)) = &led else {
            self.problems.push(format!("\"{spec}\" is a style sheet: there is nothing in it to pass on."));
            return;
        };
        let ns = format!("__d{}", self.n);
        self.n += 1;
        let mut out = format!("const {ns} = await __demido.need({});", serde_json::to_string(key).unwrap_or_default());
        let mut names = Vec::new();
        let mut wanted = Vec::new();
        for (i, s) in it.specifiers.iter().enumerate() {
            let local = match &s.local {
                ModuleExportName::IdentifierName(n) => n.name.to_string(),
                ModuleExportName::IdentifierReference(n) => n.name.to_string(),
                ModuleExportName::StringLiteral(n) => text_of(n.value),
            };
            let exported = s.exported.name().to_string();
            wanted.push(local.clone());
            out.push_str(&format!(" const {ns}_{i} = {ns}[{}];", serde_json::to_string(&local).unwrap_or_default()));
            names.push(format!("{ns}_{i} as {}", serde_json::to_string(&exported).unwrap_or_default().trim_matches('"')));
        }
        out.push_str(&format!(" export {{ {} }};", names.join(", ")));
        self.check(&led, spec, &wanted);
        self.edits.push((it.span.start as usize, it.span.end as usize, out));
    }
}

impl<'a> Visit<'a> for Rewrites<'_> {
    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        match &it.source {
            oxc::ast::ast::Expression::StringLiteral(s) => {
                if let Some(led) = self.key(&text_of(s.value)) {
                    let key = match led {
                        Led::File(k) | Led::Part(k) => k,
                        Led::Style => {
                            self.problems.push(format!("\"{}\" is a style sheet, already in the page.", text_of(s.value)));
                            return;
                        }
                    };
                    self.edits.push((it.span.start as usize, it.span.end as usize, format!("__demido.need({})", serde_json::to_string(&key).unwrap_or_default())));
                }
            }
            _ => self.problems.push(format!("{}: import() of an address worked out as it runs is not taken in a changed file; name the file.", self.path)),
        }
    }

    fn visit_import_meta(&mut self, _: &ImportMeta) {
        self.problems.push(format!("{}: import.meta is not there for a changed file (it is the build's).", self.path));
    }
}

/// Compiles one file of the window: its JavaScript, or what is wrong with it, each problem with its line.
pub fn compile(path: &str, text: &str, finds: &dyn Finds) -> Result<String, Vec<String>> {
    let kind = SourceType::from_path(path).map_err(|_| vec![format!("{path} is not a TypeScript file (.ts or .tsx).")])?;
    // 1. Read as written, and every element marked with its line, as the build marks Demido's own.
    let marked = {
        let alloc = Allocator::default();
        let parsed = Parser::new(&alloc, text, kind).parse();
        if !parsed.diagnostics.is_empty() {
            return Err(parsed.diagnostics.iter().take(8).map(|d| said(path, text, d)).collect());
        }
        let mut marker = Marker { text, marks: Vec::new() };
        if kind.is_jsx() {
            marker.visit_program(&parsed.program);
        }
        let mut out = text.to_string();
        marker.marks.sort_by_key(|a| std::cmp::Reverse(a.0));
        for (at, line) in marker.marks {
            out.insert_str(at, &format!(" data-d=\"{path}:{line}\""));
        }
        out
    };
    // 2. TypeScript and JSX into JavaScript. The marks add no line, so a line said here is the line written.
    let js = {
        let alloc = Allocator::default();
        let mut parsed = Parser::new(&alloc, &marked, kind).parse();
        let built = SemanticBuilder::new().with_check_syntax_error(true).build(&parsed.program);
        if !built.diagnostics.is_empty() {
            return Err(built.diagnostics.iter().take(8).map(|d| said(path, &marked, d)).collect());
        }
        let scoping = built.semantic.into_scoping();
        let options = TransformOptions::default();
        let done = Transformer::new(&alloc, std::path::Path::new(path), &options).build_with_scoping(scoping, &mut parsed.program);
        if !done.diagnostics.is_empty() {
            return Err(done.diagnostics.iter().take(8).map(|d| said(path, &marked, d)).collect());
        }
        Codegen::new().build(&parsed.program).code
    };
    // 3. Every import asked of the window as it runs.
    let alloc = Allocator::default();
    let parsed = Parser::new(&alloc, &js, SourceType::mjs()).parse();
    if !parsed.diagnostics.is_empty() {
        return Err(parsed.diagnostics.iter().take(4).map(|d| format!("{path}: compiled into what does not read back: {}", d.message)).collect());
    }
    let mut rw = Rewrites { path, finds, edits: Vec::new(), problems: Vec::new(), n: 0 };
    for statement in &parsed.program.body {
        match statement {
            Statement::ImportDeclaration(it) => rw.import(it),
            Statement::ExportFromDeclaration(it) => rw.export_from(it),
            Statement::ExportAllDeclaration(it) => rw.problems.push(format!("{path}: export * from \"{}\" is not taken in a changed file; export each name.", text_of(it.source.value))),
            _ => {}
        }
    }
    rw.visit_program(&parsed.program);
    if !rw.problems.is_empty() {
        rw.problems.dedup();
        return Err(rw.problems);
    }
    let mut out = js.clone();
    rw.edits.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (from, to, with) in rw.edits {
        out.replace_range(from..to, &with);
    }
    Ok(format!("const __demido = globalThis.__demido;\n{out}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Window;
    impl Finds for Window {
        fn has(&self, path: &str) -> bool {
            matches!(path, "src/ui/index.tsx" | "src/data/core.ts" | "src/features/files/manager.tsx" | "src/features/files/files.css" | "src/styles/app.css")
        }
        fn exports(&self, path: &str) -> Option<Vec<String>> {
            (path == "src/ui/index.tsx").then(|| vec!["Button".into(), "Tip".into()])
        }
        fn part(&self, name: &str) -> Option<Vec<String>> {
            match name {
                "react" => Some(vec!["useState".into(), "useMemo".into()]),
                "react/jsx-runtime" => Some(vec!["jsx".into(), "jsxs".into(), "Fragment".into()]),
                "lucide-react" => Some(vec!["Trash2".into(), "ArrowUp".into()]),
                _ => None,
            }
        }
        fn parts(&self) -> Vec<String> {
            vec!["react".into(), "lucide-react".into()]
        }
    }

    #[test]
    fn a_changed_file_is_compiled_marked_and_asks_the_window_for_what_it_imports() {
        let text = "import { useState } from 'react'\nimport type { FC } from 'react'\nimport { Button } from '@/ui'\nimport { Trash2 } from 'lucide-react'\nimport './files.css'\n\nexport function Files({ n }: { n: number }) {\n  const [all, setAll] = useState(false)\n  return (\n    <div className=\"files\">\n      <Button onClick={() => setAll(!all)}><Trash2 /> {n}</Button>\n    </div>\n  )\n}\n";
        let js = compile("src/features/files/manager.tsx", text, &Window).unwrap_or_else(|e| panic!("{e:?}"));
        assert!(js.starts_with("const __demido = globalThis.__demido;"), "{js}");
        assert!(js.contains("await __demido.need(\"react\")") && js.contains("\"useState\": useState"), "{js}");
        assert!(js.contains("await __demido.need(\"src/ui/index.tsx\")"), "{js}");
        assert!(js.contains("await __demido.need(\"react/jsx-runtime\")"), "the JSX comes through the window's React: {js}");
        assert!(js.contains("\"data-d\": \"src/features/files/manager.tsx:10\""), "the div is marked with its line: {js}");
        assert!(!js.contains("files.css") && !js.contains("FC"), "a style sheet already in the page and a type are gone: {js}");
        assert!(js.contains("export function Files"), "{js}");
    }

    #[test]
    fn what_a_changed_file_cannot_have_is_said_with_its_line() {
        let wrong = compile("src/a.tsx", "export function A() {\n  return <div>\n}\n", &Window).unwrap_err();
        assert!(wrong[0].starts_with("src/a.tsx, line "), "{wrong:?}");
        let none = compile(
            "src/a.tsx",
            "import { Sparkles } from 'lucide-react'\nimport x from 'left-pad'\nimport { Nope } from '@/ui'\nexport const A = () => <Sparkles title={x}><Nope /></Sparkles>\n",
            &Window,
        )
        .unwrap_err();
        assert!(none.iter().any(|p| p.contains("has no \"Sparkles\"") && p.contains("Trash2")), "{none:?}");
        assert!(none.iter().any(|p| p.contains("\"left-pad\" is not something")), "{none:?}");
        assert!(none.iter().any(|p| p.contains("does not export \"Nope\"")), "{none:?}");
        let meta = compile("src/a.ts", "export const m = import.meta.env\n", &Window).unwrap_err();
        assert!(meta[0].contains("import.meta"), "{meta:?}");
        let lazy = compile("src/a.ts", "export const load = () => import('./data/nope')\n", &Window);
        assert!(lazy.is_err(), "a file that is not there: {lazy:?}");
        let fine = compile("src/b.ts", "export const load = () => import('./data/core')\n", &Window).unwrap();
        assert!(fine.contains("__demido.need(\"src/data/core.ts\")"), "{fine}");
    }

    #[test]
    fn what_a_file_exports_is_read() {
        let e = exports("src/a.tsx", "export function A() {}\nexport const b = 1\nexport default function C() {}\nexport { x as y } from './x'\n").unwrap();
        assert_eq!(e, vec!["A", "b", "default", "y"]);
    }
}
