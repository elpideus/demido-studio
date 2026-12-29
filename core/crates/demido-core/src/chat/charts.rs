//! A chart asked for in a conversation (brief 4.5, DECISIONS L35, L36; research note 62).
//!
//! Told nothing, none of the four test models ever writes Mermaid: they draw with dashes, or describe the chart. Told
//! of it always, Granite draws when asked what a flowchart is. So it is said only with a request that asks for a chart
//! to be made, found by code, and by example: a few lines of the kind of chart it names, about something else. With
//! one line about Mermaid in every session, 62 of 112 charts could be drawn and 25 of 80 other questions got one
//! they had not asked for; with the example, 94 (100 once mended) and 4.
//!
//! The example goes after the person's words in what the model is given, the same in every later turn, so the
//! runtime does not read the conversation again (L4).

use std::sync::atomic::AtomicBool;

use serde_json::json;

use super::{Chat, Session};
use crate::charts;
use crate::sessions::find::fold;
use crate::tools::{self, Reach, Tool};

/// What a model of a program's (Claude Code, OpenCode) is told, which knows Mermaid and not that it is drawn here.
pub const TOLD_PROGRAMS: &str = " A chart or a diagram: write it in Mermaid, in a ```mermaid block. It is shown drawn.";

/// The kinds of chart a request may name, in words folded (no accents, no capitals), each with a few lines of it. The
/// last is for a chart with no kind named.
const KINDS: [(&[&str], &str); 10] = [
    (&["pie", "torta", "donut", "doughnut", "tarta", "pastel", "camembert", "kreisdiagramm", "tortendiagramm", "pizza chart"], "pie title Fruit sold\n    \"Apples\" : 40\n    \"Pears\" : 25"),
    (&["gantt"], "gantt\n    title Moving house\n    dateFormat YYYY-MM-DD\n    Pack the boxes : a, 2025-05-06, 2d\n    Load the van : b, after a, 1d"),
    (
        &["sequence diagram", "diagramma di sequenza", "sequence chart", "diagrama de secuencia", "diagramme de sequence", "sequenzdiagramm"],
        "sequenceDiagram\n    Ann->>Shop: Is it open?\n    Shop-->>Ann: Until six",
    ),
    (
        &["class diagram", "diagramma delle classi", "diagramma di classe", "uml", "diagrama de clases", "diagramme de classes", "klassendiagramm"],
        "classDiagram\n    class Car {\n        +String colour\n        +drive()\n    }\n    Driver \"1\" --> \"many\" Car : drives",
    ),
    (
        &["state diagram", "state machine", "state chart", "diagramma di stato", "diagramma degli stati", "macchina a stati", "diagrama de estados", "zustandsdiagramm"],
        "stateDiagram-v2\n    [*] --> Closed\n    Closed --> Open : push\n    Open --> [*]",
    ),
    (&["mind map", "mindmap", "mappa mentale", "mappa concettuale", "mapa mental", "mapa conceptual", "carte mentale"], "mindmap\n  root((Dogs))\n    Food\n      Dry\n      Wet\n    Walks"),
    (
        &["timeline", "time line", "linea del tempo", "cronologia", "linea de tiempo", "chronologie", "frise chronologique", "zeitstrahl", "zeitachse"],
        "timeline\n    title Steam\n    1712 : First engine\n    1804 : First locomotive",
    ),
    (
        &["er diagram", "erd", "entity relationship", "entita relazione", "schema er", "diagramma er", "entity relation"],
        "erDiagram\n    DRIVER ||--o{ CAR : owns\n    CAR {\n        string colour\n    }",
    ),
    (
        &[
            "bar chart",
            "bar graph",
            "line chart",
            "line graph",
            "histogram",
            "column chart",
            "grafico a barre",
            "grafico a linee",
            "istogramma",
            "diagramma a barre",
            "grafico de barras",
            "diagramme en barres",
            "graphique en barres",
            "balkendiagramm",
            "histogramme",
        ],
        "xychart-beta\n    title \"Rain\"\n    x-axis [\"May\", \"June\"]\n    y-axis \"mm\"\n    bar [30, 12]",
    ),
    (&[], "flowchart TD\n    A[\"Wake up\"] --> B{\"Is it Sunday?\"}\n    B -->|Yes| C[\"Sleep on\"]\n    B -->|No| D[\"Get up\"]"),
];

