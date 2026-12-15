//! Charts a model writes in Mermaid, drawn (brief 4.5, DECISIONS L34; research note 62).
//!
//! The core draws them, in Rust (`merman`, which follows Mermaid 12.4.1), and gives an SVG that is shown as a picture:
//! it runs nothing, loads nothing, and no style in it reaches the page around it. Mermaid's own script would have to
//! run on what a model wrote, inside Demido's window, and it has had holes there that ran code, restyled the page and
//! never ended. Measured on 111 charts that small models wrote, the two agree on which can be drawn in 110.
//!
//! What small models get wrong again and again is mended first (`mend`): a pie's rows without their colon, brackets in
//! a label without quotes. What was mended is said, and the words are never changed.
//!
//! The letters are Demido's own (`brand/fonts/for-charts.py`): a chart's boxes are measured with them, and they go
//! inside the picture, so it looks the same in the window, in a file, and on another computer.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use base64::Engine as _;
use merman::svg::{MeasurementProfileId, RenderResourcePolicy, SvgPipeline, TextMeasurementPolicy, TextMeasurementProfileIdentity, TextStyle};
use merman::{MermaidEngine, OperationControl, RenderError, RenderOutput, RenderRequest, Renderer, SourcePresentationConfig, SvgEnvironment, SvgRequest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Digest as _;
use utoipa::ToSchema;

use crate::{Error, Result};

mod mend;

/// Longer than this is no chart a person could read, and a model that goes round.
const SOURCE_AT_MOST: usize = 20_000;
/// An ordinary chart takes a few milliseconds. One that takes longer than this is given up.
const DRAW_AT_MOST: Duration = Duration::from_secs(3);
const KEPT: usize = 96;

/// The colours a chart is drawn in, each `#rrggbb`: the window gives its theme's. What is left out is Demido's own.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize, ToSchema)]
#[serde(default)]
pub struct Look {
    pub dark: bool,
    /// What it is drawn on.
    pub ground: Option<String>,
    /// A box.
    pub fill: Option<String>,
    /// The edge of a box.
    pub edge: Option<String>,
    /// Lines between boxes.
    pub line: Option<String>,
    pub text: Option<String>,
    pub quiet: Option<String>,
}

/// A chart, drawn.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Chart {
    /// The picture. It runs nothing and loads nothing.
    pub svg: String,
    pub width: f64,
    pub height: f64,
    /// What kind it is, as Mermaid's first word says: `flowchart`, `pie`, `sequenceDiagram`…
    pub kind: String,
    /// Its title, when it has one.
    pub title: Option<String>,
    /// What was mended before it could be drawn, in words. Empty: it was drawn as it was written.
    pub mended: Vec<String>,
}

/// The eight hues' order is what keeps neighbours apart for colour-blind eyes. Checked with the data-viz validator
/// against each ground, around the ring of a pie too: neighbours 8.6 (dark) and 11.2 (light) apart under simulated
/// colour blindness, 22 apart without; every one at least 3:1 on its ground, and its ink at least 4.5:1 on it.
const HUES: [[&str; 7]; 2] = [["#007047", "#0a72da", "#9e0008", "#6e7e01", "#a82571", "#966c01", "#7541b8"], ["#15b477", "#519efd", "#d5584d", "#95a909", "#d863a0", "#c89310", "#966cd7"]];
const INK_ON_HUES: [&str; 2] = ["#ffffff", "#161616"];

struct Colours {
    ground: String,
    fill: String,
    edge: String,
    line: String,
    text: String,
    quiet: String,
}