/// Words for a chart, besides the kinds' own: English, Italian, Spanish, French, German, Portuguese.
const CHARTS: &[&str] = &[
    "chart",
    "charts",
    "diagram",
    "diagrams",
    "flowchart",
    "flowcharts",
    "flow chart",
    "graph",
    "graphs",
    "mermaid",
    "diagramma",
    "diagrammi",
    "grafico",
    "grafici",
    "organigramma",
    "diagrama",
    "diagramas",
    "graficos",
    "diagramme",
    "diagrammes",
    "graphique",
    "graphiques",
    "organigramme",
    "diagramm",
    "diagramme",
    "flussdiagramm",
];
/// Words that ask for something to be made.
const MAKE: &[&str] = &[
    "draw",
    "make",
    "create",
    "show",
    "give",
    "build",
    "generate",
    "sketch",
    "design",
    "plot",
    "visualize",
    "visualise",
    "turn",
    "put",
    "render",
    "prepare",
    "produce",
    "disegna",
    "disegnami",
    "fammi",
    "fai",
    "fa",
    "mostra",
    "mostrami",
    "crea",
    "creami",
    "dammi",
    "genera",
    "prepara",
    "preparami",
    "traccia",
    "realizza",
    "dibuja",
    "haz",
    "hazme",
    "muestra",
    "muestrame",
    "dame",
    "dessine",
    "fais",
    "cree",
    "montre",
    "donne",
    "genere",
    "zeichne",
    "erstelle",
    "mach",
    "mache",
    "zeig",
    "zeige",
    "gib",
    "desenhe",
    "desenha",
    "faca",
    "faz",
    "crie",
    "mostre",
    "gere",
];
/// Words a question begins with that is about charts, not for one.
const ASKING: &[&str] = &[
    "what", "which", "why", "who", "when", "where", "is", "are", "does", "do", "did", "cos", "cosa", "che", "quale", "quali", "perche", "chi", "que", "cual", "quel", "quelle", "pourquoi", "was",
    "welche", "welches", "warum", "o",
];
const HOW: &[&str] = &["how", "come", "como", "comment", "wie"];

/// Words that say a chart is of something that must be found first, or put somewhere.
const FIND: &[&str] = &[
    "note",
    "notes",
    "file",
    "files",
    "folder",
    "document",
    "documents",
    "mail",
    "mails",
    "email",
    "emails",
    "inbox",
    "chat",
    "chats",
    "message",
    "messages",
    "web",
    "internet",
    "online",
    "search",
    "look up",
    "latest",
    "newest",
    "recent",
    "current",
    "currently",
    "today",
    "now",
    "yesterday",
    "week",
    "month",
    "year",
    "news",
    "price",
    "prices",
    "weather",
    "http",
    "https",
    "www",
    "save",
    "download",
    "cartella",
    "nota",
    "appunti",
    "documento",
    "documenti",
    "posta",
    "messaggi",
    "cerca",
    "ultimi",
    "ultime",
    "recenti",
    "attuale",
    "oggi",
    "ieri",
    "settimana",
    "mese",
    "anno",
    "notizie",
    "prezzo",
    "prezzi",
    "meteo",
    "salva",
    "notas",
    "archivo",
    "carpeta",
    "correo",
    "busca",
    "hoy",
    "semana",
    "fichier",
    "dossier",
    "courriel",
    "cherche",
    "aujourd",
    "semaine",
    "datei",
    "ordner",
    "notizen",
    "suche",
    "heute",
    "woche",
];

/// Words that show a thing or put it somewhere, rather than draw it.
const PUT: &[&str] = &["put", "show", "metti", "mostra", "mostrami", "muestra", "muestrame", "montre", "zeig", "zeige", "mostre"];
/// A place on the screen.
const ON_SCREEN: &[&str] = &[
    "left",
    "right",
    "side by side",
    "next to",
    "beside",
    "corner",
    "full screen",
    "fullscreen",
    "in front",
    "to the front",
    "maximized",
    "maximised",
    "window",
    "sinistra",
    "destra",
    "affiancati",
    "accanto",
    "izquierda",
    "derecha",
    "gauche",
    "droite",
    "links",
    "rechts",
    "esquerda",
    "direita",
    "finestra",
    "ventana",
    "fenetre",
    "fenster",
    "janela",
];
/// Words for one that is there already.
const THE: &[&str] = &["the", "my", "that", "this", "il", "lo", "la", "mio", "quel", "el", "mi", "le", "mon", "das", "mein", "o", "meu"];

/// "Put my mail on the left and the chart on the right" (DECISIONS I42) asks for the window with a chart that is there, not
/// for a chart to be drawn.
fn places_one(words: &[&str], chart: usize) -> bool {
    chart > 0
        && THE.contains(&words[chart - 1])
        && words[..chart].iter().find(|w| MAKE.contains(w) || PUT.contains(w)).is_some_and(|w| PUT.contains(w))
        && ON_SCREEN.iter().any(|p| at(words, p).is_some())
}

/// Whether `phrase` is in `words`, and where it begins.
fn at(words: &[&str], phrase: &str) -> Option<usize> {
    let phrase: Vec<&str> = phrase.split(' ').collect();
    words.windows(phrase.len()).position(|w| w == phrase)
}