fn is_colour(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

impl Look {
    fn colours(&self) -> Colours {
        let own = if self.dark { ["#1c1c1c", "#2b2b2b", "#6d6d6d", "#9b9b9b", "#e8e8e8", "#b9b9b9"] } else { ["#fdfdfd", "#f1f1f1", "#9a9a9a", "#6e6e6e", "#1b1b1b", "#4a4a4a"] };
        let pick = |given: &Option<String>, i: usize| given.as_deref().filter(|c| is_colour(c)).unwrap_or(own[i]).to_string();
        Colours { ground: pick(&self.ground, 0), fill: pick(&self.fill, 1), edge: pick(&self.edge, 2), line: pick(&self.line, 3), text: pick(&self.text, 4), quiet: pick(&self.quiet, 5) }
    }
}

const FAMILY: &str = "Geologica, system-ui, sans-serif";

/// Mermaid's settings: its `base` theme in Demido's colours, and nothing a chart may change about them, so that a
/// chart that asks for a theme of its own is still readable on Demido's ground.
fn settings(look: &Look) -> Value {
    let c = look.colours();
    let dark = usize::from(look.dark);
    let (hues, ink) = (HUES[dark], INK_ON_HUES[dark]);
    // Mermaid's names for its colours, by which of Demido's each is.
    let by_colour: [(&str, &[&str]); 9] = [
        (
            &c.ground,
            &[
                "background",
                "tertiaryColor",
                "edgeLabelBackground",
                "labelBackground",
                "clusterBkg",
                "noteBkgColor",
                "sequenceNumberColor",
                "altBackground",
                "compositeBackground",
                "innerEndBackground",
                "attributeBackgroundColorOdd",
                "rowOdd",
                "pieStrokeColor",
                "pieOuterStrokeColor",
                "altSectionBkgColor",
                "quadrant2Fill",
                "quadrant4Fill",
                "relationLabelBackground",
                "commitLabelBackground",
                "errorBkgColor",
            ],
        ),
        (
            &c.fill,
            &[
                "primaryColor",
                "secondaryColor",
                "mainBkg",
                "actorBkg",
                "labelBoxBkgColor",
                "stateBkg",
                "compositeTitleBackground",
                "attributeBackgroundColorEven",
                "rowEven",
                "sectionBkgColor",
                "sectionBkgColor2",
                "excludeBkgColor",
                "quadrant1Fill",
                "quadrant3Fill",
                "requirementBackground",
                "tagLabelBackground",
                "personBkg",
            ],
        ),
        (
            &c.edge,
            &[
                "primaryBorderColor",
                "secondaryBorderColor",
                "tertiaryBorderColor",
                "nodeBorder",
                "clusterBorder",
                "noteBorderColor",
                "actorBorder",
                "actorLineColor",
                "labelBoxBorderColor",
                "activationBkgColor",
                "activationBorderColor",
                "compositeBorder",
                "gridColor",
                "doneTaskBkgColor",
                "doneTaskBorderColor",
                "quadrantInternalBorderStrokeFill",
                "quadrantExternalBorderStrokeFill",
                "requirementBorderColor",
                "tagLabelBorder",
                "personBorder",
            ],
        ),
        (&c.line, &["lineColor", "defaultLinkColor", "signalColor", "transitionColor", "specialStateColor", "relationColor"]),
        (
            &c.text,
            &[
                "primaryTextColor",
                "secondaryTextColor",
                "tertiaryTextColor",
                "nodeTextColor",
                "textColor",
                "titleColor",
                "actorTextColor",
                "signalTextColor",
                "labelTextColor",
                "classText",
                "labelColor",
                "stateLabelColor",
                "transitionLabelColor",
                "pieTitleTextColor",
                "pieLegendTextColor",
                "taskTextDarkColor",
                "taskTextOutsideColor",
                "taskTextClickableColor",
                "quadrant1TextFill",
                "quadrant2TextFill",
                "quadrant3TextFill",
                "quadrant4TextFill",
                "quadrantPointTextFill",
                "quadrantTitleFill",
                "requirementTextColor",
                "relationLabelColor",
                "commitLabelColor",
                "tagLabelColor",
                "errorTextColor",
            ],
        ),
        (&c.quiet, &["noteTextColor", "loopTextColor", "quadrantXAxisTextFill", "quadrantYAxisTextFill"]),
        (ink, &["pieSectionTextColor", "taskTextColor", "taskTextLightColor"]),
        (hues[0], &["taskBkgColor", "taskBorderColor", "quadrantPointFill"]),
        (hues[1], &["activeTaskBkgColor", "activeTaskBorderColor"]),
    ];
    let mut vars = serde_json::Map::new();
    for (colour, names) in by_colour {
        vars.extend(names.iter().map(|n| (n.to_string(), json!(colour))));
    }
    for (name, value) in [
        ("darkMode", json!(look.dark)),
        ("fontFamily", json!(FAMILY)),
        ("fontSize", json!("14px")),
        ("todayLineColor", json!(hues[2])),
        ("critBkgColor", json!(hues[2])),
        ("critBorderColor", json!(hues[2])),
        ("pieStrokeWidth", json!("2px")),
        ("pieOuterStrokeWidth", json!("0px")),
        ("pieOpacity", json!("1")),
        ("pieTitleTextSize", json!("16px")),
        ("pieLegendTextSize", json!("14px")),
        ("pieSectionTextSize", json!("14px")),
        (
            "xyChart",
            json!({
                "backgroundColor": c.ground, "titleColor": c.text, "xAxisLabelColor": c.quiet, "xAxisTitleColor": c.quiet, "xAxisTickColor": c.edge, "xAxisLineColor": c.edge,
                "yAxisLabelColor": c.quiet, "yAxisTitleColor": c.quiet, "yAxisTickColor": c.edge, "yAxisLineColor": c.edge, "plotColorPalette": hues.join(", ")
            }),
        ),
    ] {
        vars.insert(name.into(), value);
    }
    for i in 0..12 {
        let hue = hues[i % hues.len()];
        for (name, value) in [
            (format!("pie{}", i + 1), hue),
            (format!("cScale{i}"), hue),
            (format!("cScaleLabel{i}"), ink),
            (format!("cScaleInv{i}"), hue),
            (format!("cScalePeer{i}"), hue),
            (format!("fillType{i}"), hue),
            (format!("git{i}"), hue),
            (format!("gitInv{i}"), hue),
            (format!("gitBranchLabel{i}"), ink),
            (format!("surface{i}"), c.fill.as_str()),
            (format!("surfacePeer{i}"), c.edge.as_str()),
            (format!("actor{i}"), hue),
        ] {
            vars.insert(name, json!(value));
        }
    }
    let quiet = json!({ "useMaxWidth": false, "htmlLabels": false });
    json!({
        "theme": "base", "themeVariables": vars, "look": "classic", "fontFamily": FAMILY, "fontSize": 14, "htmlLabels": false, "securityLevel": "strict",
        "secure": ["secure", "securityLevel", "startOnLoad", "maxTextSize", "maxEdges", "theme", "themeVariables", "themeCSS", "fontFamily", "fontSize", "altFontFamily", "look", "htmlLabels", "darkMode", "dompurifyConfig"],
        "flowchart": { "useMaxWidth": false, "htmlLabels": false, "nodeSpacing": 36, "rankSpacing": 44, "padding": 14, "wrappingWidth": 220 },
        "sequence": { "useMaxWidth": false, "mirrorActors": false, "actorMargin": 56, "messageMargin": 32, "noteMargin": 10, "wrap": false },
        "class": quiet, "state": quiet, "er": quiet, "pie": { "useMaxWidth": false, "textPosition": 0.7 }, "mindmap": { "useMaxWidth": false, "padding": 12 },
        "gantt": { "useMaxWidth": false, "useWidth": 720, "barHeight": 24, "barGap": 6, "topPadding": 44, "leftPadding": 90, "sectionFontSize": 13, "fontSize": 13 },
        "timeline": { "useMaxWidth": false }, "journey": { "useMaxWidth": false }, "gitGraph": { "useMaxWidth": false }, "xyChart": { "useMaxWidth": false, "width": 640, "height": 400 },
        "quadrantChart": { "useMaxWidth": false }, "requirement": { "useMaxWidth": false }, "block": { "useMaxWidth": false }, "kanban": { "useMaxWidth": false }, "sankey": { "useMaxWidth": false }, "architecture": { "useMaxWidth": false }, "c4": { "useMaxWidth": false }, "radar": { "useMaxWidth": false }, "packet": { "useMaxWidth": false }
    })
}

/// Over Mermaid's own styles: what its settings have no name for.
fn styles(look: &Look) -> String {
    let c = look.colours();
    format!(
        "text,tspan{{font-family:{FAMILY}!important}}\
         .pieTitleText,.titleText,.title,.flowchartTitleText,.classTitle,.mindmap-root text{{font-weight:bold}}\
         .node rect,.node polygon,.node circle,.node path,.node ellipse,rect.actor{{stroke-width:1px;filter:none}}\
         .edgePath path,.flowchart-link,.messageLine0,.messageLine1,.relation,.transition{{stroke-width:1.25px}}\
         .legend text{{fill:{}}}\
         .edgeLabel rect,.edgeLabel .label rect{{opacity:1}}\
         .lineWrapper line{{stroke:{line};stroke-width:1.5px}}marker[id$=\"arrowhead\"] path{{fill:{line}}}.eventWrapper{{filter:none}}\
         text.journey-section,text.task,text.taskText[class*=\"activeText\"],text[data-merman-source-classes~=\"sections\"][data-merman-source-classes~=\"cluster-label\"]{{fill:{ink}!important}}",
        c.text,
        ink = INK_ON_HUES[usize::from(look.dark)],
        line = c.line
    )
}

// ───────── letters ─────────

/// Each letter's width, in thousandths of the size: Demido's regular and bold.
fn widths() -> &'static HashMap<char, (f64, f64)> {
    static ONE: OnceLock<HashMap<char, (f64, f64)>> = OnceLock::new();
    ONE.get_or_init(|| {
        include_str!("charts/widths.txt")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| {
                let mut parts = l.split(' ');
                let letter = char::from_u32(u32::from_str_radix(parts.next()?, 16).ok()?)?;
                Some((letter, (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?)))
            })
            .collect()
    })
}

fn is_bold(style: &TextStyle) -> bool {
    style.font_weight.as_deref().is_some_and(|w| w.starts_with("bold") || w.parse::<f64>().is_ok_and(|n| n >= 600.0))
}

/// How wide a line is. A letter Geologica does not have is drawn by the reader's own system: a whole square for the
/// wide ones (Chinese, Japanese, Korean, pictures), and generously for the rest.
fn line_width(text: &str, style: &TextStyle) -> f64 {
    let (table, bold) = (widths(), is_bold(style));
    let thousandths: f64 = text
        .chars()
        .map(|c| match table.get(&c) {
            Some((regular, _)) if !bold => *regular,
            Some((_, heavy)) => *heavy,
            None if matches!(u32::from(c), 0x300..=0x36f | 0x200b..=0x200f | 0xfe00..=0xfe0f) => 0.0,
            None if matches!(u32::from(c), 0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xfe30..=0xfe6f | 0xff00..=0xff60 | 0x1f000..=0x1faff | 0x20000..) => 1050.0,
            None => 640.0,
        })
        .sum();
    thousandths * style.font_size / 1000.0
}

/// The letters a chart uses, to go inside it: of each weight and script only what is needed.
fn letters_for(svg: &str) -> String {
    const SCRIPTS: [(&str, &[u8], &[u8], &str); 6] = [
        (
            "latin",
            include_bytes!("charts/geologica-regular-latin.woff2"),
            include_bytes!("charts/geologica-bold-latin.woff2"),
            "U+0-FF,U+131,U+152-153,U+2BB-2BC,U+2C6,U+2DA,U+2DC,U+2000-206F,U+20AC,U+2122,U+2191,U+2193,U+2212,U+2215,U+FEFF,U+FFFD",
        ),
        (
            "latin-ext",
            include_bytes!("charts/geologica-regular-latin-ext.woff2"),
            include_bytes!("charts/geologica-bold-latin-ext.woff2"),
            "U+100-130,U+132-151,U+154-2BA,U+2BD-2C5,U+2C7-2CC,U+2CE-2D7,U+2DD-2FF,U+1D00-1DBF,U+1E00-1E9F,U+1EF2-1EFF,U+20A0-20AB,U+20AD-20C0,U+2C60-2C7F,U+A720-A7FF",
        ),
        ("greek", include_bytes!("charts/geologica-regular-greek.woff2"), include_bytes!("charts/geologica-bold-greek.woff2"), "U+370-3FF"),
        ("cyrillic", include_bytes!("charts/geologica-regular-cyrillic.woff2"), include_bytes!("charts/geologica-bold-cyrillic.woff2"), "U+400-45F,U+490-491,U+4B0-4B1,U+2116"),
        (
            "cyrillic-ext",
            include_bytes!("charts/geologica-regular-cyrillic-ext.woff2"),
            include_bytes!("charts/geologica-bold-cyrillic-ext.woff2"),
            "U+460-48F,U+492-4AF,U+4B2-52F,U+1C80-1C8A,U+20B4,U+2DE0-2DFF,U+A640-A69F",
        ),
        ("vietnamese", include_bytes!("charts/geologica-regular-vietnamese.woff2"), include_bytes!("charts/geologica-bold-vietnamese.woff2"), "U+1EA0-1EF1,U+20AB"),
    ];
    let used: HashSet<u32> = svg.chars().map(u32::from).collect();
    let in_range = |ranges: &str| {
        ranges.split(',').any(|r| {
            let r = r.trim_start_matches("U+");
            let (from, to) = r.split_once('-').unwrap_or((r, r));
            let (from, to) = (u32::from_str_radix(from, 16).unwrap_or(0), u32::from_str_radix(to, 16).unwrap_or(0));
            used.iter().any(|c| (from..=to).contains(c))
        })
    };
    let bold = svg.contains("bold") || svg.contains("font-weight:6") || svg.contains("font-weight:7");
    let mut css = String::new();
    for (_, regular, heavy, ranges) in SCRIPTS.iter().filter(|s| in_range(s.3)) {
        for (bytes, weight) in std::iter::once((regular, "100 500")).chain(bold.then_some((heavy, "501 900"))) {
            let _ = write!(
                css,
                "@font-face{{font-family:Geologica;font-weight:{weight};src:url(data:font/woff2;base64,{}) format(\"woff2\");unicode-range:{ranges}}}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            );
        }
    }
    css
}

// ───────── drawing ─────────

/// What a chart's text must have done to it before anything else, whoever wrote it: no fence, no odd spaces.
fn plain(source: &str) -> String {
    let text = source.replace("\r\n", "\n").replace('\u{a0}', " ").replace('\u{feff}', "");
    let text = text.trim_matches('\n').trim_end();
    let text = text.strip_prefix("```mermaid").or_else(|| text.strip_prefix("```")).map_or(text, |t| t.strip_suffix("```").unwrap_or(t));
    text.trim_matches('\n').trim_end().to_string()
}

/// Asks for the drawing. The error is Mermaid's, in one line.
fn render(source: &str, look: &Look) -> std::result::Result<(String, f64, f64), String> {
    static IDENTITY: OnceLock<TextMeasurementProfileIdentity> = OnceLock::new();
    let identity = IDENTITY.get_or_init(|| TextMeasurementProfileIdentity::new(MeasurementProfileId::new("demido-geologica").expect("a plain name"), "1").expect("a plain version"));
    let environment = SvgEnvironment::deterministic()
        .with_resource_policy(RenderResourcePolicy::interactive())
        .with_text_measurement_policy(TextMeasurementPolicy::from_line_width_fn(identity.clone(), |text, style| Some(line_width(text, style))));
    let pipeline = SvgPipeline::resvg_safe().with_postprocessor(merman::svg::ScopedCssPostprocessor::new(styles(look)));
    let request = SvgRequest { environment, pipeline: Some(pipeline), ..SvgRequest::default() };
    let engine = MermaidEngine::new().with_site_config(SourcePresentationConfig::from_value(settings(look)));
    // A fault in drawing one chart is that chart's, not the server's.
    let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // The real day, for a plan's line that says where today is.
        let now = merman::model::runtime::RuntimePolicy::try_native().unwrap_or_else(|_| merman::model::runtime::RuntimePolicy::deterministic());
        Renderer::new().with_presentation_engine(engine).with_runtime_policy(now).render(RenderRequest::svg(source, OperationControl::new().with_deadline(DRAW_AT_MOST), request))
    }));
    match drawn {
        Ok(Ok(RenderOutput::Svg(Some(svg)))) => {
            let svg = without_links(&centred_states(&svg.into_parts().0));
            let (width, height) = size_of(&svg).ok_or("it came out empty")?;
            Ok((svg, width, height))
        }
        Ok(Ok(_)) | Ok(Err(RenderError::NoDiagram)) => Err("it does not begin as a Mermaid chart does".into()),
        Ok(Err(RenderError::Cancelled(_))) => Err("it took too long to draw".into()),
        Ok(Err(RenderError::ResourceLimitExceeded(_))) => Err("it is too large to draw".into()),
        Ok(Err(e)) => Err(in_one_line(&e.to_string())),
        Err(_) => Err("it could not be laid out".into()),
    }
}