/// The form of the chart a request asks to have made. `None`: it asks for none, or about one.
pub(super) fn form_asked(request: &str) -> Option<&'static str> {
    let folded = fold(request);
    let named = || KINDS.iter().flat_map(|(names, _)| names.iter()).chain(CHARTS.iter());
    folded.split_inclusive(['.', '?', '!', '\n']).find_map(|sentence| {
        let words: Vec<&str> = sentence.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        // The kind's own names say "pie" for a pie to eat too: a word for a chart must be there, or a name of two words.
        let chart = named()
            .filter(|n| {
                n.contains(' ')
                    || CHARTS.contains(n)
                    || matches!(
                        **n,
                        "gantt"
                            | "mindmap"
                            | "timeline"
                            | "histogram"
                            | "istogramma"
                            | "cronologia"
                            | "kreisdiagramm"
                            | "tortendiagramm"
                            | "sequenzdiagramm"
                            | "klassendiagramm"
                            | "zustandsdiagramm"
                            | "balkendiagramm"
                            | "histogramme"
                            | "zeitstrahl"
                    )
            })
            .filter_map(|n| at(&words, n))
            .min()?;
        if places_one(&words, chart) {
            return None;
        }
        let asks = words.first().is_some_and(|w| ASKING.contains(w));
        // "Pie chart of my spending: rent 900, food 400".
        let headed = chart <= 2 && !asks && !words[..chart].iter().any(|w| HOW.contains(w)) && sentence.contains(':');
        let made = words.iter().position(|w| MAKE.contains(w)).is_some_and(|verb| verb < chart && !asks && !words[..chart].iter().any(|w| HOW.contains(w)));
        (headed || made).then(|| form_of(&words))
    })
}

fn form_of(words: &[&str]) -> &'static str {
    KINDS.iter().find(|(names, _)| names.is_empty() || names.iter().any(|n| at(words, n).is_some())).map_or("", |(_, form)| form)
}

/// What is added to a request that asks for a chart, for the model.
fn with_form(request: &str) -> Option<String> {
    let form = form_asked(request)?;
    Some(format!(
        "{request}\n\n(Write the chart in Mermaid, in a ```mermaid block: it is shown drawn. This is the form, about something else:\n```mermaid\n{form}\n```\nUse only what was asked for, not these words.)"
    ))
}

impl Chat {
    /// A person's message as the model is given it: with the form of the chart it asks for, when it asks for one.
    pub(super) fn with_chart_form(&self, session: &Session, text: String, said: &str) -> String {
        if !self.settings.value::<bool>("tools.charts").unwrap_or(true) || crate::providers::split(&session.model).is_some_and(|(d, _)| d.program) {
            return text;
        }
        match with_form(said) {
            Some(with) => text.replacen(said, &with, 1),
            None => text,
        }
    }