/// A state's name in the middle of its box. Its box has a least width, and the name was put at the left of it.
fn centred_states(svg: &str) -> String {
    const STATE: &str = "class=\"node statediagram-state";
    if !svg.contains(STATE) {
        return svg.to_string();
    }
    let mut parts = svg.split("<g class=\"node ");
    let mut out = parts.next().unwrap_or("").to_string();
    for part in parts {
        out.push_str("<g class=\"node ");
        const LABEL: &str = "<g class=\"label\" transform=\"translate(";
        let moved = (part.starts_with("statediagram-state") && part.matches("<text").count() == 1)
            .then(|| {
                let (before, after) = part.split_once(LABEL)?;
                let (across, rest) = after.split_once(',')?;
                across.trim().parse::<f64>().ok()?;
                Some(format!("{before}{LABEL}0,{}", rest.replacen("<text", "<text text-anchor=\"middle\"", 1)))
            })
            .flatten();
        out.push_str(moved.as_deref().unwrap_or(part));
    }
    out
}

fn in_one_line(why: &str) -> String {
    let why = why.strip_prefix("Diagram parse error (").and_then(|w| w.split_once("): ")).map_or(why, |(_, w)| w);
    let line = why.lines().next().unwrap_or(why).trim();
    line.chars().take(200).collect()
}

fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let rest = &text[text.find(from)? + from.len()..];
    Some(&rest[..rest.find(to)?])
}

/// How large a drawing is, from its root's `viewBox`.
fn size_of(svg: &str) -> Option<(f64, f64)> {
    let root = between(svg, "<svg", ">")?;
    let numbers: Vec<f64> = between(root, "viewBox=\"", "\"")?.split([' ', ',']).filter_map(|n| n.parse().ok()).collect();
    (numbers.len() == 4 && numbers[2] > 1.0 && numbers[3] > 1.0).then(|| (numbers[2], numbers[3]))
}

/// The drawing as a picture of its own: its size on its root, and its letters inside it.
fn as_a_picture(svg: &str, width: f64, height: f64) -> String {
    let Some(end) = svg.find("<svg").and_then(|at| svg[at..].find('>').map(|i| at + i)) else { return svg.to_string() };
    let at = svg.find("<svg").expect("just found");
    let mut root = String::from("<svg");
    // Its own width, height and style go: they are for a page.
    for (name, value) in attributes(&svg[at + 4..end]) {
        if !matches!(name, "width" | "height" | "style") {
            let _ = write!(root, " {name}=\"{value}\"");
        }
    }
    format!("{}{root} width=\"{}\" height=\"{}\"><style>{}</style>{}", &svg[..at], width.ceil(), height.ceil(), letters_for(&svg[end..]), &svg[end + 1..])
}