    /// The tools offered with a request, less those that have no part in it when it asks for a chart: a chart is
    /// written, not done with a tool. Granite, asked for a pie of four numbers, reached for the calculator, and for a
    /// flowchart of making tea, for a schedule. With nothing to find first, none is offered; with something (the
    /// person's notes, the news), or in a session with a folder, those that read, and that write a file.
    pub(super) fn tools_for_chart(&self, session: &Session, request: &str, offered: Vec<&'static Tool>) -> Vec<&'static Tool> {
        if !self.settings.value::<bool>("tools.charts").unwrap_or(true) || form_asked(request).is_none() {
            return offered;
        }
        let folded = fold(request);
        let words: Vec<&str> = folded.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        let shown = offered.iter().any(|t| t.reach == Reach::Shown);
        if session.folder.is_none() && !shown && !FIND.iter().any(|w| at(&words, w).is_some()) {
            return Vec::new();
        }
        offered
            .into_iter()
            .filter(|t| {
                matches!(t.reach, Reach::Reads | Reach::Changes | Reach::Runs | Reach::Network | Reach::Mail | Reach::Chats | Reach::Shown) || t.name == tools::GIVE || t.name == tools::READ_OUTPUT
            })
            .collect()
    }

    /// The charts of an answer that cannot be drawn, even mended, written again by the model that wrote them: once,
    /// told what is wrong and the form. The answer with them in place, or `None` when all is well or nothing better
    /// came. Not a model at a provider: it would cost money, and it is rare there.
    pub(super) async fn charts_again(&self, session: &Session, answer: &str, stop: &AtomicBool) -> Option<String> {
        if crate::providers::split(&session.model).is_some_and(|(d, _)| d.id != crate::providers::own::OWN) || !answer.contains("```mermaid") {
            return None;
        }
        let look = charts::Look::default();
        let mut better: Option<String> = None;
        // From the last, so that the places of those before it stay.
        for (place, source) in charts::charts_in(answer).into_iter().rev().take(2) {
            let Err(why) = charts::draw(source, &look) else { continue };
            let folded = fold(source);
            let kind = match charts::kind_of(source) {
                "pie" => "pie",
                "gantt" => "gantt",
                "sequenceDiagram" => "sequence diagram",
                "classDiagram" => "class diagram",
                "stateDiagram" | "stateDiagram-v2" => "state diagram",
                "mindmap" => "mind map",
                "timeline" => "timeline",
                "xychart" | "xychart-beta" => "bar chart",
                _ if folded.starts_with("er") => "er diagram",
                _ if folded.contains("bar") && !folded.contains("--") => "bar chart",
                _ => "",
            };
            let form = form_of(&kind.split(' ').collect::<Vec<_>>());
            let shown: String = source.chars().take(2_000).collect();
            let question = format!(
                "This Mermaid chart is wrong. {why}\n\n```mermaid\n{}\n```\n\nThis is the form, about something else:\n```mermaid\n{form}\n```\n\nWrite the chart again in that form, with what the first one says. Reply only with the ```mermaid block.",
                shown.trim_end()
            );
            let Ok(reply) = self.quietly(session, vec![json!({ "role": "user", "content": question })], None, 900, stop).await else { return better };
            let found = charts::charts_in(&reply).into_iter().next().map(|(_, s)| s.to_string()).filter(|s| charts::draw(s, &look).is_ok());
            if let Some(again) = found {
                let text = better.as_deref().unwrap_or(answer);
                better = Some(format!("{}```mermaid\n{}\n```{}", &text[..place.start], again.trim_end(), &text[place.end..]));
            }
        }
        better
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chart_is_shown_its_form_only_when_one_is_asked_for() {
        for (request, begins) in [
            ("Draw a flowchart of how to make tea (with milk or without).", "flowchart"),
            ("Make a diagram of what happens when a user logs in", "flowchart"),
            ("Show me a sequence diagram of a customer ordering a pizza by phone.", "sequence"),
            ("Give me a pie chart of my spending: rent 900, food 400", "pie"),
            ("Pie chart of my spending: rent 900, food 400", "pie"),
            ("Draw a Gantt chart for repainting a room", "gantt"),
            ("I move in March. Can you make a timeline of it?", "timeline"),
            ("Make a mind map about learning Italian.", "mindmap"),
            ("Draw the class diagram of a library: Book, Author", "class"),
            ("Show the states of an order as a state diagram: placed, paid", "state"),
            ("Flowchart: if the engine does not start, what do I check first?", "flowchart"),
            ("Can you plot my running as a bar chart?", "xychart"),
            ("Visualize the tables of a blog as an ER diagram", "er"),
            ("Fammi un diagramma di flusso per decidere se prendere l'ombrello.", "flowchart"),
            ("Fai un grafico a torta: lavoro 8 ore, sonno 7", "pie"),
            ("Puoi disegnare? Mostrami una mappa mentale sui cani", "mindmap"),
            ("Haz un gráfico de barras de mis gastos", "xychart"),
            ("Dessine-moi un diagramme de classes", "class"),
            ("Zeichne ein Flussdiagramm für Tee", "flowchart"),
            ("Put my expenses in a pie chart: rent 900, food 400", "pie"),
            ("Draw the flowchart with the errors on the right", "flowchart"),
        ] {
            assert!(form_asked(request).is_some_and(|f| f.starts_with(begins)), "{request}: {:?}", form_asked(request));
        }
        for request in [
            "What is a flowchart used for?",
            "Which is better for showing shares of a whole, a pie chart or a bar chart?",
            "How do I add a chart to a slide in PowerPoint?",
            "How do I make a pie chart in Excel?",
            "Show me how to make a pie chart in Excel",
            "What is the difference between a graph and a tree in computer science?",
            "What does this graph show about inflation, in general?",
            "Cos'è un diagramma di Gantt?",
            "Come si fa un grafico a torta in Excel?",
            "Give me a recipe for an apple pie",
            "Show me how to tie a bowline knot.",
            "Hello! How are you today?",
            "Put my mail on the left and the chart on the right",
            "Show the chart and my mail side by side",
            "Metti la posta a sinistra e il grafico a destra",
        ] {
            assert_eq!(form_asked(request), None, "{request}");
        }
    }

    #[test]
    fn every_form_shown_can_itself_be_drawn() {
        for (_, form) in KINDS {
            let chart = charts::draw(form, &charts::Look::default()).unwrap();
            assert!(chart.mended.iter().all(|m| m == "its bars counted from zero"), "{form}: {:?}", chart.mended);
        }
    }
}