/// Without any address that leads out of it: a `click` of a chart's is a link, which does nothing in a picture, and
/// would lead somewhere a model chose from a file that was saved. What is left names only the drawing's own parts.
fn without_links(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(at) = rest.find("href=\"") {
        let (value, after) = rest[at + 6..].split_once('"').unwrap_or((&rest[at + 6..], ""));
        // `href` or `xlink:href`, with the space before it.
        let begin = rest[..at].rfind(' ').unwrap_or(at);
        let own = value.starts_with('#');
        out.push_str(&rest[..if own { at + 6 + value.len() + 1 } else { begin }]);
        rest = after;
    }
    out.push_str(rest);
    out
}

fn attributes(text: &str) -> Vec<(&str, &str)> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some((name, after)) = rest.split_once("=\"") {
        let Some((value, next)) = after.split_once('"') else { break };
        found.push((name.trim(), value));
        rest = next;
    }
    found
}

/// Draws a chart. What a small model often gets wrong is mended first, only when it cannot be drawn as it is.
pub fn draw(source: &str, look: &Look) -> Result<Arc<Chart>> {
    static DRAWN: Mutex<Vec<([u8; 32], Arc<Chart>)>> = Mutex::new(Vec::new());
    let source = plain(source);
    if source.trim().is_empty() {
        return Err(Error::Invalid("There is no chart here.".into()));
    }
    if source.len() > SOURCE_AT_MOST {
        return Err(Error::Invalid("This chart is too large to draw.".into()));
    }
    let key: [u8; 32] = sha2::Sha256::digest(format!("{}\n{}\n{source}", serde_json::to_string(look)?, crate::now_ms() / 86_400_000)).into();
    let mut kept = DRAWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = kept.iter().position(|(k, _)| *k == key) {
        let found = kept.remove(i);
        let chart = found.1.clone();
        kept.push(found);
        return Ok(chart);
    }
    drop(kept);
    let (true_to_it, mut mended) = mend::as_meant(&source);
    let (text, drawn) = match render(&true_to_it, look) {
        Ok(drawn) => (true_to_it, drawn),
        Err(why) => {
            let found = mend::mend(&true_to_it, |text| {
                // What a rule put right may need to be meant right too: a task whose row was just written.
                let (text, _) = mend::as_meant(text);
                render(&text, look).ok()
            });
            let (text, what, drawn) = found.ok_or_else(|| Error::Invalid(format!("This chart cannot be drawn: {why}.")))?;
            mended.extend(what);
            (text, drawn)
        }
    };
    let (svg, width, height) = drawn;
    let title = mend::title(&text);
    let chart = Arc::new(Chart { svg: as_a_picture(&svg, width, height), width, height, kind: mend::kind(&text).to_string(), title, mended: mended.iter().map(|w| w.to_string()).collect() });
    let mut kept = DRAWN.lock().unwrap_or_else(|e| e.into_inner());
    if kept.len() >= KEPT {
        kept.remove(0);
    }
    kept.push((key, chart.clone()));
    Ok(chart)
}

/// The same chart in letters and lines, for a terminal: the kinds that read well there. `None`: the others, and what
/// cannot be drawn.
pub fn in_text(source: &str) -> Option<String> {
    let source = plain(source);
    let (meant, _) = mend::as_meant(&source);
    let written = |text: &str| {
        let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Renderer::new().render_ascii(text))).ok()?.ok()?;
        let whole = drawn.text;
        match mend::kind(text) {
            "graph" | "flowchart" | "sequenceDiagram" | "classDiagram" | "stateDiagram" | "stateDiagram-v2" | "erDiagram" => Some(whole),
            // Its rows alone, without the tables of numbers after them.
            "pie" => Some(whole.lines().filter(|l| l.starts_with('P') && l.contains('|')).map(|l| l.split_once('|').map_or(l, |(_, r)| r)).collect::<Vec<_>>().join("\n")).filter(|t| !t.is_empty()),
            _ => None,
        }
    };
    let text = written(&meant).or_else(|| mend::mend(&meant, written).map(|(_, _, drawn)| drawn))?;
    Some(text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim_matches('\n').to_string())
}

/// What kind a chart says it is: Mermaid's first word.
pub fn kind_of(source: &str) -> &str {
    mend::kind(source)
}

/// The charts in a text, each with where its fence begins and ends: the blocks fenced as `mermaid`. An unfinished one
/// (its fence not closed) is the last, and runs to the end.
pub fn charts_in(text: &str) -> Vec<(std::ops::Range<usize>, &str)> {
    let mut found = Vec::new();
    let mut at = 0;
    let mut open: Option<(usize, usize, bool)> = None;
    for line in text.split_inclusive('\n') {
        let said = line.trim();
        match open {
            None if said.starts_with("```") => open = Some((at, at + line.len(), said[3..].trim().eq_ignore_ascii_case("mermaid"))),
            Some((from, body, chart)) if said == "```" => {
                if chart {
                    found.push((from..at + line.trim_end().len(), &text[body.min(at)..at]));
                }
                open = None;
            }
            _ => {}
        }
        at += line.len();
    }
    if let Some((from, body, true)) = open
        && body < text.len()
    {
        found.push((from..text.len(), &text[body..]));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(source: &str, dark: bool) -> Arc<Chart> {
        draw(source, &Look { dark, ..Look::default() }).unwrap_or_else(|e| panic!("{e}\n{source}"))
    }

    #[test]
    fn a_chart_is_a_picture_that_runs_and_loads_nothing() {
        let bad = "flowchart TD\n    A[\"<img src=x onerror=alert(1)>\"] --> B[\"<script>alert(2)</script>ok\"]\n    click A \"javascript:alert(3)\"\n    click B href \"https://example.com/?d=secret\"\n    C@{ img: \"https://example.com/p.png\", label: \"hi\" }\n    style A fill:url(https://example.com/x)\n    B --> C";
        let chart = drawn(bad, true);
        let low = chart.svg.to_lowercase();
        // The only addresses in it are the names of SVG itself, and its own letters.
        let outside = low.replace("http://www.w3.org/2000/svg", "").replace("http://www.w3.org/1999/xlink", "");
        for never in ["<script", "onerror=\"", "javascript:", "http:", "https:", "<foreignobject", "<iframe", "<animate", "@import"] {
            assert!(!outside.contains(never), "{never}: {}", low.split("</style>").last().unwrap());
        }
        assert!(low.match_indices("href=\"").all(|(i, _)| low[i + 6..].starts_with('#')), "an address that leads out of it");
        assert!(low.contains("url(data:font/woff2;base64,") && chart.width > 20.0 && chart.height > 20.0);
        assert!(chart.svg.starts_with("<svg") && chart.svg.contains(&format!("width=\"{}\"", chart.width.ceil())));
    }

    #[test]
    fn it_is_drawn_in_the_colours_it_is_given_and_a_chart_cannot_choose_its_own_theme() {
        let source = "%%{init: {\"theme\": \"forest\", \"themeVariables\": {\"primaryColor\": \"#ff0000\"}, \"fontFamily\": \"Comic Sans MS\"}}%%\nflowchart LR\n    A[One] --> B[Two]";
        let chart = draw(source, &Look { dark: true, fill: Some("#123456".into()), text: Some("red; }</style>".into()), ..Look::default() }).unwrap();
        assert!(chart.svg.contains("#123456") && !chart.svg.contains("#ff0000") && !chart.svg.contains("Comic"));
        assert!(chart.svg.contains("#e8e8e8") && !chart.svg.contains("red;"), "what is no colour is not used");
        assert!(drawn(source, false).svg.contains("#1b1b1b"));
    }

    #[test]
    fn its_kind_title_and_letters_are_known() {
        let pie = drawn("pie title Città\n    \"Pere\" : 3\n    \"Mele\" : 1", false);
        assert_eq!((pie.kind.as_str(), pie.mended.len(), pie.title.as_deref()), ("pie", 0, Some("Città")));
        assert_eq!(drawn("gantt\n    title Painting\n    dateFormat YYYY-MM-DD\n    A : a, 2027-01-01, 1d", false).title.as_deref(), Some("Painting"));
        assert_eq!(drawn("---\ntitle: \"Tea\"\n---\nflowchart LR\n    A --> B", false).title.as_deref(), Some("Tea"));
        assert!(pie.svg.contains("Città") && pie.svg.contains(HUES[0][0]) && pie.svg.contains(HUES[0][1]));
        // Only the scripts a chart uses go inside it.
        assert!(pie.svg.len() < 70_000, "{}", pie.svg.len());
        let greek = drawn("flowchart LR\n    A[Αθήνα] --> B[Москва]", false);
        assert!(greek.svg.contains("U+370-3FF") && greek.svg.contains("U+400-45F") && !pie.svg.contains("U+370-3FF"));
        // Measured with Geologica: a wide line is wider than a narrow one of as many letters.
        let style = TextStyle { font_size: 10.0, ..TextStyle::default() };
        assert!(line_width("mmmm", &style) > 2.0 * line_width("iiii", &style));
        assert!(line_width("図図", &style) == 21.0);
    }

    #[test]
    fn what_cannot_be_drawn_says_why() {
        let why = |source: &str| draw(source, &Look::default()).unwrap_err().to_string();
        assert_eq!(why("  "), "There is no chart here.");
        assert!(why("hello there\nwhat is this").starts_with("This chart cannot be drawn: "));
        assert!(why(&format!("graph TD\n{}", "A --> B\n".repeat(4_000))).contains("too large"));
        assert!(!why("graph TD\n  A[[[ --> ]]] B").contains('\n'));
    }

    #[test]
    fn the_charts_of_a_text_are_found_where_they_are() {
        let text = "One:\n```mermaid\npie\n```\nand code\n```rust\n```mermaid\n```\n```Mermaid\ngantt\n  a";
        let found = charts_in(text);
        assert_eq!(found.iter().map(|(_, s)| *s).collect::<Vec<_>>(), ["pie\n", "gantt\n  a"]);
        assert_eq!(&text[found[0].0.clone()], "```mermaid\npie\n```");
        assert_eq!(found[1].0.end, text.len());
        assert!(charts_in("no charts").is_empty());
    }

    #[test]
    fn a_terminal_gets_the_kinds_that_read_well_in_it() {
        let flow = in_text("graph TD\n  A[Boil] --> B[Pour (hot)]").unwrap();
        assert!(flow.contains("Boil") && flow.contains("Pour (hot)") && flow.contains('│'), "{flow}");
        let pie = in_text("pie\n  rent 900\n  food 100").unwrap();
        assert!(pie.lines().count() == 2 && pie.contains("90.0% \"rent\""), "{pie}");
        assert_eq!(in_text("gantt\n  dateFormat YYYY-MM-DD\n  A : a, 2027-01-01, 1d"), None);
    }
}
