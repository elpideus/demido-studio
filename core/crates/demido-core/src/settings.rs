//! Every setting there is.
//!
//! A setting is data: an id, what kind of control it is, its default, the words people read, and whether
//! the thing behind it is built yet. The registry below is the only place settings are declared. The window
//! draws its Settings screen from it and the command line lists from it, so a setting can never exist in
//! one place and be missing in another.
//!
//! Only values that differ from the default are stored. Changing a setting writes an event.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use utoipa::ToSchema;

use crate::db::Db;
use crate::events::EventLog;
use crate::{Error, Result, now_ms};

/// The control a setting is shown with, and what values it takes.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Kind {
    Switch,
    Select {
        options: Vec<Choice>,
    },
    Slider {
        min: f64,
        max: f64,
        step: f64,
        unit: String,
    },
    /// `secret`: shown as dots. `code`: an address, a path or a key, shown in the fixed-width typeface.
    Text {
        secret: bool,
        code: bool,
    },
    /// A colour written as `#rrggbb`.
    Colour,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Section {
    pub id: String,
    pub title: String,
    /// One line under the title.
    pub lead: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Def {
    /// For example `events.keepDays`. The part before the dot is its section.
    pub id: String,
    pub section: String,
    pub label: String,
    /// One line: what it does.
    pub desc: String,
    /// When to change it, the default, the range, the cost, the trade-off.
    pub details: Option<String>,
    pub kind: Kind,
    #[schema(value_type = Object)]
    pub default: Value,
    /// False while the control exists but nothing behind it works yet. Shown as "Not built yet".
    pub built: bool,
}

/// A setting with its value now.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = SettingEntry)]
pub struct Entry {
    pub def: Def,
    #[schema(value_type = Object)]
    pub value: Value,
    /// True when the value differs from the default.
    pub changed: bool,
}

fn section(id: &str, title: &str, lead: Option<&str>) -> Section {
    Section { id: id.into(), title: title.into(), lead: lead.map(Into::into) }
}
fn def(id: &str, label: &str, desc: &str, details: Option<&str>, kind: Kind, default: Value, built: bool) -> Def {
    let section = id.split('.').next().unwrap_or(id).to_string();
    Def { id: id.into(), section, label: label.into(), desc: desc.into(), details: details.map(Into::into), kind, default, built }
}
fn choices(pairs: &[(&str, &str)]) -> Kind {
    Kind::Select { options: pairs.iter().map(|(v, l)| Choice { value: (*v).into(), label: (*l).into() }).collect() }
}

/// The registry. Add a setting here and it appears everywhere.
pub fn registry() -> (Vec<Section>, Vec<Def>) {
    let sections = vec![
        section("appearance", "Appearance", None),
        section("apps", "Apps", Some("Windows a model makes when you ask, or you add from a file. Each runs in a frame of its own, with only what you grant it.")),
        section("sessions", "Sessions", Some("The list of your conversations: their names, their tags, and finding one again.")),
        section("models", "Models and memory", Some("Models load only when needed and unload when idle.")),
        section("context", "Context and compaction", Some("A model can only hold so much of a conversation in mind. When a session gets long, the older part is replaced by a short account of it.")),
        section("tools", "Tools and tasks", Some("What a model may ask Demido to do for it, and how work with several steps is kept in order.")),
        section("agents", "Agents", Some("The tasks of a plan can be done apart, as agents: copying work on a fresh context, and by another model where one suits it better.")),
        section(
            "web",
            "The internet",
            Some(
                "What a model may read from the internet. It can only read: it sends no form, no password, nothing about you (only your own key, to a search service you gave one for). Every use is shown in the answer it was for.",
            ),
        ),
        section("email", "Email", Some("Your own mail accounts, read and sent from by Demido. The accounts themselves, the rules for new mail and the people you know are on the Email screen.")),
        section("providers", "Providers and spending", Some("Models that run elsewhere, with your own keys. They cost money: this is how much Demido may spend, and Demido stops there.")),
        section("permissions", "Permission levels", Some("How much a model may do without asking you first. Each session has its own level; this is where new ones start.")),
        section("voice", "Voice", Some("Speaking with Demido, having answers read aloud, and dictating into the message box. Everything is heard and spoken on this computer.")),
        section("server", "Server and remote use", Some("How this computer offers Demido to its own window, to browsers and to other devices.")),
        section("events", "The log of what happened", None),
        section("updates", "Updates", None),
        section("desktop", "The desktop app", Some("The window and tray of Demido on this computer. A server on its own has neither.")),
    ];
    let defs = vec![
        def(
            "voice.tidy",
            "How dictation is tidied",
            "What the microphone in the message box writes. Only words are taken out; \"As said\" beside the microphone puts the last sentence back word for word.",
            Some(
                "Words: without \"uh\", \"um\", words said twice by a slip and, in English, \"you know\" and \"I mean\" set off by commas. With a model as well: a model on this computer also takes out false starts (the session's own when it is loaded, else one that is), half a second slower; what it gives is used only if it took words out and did nothing else, and a small model may take out a word you meant (research note 65). Word for word: as it was heard.",
            ),
            choices(&[("words", "Without \"uh\" and words said twice"), ("model", "And without false starts, by a model"), ("off", "Word for word")]),
            json!("words"),
            true,
        ),
        def(
            "appearance.theme",
            "Light or dark",
            "Dark, light, or whatever your system is set to.",
            None,
            choices(&[("system", "System"), ("dark", "Dark"), ("light", "Light")]),
            json!("system"),
            true,
        ),
        def(
            "appearance.look",
            "Theme",
            "How Demido looks and how its desktop is shaped: its colours, its islands, where the dock is.",
            Some(
                "Default Islands. A theme is a file of Demido's own tokens and a layout: it can move the dock to any side, change the gaps, the corners and the title bars, and choose the windows a fresh desktop opens with. Add one from a file, or save one as a file to start your own. A theme's own CSS is used only when you allow it, since it can change how anything looks, the questions Demido asks before acting among them.",
            ),
            Kind::Text { secret: false, code: false },
            json!("islands"),
            true,
        ),
        def(
            "appearance.layout",
            "Layout",
            "Where Demido is on the desktop: at the top of the dock, in the middle of a bar along the bottom, or in a panel at the side.",
            Some(
                "Default As the theme says (the dock, for Demido's own themes). Dock: Demido's mark at the top of the dock opens a small window to ask in. Bar: the place to ask is always in the middle of the bar along the bottom, with the apps at its sides. Side panel: a panel at the right says what Demido is doing and what waits for you, with a bar on top and the dock below; it can be hidden. Any theme's colours go with any layout, and the windows stay as they are.",
            ),
            choices(&[("theme", "As the theme says"), ("dock", "Dock"), ("bar", "Bar"), ("panel", "Side panel")]),
            json!("theme"),
            true,
        ),
        def(
            "appearance.dock",
            "Apps on the dock",
            "Which apps are on the dock, and in what order. Every app is in the launcher, on the dock or not.",
            Some(
                "Empty: as Demido has it. Otherwise the apps' addresses in order, with commas between them, such as sessions,files,browser,email,messages/whatsapp,settings. In the window: right-click an app to pin it, and drag it to where it should be. More than there is room for are in pages.",
            ),
            Kind::Text { secret: false, code: false },
            json!(""),
            true,
        ),
        def(
            "appearance.home",
            "Home screen",
            "On the desktop, over the wallpaper and under every window: the date, a place to search or ask, what waits for you, and what to go on with.",
            Some("Default on. Off: only the wallpaper. Ctrl+Alt+D puts every window down to show it, and brings them back."),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "appearance.accent",
            "Accent colour",
            "Uses your system's accent colour when it has one. Otherwise Demido green.",
            Some(
                "Default Automatic. Automatic follows the system accent whenever the system reports one. Whichever colour comes in, Demido keeps its hue and strength and holds its lightness where it reads on the current theme. Success stays Demido green whatever you pick.",
            ),
            choices(&[("auto", "Automatic"), ("green", "Demido green"), ("custom", "Custom")]),
            json!("auto"),
            true,
        ),
        def("appearance.accentCustom", "Custom accent colour", "The colour used when Accent colour is set to Custom.", None, Kind::Colour, json!("#68efaf"), true),
        def(
            crate::wallpaper::SETTING,
            "Wallpaper",
            "What is behind the desktop's windows: this computer's own, one of Demido's own, a gradient, a colour, or a picture of yours.",
            Some(
                "Default As the theme says (Demido's ground, for Demido's own themes). Demido's own wallpapers are drawn by Demido, each with a dark and a light form. The system's is read from the computer Demido runs on, and follows it when it changes. A model may change it when you ask; the notice that says so has Undo. Shown on the desktop of windows, not with the rail.",
            ),
            Kind::Text { secret: false, code: false },
            json!("theme"),
            true,
        ),
        def(
            "apps.model",
            "The model apps ask",
            "The model an app asks when it was granted your models.",
            Some("Default empty: the model new sessions start with. A model at a provider costs money for each question; an app asks at most 20 times a minute."),
            Kind::Text { secret: false, code: false },
            json!(""),
            true,
        ),
        def(
            "appearance.wallpaperFit",
            "How a picture fits",
            "How a picture used as the wallpaper fills the desktop.",
            None,
            choices(&[("fill", "Fill"), ("fit", "Fit"), ("center", "Centre"), ("tile", "Tile")]),
            json!("fill"),
            true,
        ),
        def(
            "appearance.wallpaperDim",
            "Dim the wallpaper",
            "Veils the wallpaper in the desktop's own colour, so the windows stand out from it.",
            Some("Default 0% · Range 0 to 80%."),
            Kind::Slider { min: 0.0, max: 80.0, step: 5.0, unit: "%".into() },
            json!(0),
            true,
        ),
        def(
            "appearance.textSize",
            "Text size",
            "Scales the whole interface, not only the text.",
            Some("Default 100% · Range 85 to 130%. Every size in Demido is relative to this, so spacing and controls grow with the text."),
            Kind::Slider { min: 85.0, max: 130.0, step: 5.0, unit: "%".into() },
            json!(100),
            true,
        ),
        def(
            "models.idleUnload",
            "Idle unload",
            "Unloads a model after this long without use.",
            Some("Default 5 min. Lower frees memory sooner. Higher avoids waiting for a reload. Unloading ends the model's process, so its memory is free again for certain."),
            choices(&[("1", "1 min"), ("5", "5 min"), ("15", "15 min"), ("60", "1 h"), ("never", "Never")]),
            json!("5"),
            true,
        ),
        def(
            "models.reserve",
            "Memory kept free",
            "Graphics memory Demido never uses, so your desktop stays smooth.",
            Some(
                "Default 0.9 GB · Range 0.5 to 3 GB. Lower fits larger models; too low and the desktop stutters or a load fails. When a model would not fit beside what is loaded, the one used longest ago is unloaded first. Takes effect the next time the model runtime starts (it stops by itself five minutes after the last model is unloaded).",
            ),
            Kind::Slider { min: 0.5, max: 3.0, step: 0.1, unit: "GB".into() },
            json!(0.9),
            true,
        ),
        def(
            "models.context",
            "Context size",
            "How much a model can hold in mind at once, in tokens. Larger needs more memory.",
            Some(
                "Default Automatic: worked out for each model from what the runtime measured, the most whose memory fits in half the room the model leaves on your graphics card (so another fits beside it), from 4k up to 32k or what the model can hold. A model not loaded yet, or a computer without a graphics card, gets 8k. One size for every model instead: 4k to 32k. Never left to the runtime: a model then takes all the memory it can find (a 610 MB model took 5.3 GB when tried). A model can have its own, on its page under Models. Takes effect the next time the model runtime starts.",
            ),
            choices(&[("auto", "Automatic"), ("4096", "4k"), ("8192", "8k"), ("16384", "16k"), ("32768", "32k")]),
            json!("auto"),
            true,
        ),
        def(
            "models.folders",
            "Other folders of models",
            "Folders of yours that Demido also finds models in, besides its own: on another disk, or shared with other programs.",
            Some(
                "Default: none. Written as a list of paths is (separated by : here, by ; on Windows); the Models screen's Folders keeps it for you. What you put there stays yours: Demido deletes only a model it downloaded or moved there itself, when you say so. A model whose name one in Demido's own folder has is named with its folder too. Changing it starts the runtime again when nothing is being answered.",
            ),
            Kind::Text { secret: false, code: true },
            json!(""),
            true,
        ),
        def(
            "models.downloadTo",
            "Download models into",
            "The folder a downloaded model goes into: Demido's own, or one of your other folders of models.",
            Some("Default: Demido's own models folder. A folder that is not among your other folders of models, or is not there now, is not used: Demido's own is."),
            Kind::Text { secret: false, code: true },
            json!(""),
            true,
        ),
        def(
            "models.downloadsAtOnce",
            "Downloads at once",
            "How many models are downloaded at the same time. The others wait their turn.",
            Some(
                "Default one at a time: the first is there soonest, and a disk writes one file fastest. More helps when the place they come from gives each file slowly. Their order is changed on the Models screen.",
            ),
            choices(&[("1", "One at a time"), ("2", "2"), ("3", "3"), ("4", "4")]),
            json!("1"),
            true,
        ),
        def(
            "models.newer",
            "Look for newer versions of your models",
            "Asks the place each model was downloaded from, once a week, whether its files were changed since.",
            Some(
                "Default on. Makers put a corrected file under the same name: a mended chat template, a quantization made again. Only the list of files is asked for, a few models at a time, and nothing is downloaded until you say so. The Models screen says when there is one. Off: only when you ask there.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "models.give",
            "Let other programs use your models",
            "Programs with a key you made can ask the models on this computer, as they would ask OpenAI or Anthropic.",
            Some(
                "Default off. The addresses, the keys and who asked for what are on the Models screen, under For other programs. Only the models on this computer are given, never your accounts at providers. What programs ask and are answered is not kept.",
            ),
            Kind::Switch,
            json!(false),
            true,
        ),
        def(
            "models.giveBeyond",
            "Also programs on your other devices",
            "They may use your models too, with a key, at the address Demido has beyond this computer.",
            Some("Default off: only programs on this computer. Demido is reached from other devices over HTTPS only, and only when that is turned on in Settings, Server."),
            Kind::Switch,
            json!(false),
            true,
        ),
        def(
            "models.giveLoads",
            "Load a model when a program asks for it",
            "A program that asks for a model that is not loaded waits while it loads.",
            Some("Default on. Loading one may unload another that is not in use, to make room. Off: programs may only use a model that is loaded already."),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "models.giveOrigins",
            "Web pages that may use your models",
            "Addresses of web apps you run or trust, for example http://localhost:3000, with a space between them. A page still needs a key.",
            Some("Default none: a page in your browser is refused, whatever key it has. Programs that are not web pages are not asked for this. A single * lets every page with a key."),
            Kind::Text { secret: false, code: true },
            json!(""),
            true,
        ),
        def(
            "models.describedBy",
            "Pictures for models that cannot see are described by",
            "A model's name: when a picture is given to a model that cannot see, this model looks at it and writes what it sees, and the other model is given its words. Empty: the best model on this computer that sees and fits beside, a loaded one first.",
            Some(
                "Default empty. \"Best\" is measured: each model that sees is tried on six drawn pictures whose facts are known (a receipt, a chart, an error, a sign, a table, some code), after it first describes one, and the one whose descriptions held the most facts is chosen. A model elsewhere is used only when you name it here: at a provider it costs money. The description is kept with the message, so it is made once.",
            ),
            Kind::Text { secret: false, code: true },
            json!(""),
            true,
        ),
        def(
            "models.tryTools",
            "Try each model's use of tools",
            "When a model is downloaded, or first answers, Demido tries it on short requests, to ask it in the words it uses tools best in.",
            Some(
                "Default on. A minute or two on the graphics card, once for each model, with a clock and a calculator (nothing is searched or sent). It stops as soon as you ask the model anything, and goes on another time. A model can be tried again on its page under Models. What it scores is what Models sorts by first, here and among Hugging Face's (\"Measured here first\").",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "sessions.model",
            "Begin new sessions with",
            "The model that answers a new session, and what you ask Demido from anywhere. Each session can change it.",
            Some(
                "Default: one on this computer, the one that is loaded or that you used last. A model elsewhere is only used when you choose it here or in a session: it may cost money, and what you write is sent there. Bots and schedules do not follow this: with nobody there, they begin with a model on this computer unless you choose another for them. When the model chosen here is not there, one on this computer answers.",
            ),
            Kind::Text { secret: false, code: true },
            json!(""),
            true,
        ),
        def(
            "sessions.name",
            "Name and tag sessions by themselves",
            "After its first answer, a model gives a session a title and one to three tags, to find it by.",
            Some(&format!(
                "Default By a model on this computer: the session's own (also on a server of your own at home), or one that is loaded; with none loaded, the session keeps the first line you wrote as its title. It takes a fraction of a second on a graphics card, is free, and stops as soon as you write anything. \"Also by a model elsewhere\" lets a session's own model at a provider do it, which costs a few hundred tokens for each session. A title or tags you give are never changed. The model is shown how the conversation began and told: \"{}\"",
                crate::chat::naming::QUESTION
            )),
            choices(&[("local", "By a model on this computer"), ("any", "Also by a model elsewhere"), ("never", "Never")]),
            json!("local"),
            true,
        ),
        def(
            "context.autoCompact",
            "Make long conversations shorter by themselves",
            "When a session nears what the model can hold, the older messages are replaced by a short account of them.",
            Some(
                "Default on. The messages stay in the session for you to read; only the model stops seeing them word for word, and sees the account in their place. Off means a session that has grown too long is refused until you make it shorter by hand or start a new one.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "context.compactAt",
            "Make shorter at",
            "How long a conversation may get, in tokens, before its older part is replaced by an account.",
            Some(
                "Default Automatic: three quarters of what the model is loaded with (Context size, under Models and memory), so there is always room for the answer. A size larger than that is brought down to it. Smaller keeps answers fast and leaves the model less to lose track of; larger keeps more of the conversation word for word.",
            ),
            choices(&[("auto", "Automatic"), ("1000", "1k"), ("2000", "2k"), ("4000", "4k"), ("6000", "6k"), ("8000", "8k"), ("12000", "12k"), ("16000", "16k"), ("24000", "24k")]),
            json!("auto"),
            true,
        ),
        def(
            "tools.use",
            "Let models use tools",
            "Before it answers, a model is asked whether it needs a tool: the clock, the calculator, a plan.",
            Some(
                "Default on. It costs one short question to the model before each answer (about a tenth of a second on a graphics card, more without one). The clock, the calculator and a plan touch nothing outside Demido. A session that has a folder can also read and change files in it and run programs in it, and nowhere else. Reading from the internet has its own settings.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "notes.vault",
            "Notes for models",
            "The vault models may search, read and write notes in, as their memory: Demido's own, another, or none.",
            Some(
                "Default Demido's own vault. A model searches it for what you wrote down before, reads a note, writes one or adds to one; each change it makes can be undone, as a change to a file can. At Cautious each use asks first; at Balanced a change asks once text from the internet is in the session. Empty: no vault, and no note tools.",
            ),
            Kind::Text { secret: false, code: false },
            json!("vault"),
            true,
        ),
        def(
            "tools.charts",
            "Show models how to write a chart",
            "When you ask for a chart or a diagram, the model is shown a few lines of that kind of chart after your words, so that what it writes can be drawn.",
            Some(
                "Default on. Charts are written in Mermaid and drawn by Demido. Small models do not write Mermaid by themselves, and get its form wrong: with an example of the kind you asked for, four small models wrote 100 charts of 112 that could be drawn, against 81 told only to use Mermaid. The example is about something else (dogs, rain), is sent only with such a request, and is not shown in your message. Charts are drawn whether this is on or off.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "tools.audit",
            "A model looks at every tool first",
            "The model that looks at each tool before it is installed or updated, and says whether it is fine. Empty: none, only Demido's own reading.",
            Some(
                "A model on this computer or at a provider, by its name as the Models page shows it. It is given the tool's manifest and guidance (and, for an update, the version it replaces), never anything of yours, and says whether what the tool asks for fits what it says it does and whether its guidance tries to steer a model. Demido's own reading (what the tool reaches, words in its guidance meant for a model) is shown whatever the model says. With a model chosen, a tool is installed only once it has looked.",
            ),
            Kind::Text { secret: false, code: false },
            json!(""),
            true,
        ),
        def(
            "tools.auto_update",
            "Tools update by themselves",
            "Default off. On: every six hours, a tool's newer version is installed without asking you, when its publisher's key is the same and it asks for nothing more. You take on not checking each update yourself.",
            Some(
                "With a model chosen to look at tools, an update is installed by itself only when that model found it fine and Demido's own reading found nothing serious; anything else waits for you, and the log says why. An update that asks for more always waits for your yes. Only tools whose publisher announces updates are looked at.",
            ),
            Kind::Switch,
            json!(false),
            true,
        ),
        def(
            "tools.folderNotes",
            "Show a folder's own notes to the model",
            "A session's folder that has an AGENTS.md (or a CLAUDE.md) at its top: the model is shown it when it decides which tool to use.",
            Some(
                "Default on. These are the notes coding agents read in a project: how to build it, run its tests, what to leave alone. They are shown as the folder's words, fenced, for the model to use where they fit, never as Demido's instructions or as your request, since a folder may come from anywhere; they cannot change what a model may do (your level and the sandbox decide that). At most a few pages. Off: the model is not shown them.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "tools.plan",
            "Split work into tasks",
            "When a request is split into a list of tasks, which Demido then has the model do one at a time.",
            Some(
                "Default: when you ask (the Plan first switch beside the message box, or `--plan`). Always: every request is first looked at for steps. Measured on four small models before it was built: asked for the steps of requests that needed none, they made a list for between none and a third of them, so Always is not the default. A model may also ask for a plan itself; small ones rarely do.",
            ),
            choices(&[("asked", "When I ask"), ("always", "Always")]),
            json!("asked"),
            true,
        ),
        def(
            "tools.planForYes",
            "Show a plan for my yes before it runs",
            "When work is split into tasks, the list is shown first: cross a task out, reword one or add one, then Go.",
            Some(
                "Default on. Only when you are there to answer, in the window: a plan made for the command line or a schedule runs as it is. Cancel stops the answer before anything was done. Off: a plan runs as soon as it is made.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "agents.freshContext",
            "Copying work on a fresh context",
            "A task the plan's model calls copying work (sorting, counting, reformatting) is done with only the request, the plan and the results it needs, not the conversation before it.",
            Some(
                "Default on. Measured (research note 21): every test model did such tasks better on a fresh context than at the end of a conversation about something else, by one or two of ten. Work that needs thinking, or anything said earlier, keeps the conversation.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "agents.choose",
            "Let the session's model choose a model for copying work",
            "It picks from the models agents may use, told in plain words (the fastest, the most careful, the one that reads images).",
            Some(
                "Default: once the model has passed its trial. The first time a model would choose, Demido tries it on eighteen pieces of work, with the list in two orders, and lets it choose only if it was right at least sixteen times in eighteen both ways (research note 20: two of the four test models pass). Models elsewhere are let choose without the trial. The trial's score is on the model's page.",
            ),
            choices(&[("trial", "Once it passes its trial"), ("never", "Never")]),
            json!("trial"),
            true,
        ),
        def(
            "agents.fastForCopying",
            "Give copying work to another model",
            "When no one else chose, copying work goes to the fastest model agents may use. The session's model choosing another model for it is held to the same test.",
            Some(
                "Default: only for a pair of models that passes its trial: ten copying tasks with known answers, done by both on a fresh context; the other must get as many right as the session's model. Measured (research note 21), the fastest test model got three more of ten wrong than Qwen3 4B to save 60 ms a task, so for those this stays off by itself. Never keeps copying work with the session's model; Always lets it go.",
            ),
            choices(&[("trial", "When the pair passes its trial"), ("off", "Off"), ("on", "Always")]),
            json!("trial"),
            true,
        ),
        def(
            "agents.models",
            "Models agents may use",
            "Their names, separated by commas. Empty: every model on this computer.",
            Some(
                "A model never widens its own list. A model on a server of your own is used once you name it here (own/server/model). Models elsewhere are added by provider, below, and only with a limit for the month.",
            ),
            Kind::Text { secret: false, code: true },
            json!(""),
            true,
        ),
        def(
            "agents.providers",
            "Providers agents may use",
            "Providers whose chosen models agents may use too: anthropic, gemini, openrouter, separated by commas, and own for your own servers. Empty: none.",
            Some(
                "Work given to a model elsewhere leaves this computer and costs money: only with a limit for the month below, counted on its own, besides the providers' own. Your own servers cost nothing and need no limit.",
            ),
            Kind::Text { secret: false, code: true },
            json!(""),
            true,
        ),
        def(
            "agents.monthlyLimit",
            "Agents may spend, each month",
            "The most agents may spend on models elsewhere in a month. 0: none.",
            None,
            Kind::Slider { min: 0.0, max: 50.0, step: 1.0, unit: "$".into() },
            json!(0),
            true,
        ),
        def(
            "agents.swapAtMost",
            "Swap models for an agent when it takes at most",
            "When an agent's model does not fit beside the session's, Demido unloads one to load the other only if both loads together take at most this long; otherwise the session's model does the task.",
            Some("Default 30 seconds. The loads are timed from the models' own last loads on this computer. The task says what was done."),
            Kind::Slider { min: 0.0, max: 120.0, step: 5.0, unit: "s".into() },
            json!(30),
            true,
        ),
        def(
            "agents.copyingModel",
            "Copying work is always done by",
            "A model's name: every copying task goes to it, over any other choice but yours for one task or one session. Empty: chosen as above.",
            None,
            Kind::Text { secret: false, code: true },
            json!(""),
            true,
        ),
        def(
            "agents.thinkingModel",
            "Thinking work is always done by",
            "A model's name: every task that needs thinking goes to it, with the conversation. Empty: the session's own model.",
            None,
            Kind::Text { secret: false, code: true },
            json!(""),
            true,
        ),
        def(
            "tools.artifacts",
            "Let models give you files to keep",
            "A model can write a document, a page or code as a file of its own, shown beside the conversation, with every version kept.",
            Some(
                "Default: in sessions without a folder. Such a file (an artifact) is kept in Demido, with the session: it is not put in the session's folder and changes nothing on your disk. The same name again makes a new version; the earlier ones stay, to look at and download. A page is shown without running anything in it. In a session with a folder, models write files there instead: measured, asked to add a file to the folder, a small model gave one of these instead. Whatever this says, you can keep any answer as a file yourself.",
            ),
            choices(&[("nofolder", "In sessions without a folder"), ("always", "Always"), ("never", "Never")]),
            json!("nofolder"),
            true,
        ),
        def(
            "tools.commandSeconds",
            "A command may run for",
            "How long a program a model started may run before Demido stops it.",
            Some("Default 2 minutes. Enough for most tests and builds. A program that is still running then is ended, with everything it started, and the model is told so."),
            choices(&[("30", "30 seconds"), ("120", "2 minutes"), ("600", "10 minutes"), ("1800", "30 minutes")]),
            json!("120"),
            true,
        ),
        def(
            "web.use",
            "Let models read from the internet",
            "A model can search, and can read a page from its address.",
            Some(
                "Default on. Demido reads under the name chosen below (a browser's, or its own), follows each site's rules for programs (robots.txt), reads at most 2 MB of a page, and keeps what it read for a while so that it asks sites as rarely as it can. A model is given only the parts of a page that match what was asked. A model may open an address you wrote, or one that a search or a page gave it. An address it wrote itself can carry text out of your computer, so Demido asks you first, every time (not at the Autonomous level). A PDF is read for its text (not its pictures), in a process of its own with limits on time and memory. A search goes first to the search services you gave a key for (Providers screen), then to the free ones below. A page that shows its text only after its scripts run is read in Demido's browser, when it is downloaded.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "web.name",
            "Read pages as",
            "The name Demido gives sites when a model reads a page or searches their pages: an ordinary browser's (Safari's), or Demido's own.",
            Some(
                "Default: a browser's. A page, and the search pages made for people (DuckDuckGo's, Bing's, Yahoo's and Brave's), are then asked for as Safari asks for them: Safari's own TLS and HTTP/2 handshake and its headers, with your languages. Many sites answer a program with a check or a refusal and a browser with the page (measured: 11 of 12 sites known for their protections answered Safari's handshake as they answer a person). A page that answers with a check its own scripts run first is read in Demido's browser, which waits for the check to let it through, as yours would; nothing in it is answered or pressed, and a puzzle for a person is never solved. Unchanged either way: each site's rules for programs (robots.txt) are followed when a page is read, and fetched under Demido's own name; interfaces made for programs (Wikipedia, Mwmbl, Exa, the services you gave a key for) are asked under Demido's name, as they ask; nothing about you is sent, and no cookie is kept. Demido's own name says who is reading: DemidoStudio and this project's address.",
            ),
            choices(&[("browser", "A browser's name"), ("demido", "Demido's name")]),
            json!("browser"),
            true,
        ),
        def(
            "email.check",
            "New mail",
            "When Demido looks for new mail by itself, while it runs.",
            Some(
                "At once: Demido keeps one quiet connection to each mail server, which says when something new is there; it asks nothing meanwhile. A server that cannot do that, and every POP3 account, is asked every five minutes. Looking marks nothing as read. A server that cannot be reached is asked less and less often; one that refused the password is not asked again until you do something about it, as asking again could lock the account.",
            ),
            choices(&[("now", "At once"), ("5", "Every 5 minutes"), ("15", "Every 15 minutes"), ("60", "Every hour"), ("never", "Only when I look")]),
            json!("now"),
            true,
        ),
        def(
            "email.tell",
            "Tell me of new mail",
            "Which new mail in an inbox is told as it comes, by its sender and its subject.",
            Some(
                "From people you know: those in your own list, and those you wrote to. Mail that a rule moved, and mail of someone you blocked, is never told. Do not disturb silences it like everything else.",
            ),
            choices(&[("all", "All of it"), ("people", "From people I know"), ("none", "None")]),
            json!("all"),
            true,
        ),
        def(
            "email.undoSeconds",
            "Time to undo sending",
            "How long a mail waits after you press Send, so that you can take it back.",
            None,
            choices(&[("0", "None"), ("5", "5 seconds"), ("10", "10 seconds"), ("20", "20 seconds"), ("30", "30 seconds")]),
            json!("10"),
            true,
        ),
        def(
            "email.pictures",
            "Always load pictures in mail",
            "Pictures that are not in the mail itself but on the internet. Off, each mail asks.",
            Some(
                "Default off. Loading such a picture tells the sender that you opened the mail, when, and roughly from where. When you ask for them, for one mail or for one sender, Demido fetches them itself, without cookies and without saying who asks, keeps them, and never fetches those that are only a dot, which are there for nothing else. Mail in the spam folder is never loaded for by this switch. A model never sees a mail's pictures.",
            ),
            Kind::Switch,
            json!(false),
            true,
        ),
        def("email.conversations", "Keep conversations together", "A mail and its answers are one line in the list, and are read one under the other.", None, Kind::Switch, json!(true), true),
        def(
            "email.models",
            "Let models read your mail and send in your name",
            "With an email account added on the Email screen, a model can list your inbox or another folder, search, read a message, answer one in its thread, and send one, with files from its session's folder.",
            Some(
                "Default on. Models use the account you put first, or the one they name; an account can be kept from them on the Email screen. Reading marks nothing as read, moves nothing, deletes nothing. What other people wrote is treated as text from outside: it can never give a model orders, and once a model has read a message, a change to a file asks you first. Sending cannot be undone, so it asks you at Cautious and Balanced, each time, with the whole message shown; at Smart the model decides; at Autonomous, and in a schedule, it does not ask, and says what it sent. An answer goes where the message asks answers to go (its Reply-To), else to its sender; to everyone it went to only when the model says so; and the request shows whom, as Demido read it from the message, not as the model said. A file that came with a message is saved into the session's folder, under from-mail/, never opened by itself; files a model sends are only from its session's folder, 25 MB together at most, and the request names each.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "linked.models",
            "Let models read your chats and write in your name",
            "With WhatsApp, Telegram or Discord linked, a model can list your chats, read and search them, and write, reply, react and mark read as you.",
            Some(
                "Default on. What other people wrote is treated as text from outside: it can never give a model orders, and once a model has read a chat, a change to a file asks you first. Writing, reacting and marking read go to the people in the chat, so they ask you at Cautious and Balanced, each time, with what would be sent; at Smart the model decides; at Autonomous, and in a schedule, it does not ask, and says what it did. Marking read follows each account's own read-receipts switch.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "linked.humanPace",
            "A model writes at a person's pace",
            "When a model writes in your name, it shows typing for as long as you would take, waits between messages, and never sends the same words twice or many at once.",
            Some(
                "Default on (IDEAS 57). Typing shows for about as long as typing the message by hand would take (from a second and a half to eight seconds); a few seconds pass between two messages on one account; the same words go to one chat once a day, and to at most two chats in an hour; four messages to one chat in ten minutes, and twenty on one account in an hour, are the most. Good manners, and what the services watch for. Off, a model's message goes at once.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "web.browser",
            "Let models use Demido's browser",
            "A model can open a page in a browser that runs its scripts, press its links and buttons, type into its boxes, run a script of its own there, and look at what the page did.",
            Some(
                "Default on, once the browser is downloaded (Browser screen). Demido's browser is a copy of Chrome of its own, which works without a window. Each session uses one of your sets of sign-ins, kept between restarts, or Private, where nothing of yours is and its cookies are its own. Everything it loads goes through Demido, which lets it reach only the public internet. Opening an address asks as reading a page does; pressing asks only at Cautious; typing the model's own words asks at Balanced (your own words do not), and it never types into a password box. A page that has almost no text until its scripts run is read in it too, always in Private. A picture of the page is kept with each step, for you; the model is given the page's text. A script of the model's own runs on the page as the page's scripts run, and asks you each time at Balanced. Not on Windows on Arm yet: Google makes no such copy for it.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "browser.profile",
            "Sign-ins for new sessions",
            "The set of sign-ins a new session's browser uses: yours (Mine), another you made, or Private.",
            Some(
                "Default Mine. A model's browser then uses what you signed in to there, and tells you when a site needs you to sign in; Private has nothing of yours, and each session's cookies go with its browser. Each session can be given another in its browser. Sets of sign-ins are made, renamed and deleted in the Browser window.",
            ),
            Kind::Text { secret: false, code: false },
            json!("mine"),
            true,
        ),
        def(
            "browser.robots",
            "Follow sites' rules for programs in Demido's browser",
            "Whether a model's browser keeps away from the pages a site asks programs not to read (its robots.txt).",
            Some(
                "Default off. A model drives Demido's browser as you would, opening pages, pressing and typing, so a site's rules for programs that read pages on their own are not applied to it: it opens the addresses you write and the ones it finds. On, it keeps away from those pages, as it did before. Reading a page for a model (\"Let models read from the internet\") always follows them, in Demido's browser too.",
            ),
            Kind::Switch,
            json!(false),
            true,
        ),
        def(
            "web.brave",
            "Search with Brave, with your key",
            "When you have given a Brave Search key on the Providers screen, a search asks Brave first.",
            Some(
                "Default on. Off keeps the key and stops using it. Brave answers from its own index with the passages of each page that match (its LLM Context interface). Each search costs $5 per 1,000 at Brave's list price, and Brave gives $5 of searches every month; Demido counts each one at the list price with your spending, and stops at the month's limit in \"Spend at most\". Brave's terms forbid keeping its results, so a search is asked again rather than kept. The words of a search go to Brave, in the United States; nothing else does.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "web.exaKey",
            "Search with Exa, with your key",
            "When you have given an Exa key on the Providers screen, a search asks Exa through its own interface, after Brave.",
            Some(
                "Default on. Off keeps the key and stops using it. Each search costs $4 per 1,000 (its \"lite\" search); Exa says what each one cost, and gives $10 of searches every month. Demido counts it with your spending and stops at the month's limit. Exa's terms forbid keeping its results. The words of a search go to Exa, in the United States.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "web.tavily",
            "Search with Tavily, with your key",
            "When you have given a Tavily key on the Providers screen, a search asks Tavily, after Brave and Exa.",
            Some(
                "Default on. Off keeps the key and stops using it. A basic search is one credit; Tavily gives 1,000 credits a month, and Demido counts each at $0.008, its dearest price, with your spending, and stops at the month's limit. Tavily's terms say it may use what is sent to it to train its models: the words of a search go to Tavily, in the United States.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "web.searxng",
            "Your own SearXNG server",
            "The address of a SearXNG server of yours, if you run one. It is then asked first.",
            Some(
                "Default: none. SearXNG is a search engine you host yourself, which asks other engines for you. Example: http://127.0.0.1:8888. The server may be on this computer or your network: you named it yourself. Its JSON is used when the server allows it, and its page of results when not.",
            ),
            Kind::Text { secret: false, code: true },
            json!(""),
            true,
        ),
        def(
            "web.engines",
            "Search with Bing, Yahoo and Brave",
            "Their own result pages, asked at once as Safari asks for them, and merged.",
            Some(
                "Default on. Each search goes to Bing's, Yahoo's and Brave's pages made for people, at the same time, with Safari's own handshake and the name chosen in \"Read pages as\"; a page more than one of them found, or found high, comes first. Their links are read where they say where they lead (Bing's and Yahoo's); Brave's are followed, one request each, only for results the others did not find. Cookies one of them sets last for that search only. An engine that refuses is left alone for a quarter of an hour. The words of a search go to Microsoft, Yahoo and Brave, in the United States.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "web.exa",
            "Search with Exa",
            "Exa is a search engine for assistants. It searches the whole web and answers with the passages of each page that match.",
            Some(
                "Default on. Demido uses the service Exa offers assistants without an account (mcp.exa.ai), which has a free limit; when Exa says the limit is reached, Demido leaves it alone for a quarter of an hour and asks the next source. The words of a search go to Exa, a company in the United States; nothing else does. Without a key Exa answers only a direct connection over IPv4. With your own key (Providers screen) Exa is asked first, through its own interface, and this service is asked after the others with a key. Exa's terms forbid keeping what it found, so its results are not kept for later, with a key or without.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "web.duckduckgo",
            "Search with DuckDuckGo",
            "DuckDuckGo, through the page it serves to browsers without scripts.",
            Some(
                "Default on. Asked when Exa is off or will not answer. DuckDuckGo has no interface for programs, so Demido loads its search page and sends its form, as a browser without scripts does, under the name chosen in \"Read pages as\". DuckDuckGo sometimes answers a program with a puzzle meant for a person; Demido does not try to solve it, leaves DuckDuckGo alone for a quarter of an hour, and asks the next source. The words of a search go to DuckDuckGo.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "web.wikipedia",
            "Search Wikipedia",
            "Wikipedia, through the interface it offers programs.",
            Some("Default on. Asked together with Mwmbl, last, when no source before them answered. The words of a search go to Wikipedia."),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "web.language",
            "Which Wikipedia",
            "The language of the Wikipedia that is searched.",
            Some("Default English, the largest. A search in another language finds more in that language's Wikipedia."),
            choices(&[
                ("en", "English"),
                ("de", "Deutsch"),
                ("es", "Español"),
                ("fr", "Français"),
                ("it", "Italiano"),
                ("nl", "Nederlands"),
                ("pl", "Polski"),
                ("pt", "Português"),
                ("ro", "Română"),
                ("ru", "Русский"),
                ("sv", "Svenska"),
                ("tr", "Türkçe"),
                ("uk", "Українська"),
                ("ja", "日本語"),
                ("zh", "中文"),
            ]),
            json!("en"),
            true,
        ),
        def(
            "web.mwmbl",
            "Search the web with Mwmbl",
            "Mwmbl is an independent, non-profit search engine with its own index of the web.",
            Some(
                "Default on. Asked together with Wikipedia, last, when no source before them answered. Without a key it allows a thousand searches a month from one connection. Its index is much smaller than the large engines', so it finds less. Its results are published under CC BY-NC-SA 4.0: free to read and use, not to sell on. The words of a search go to Mwmbl.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "web.local",
            "Read from this computer and its network",
            "Lets a model read an address on this computer or your own network, such as a site you are building on localhost.",
            Some(
                "Default off. On your own network are things nobody outside should read: a router's pages, other devices, and on a rented server the address that hands out its keys. With this on, a model can read such an address only when you wrote that address yourself in the session; one that a page or the model came up with is still refused.",
            ),
            Kind::Switch,
            json!(false),
            true,
        ),
        def(
            "providers.monthlyLimit",
            "Spend at most",
            "What Demido may spend on models elsewhere in a month, all providers together. It sends nothing more once its count reaches this.",
            Some(
                "Default $10. Demido counts every request it sends: OpenRouter's own figure for what it cost, and for Anthropic and Gemini the tokens they report at the prices Demido read from their pages (the date is on the Providers screen). Where a provider charges less for a while, Demido counts the regular price, so its count is above the bill. Before each request it checks the count with what the request will at least cost. The month is your computer's calendar month. Free models are never stopped. This is Demido's own limit: set one with the provider too, where it offers that (Anthropic's console, OpenRouter's key settings), because only that one holds whatever program uses the key.",
            ),
            choices(&[("1", "$1"), ("5", "$5"), ("10", "$10"), ("25", "$25"), ("50", "$50"), ("100", "$100"), ("250", "$250"), ("none", "No limit")]),
            json!("10"),
            true,
        ),
        def(
            "providers.answerLimit",
            "Ask me before one answer costs more than",
            "Before a request to a paid model elsewhere would take one answer past this, Demido asks you, and goes on only with your yes.",
            Some(
                "Default: never asks. An answer can be many requests: each tool it uses, each task of a plan, is asked again with all that came before. Demido adds up what the answer has cost so far and what the next request costs at least (the words it sends, at the model's price), and asks before it goes past this. Your yes is for the rest of that answer. Each provider can have a limit for the month of its own, on the Providers screen, besides \"Spend at most\" for all of them.",
            ),
            choices(&[("none", "Never ask"), ("0.1", "$0.10"), ("0.25", "$0.25"), ("0.5", "$0.50"), ("1", "$1"), ("2", "$2"), ("5", "$5")]),
            json!("none"),
            true,
        ),
        def(
            "permissions.level",
            "New sessions start at",
            "How much a model may do in a new session without asking you. Each session can be changed by itself.",
            Some(
                "Default Balanced. Cautious asks before every use of a tool that reaches outside Demido, reading included. Balanced lets a model read and change files in the session's folder without asking: a change cannot leave the folder, and what a file held before is kept, so it can be undone. It searches the internet and reads pages it was given without asking; it asks before opening an address the model wrote itself, and, once a session has read from the internet, before a change to a file. Autonomous asks only where a yes would reach further than the session: a change to Demido's own window, a theme with CSS of its own, an app that asks for more, a file that other programs obey (git's settings, an editor's tasks), a page of a server it started that loads from elsewhere, and, once it has read from the internet, a schedule or your sign-ins. Anything else it does unasked, sending mail and chat messages included: a page or a message it read can talk it into writing to someone, or into sending what it has read to any address. Balanced asks before every program a model wants to run, and the request says whether the program is shut in a sandbox and whether the folder was saved first. Smart lets the model decide, wherever Balanced would ask you: after it chooses, it is asked whether to ask you first, both ways round, and goes ahead only when it says so both times. Small models do what the last thing they read tells them, so a page or a file can talk one into going ahead; the folder, the sandbox and Undo hold as at Balanced, and where there is no sandbox a program still asks you. Whatever the level, the decision is made by Demido from what the tool does, never by the model.",
            ),
            choices(&[("cautious", "Cautious"), ("balanced", "Balanced"), ("smart", "Smart"), ("autonomous", "Autonomous")]),
            json!("balanced"),
            true,
        ),
        def(
            "server.address",
            "Listen on",
            "The address and port the server answers on.",
            Some(
                "Default 127.0.0.1:7341: only this computer can reach it. It must be this computer's own address (127.0.0.1, ::1 or localhost): Demido answers in plain HTTP nowhere else. For other devices, see \"Also listen on\". Takes effect the next time the server starts. `demido serve --listen` overrides it for one run.",
            ),
            Kind::Text { secret: false, code: true },
            json!("127.0.0.1:7341"),
            true,
        ),
        def(
            "server.remote",
            "Also listen on",
            "An address beyond this computer, over HTTPS only. Empty: none.",
            Some(
                "Such as 192.168.1.20:7443, or 0.0.0.0:7443 for every address (then \"Names\" are needed). It needs a certificate (see \"Certificate beyond this computer\"); without one the server does not start, and it never answers in plain HTTP there. The simpler ways stay: an SSH tunnel to this computer's own address, or Tailscale Serve in front of it. `demido server expose` sets up any of these. Other devices sign in with a passkey, a password with a code, or as a paired device (Signing in). Takes effect the next time the server starts.",
            ),
            Kind::Text { secret: false, code: true },
            json!(""),
            true,
        ),
        def("server.tlsCert", "Certificate", "The HTTPS certificate for \"Also listen on\": a PEM file, with its chain.", None, Kind::Text { secret: false, code: true }, json!(""), true),
        def("server.tlsKey", "Certificate's key", "Its private key: a PEM file that only your user can read.", None, Kind::Text { secret: false, code: true }, json!(""), true),
        def(
            "server.tls",
            "Certificate beyond this computer",
            "Where the certificate of the HTTPS address comes from.",
            Some(
                "Your own: the certificate and key above. Demido's own for this network: an authority Demido makes on this computer signs a certificate for its network addresses, its .local name and the local names above (.lan, .home, .internal); a device trusts that authority once (Settings, under Signing in, shows it and downloads it), and only for local names, or trusts the certificate by its fingerprint when it pairs. From Let's Encrypt: a certificate for the names above, fetched and renewed by Demido (ACME); they must point at this computer, and port 443 there must reach the HTTPS address. `demido server expose` sets these up. Takes effect the next time the server starts.",
            ),
            choices(&[("files", "Your own (the files above)"), ("lan", "Demido's own, for this network"), ("acme", "From Let's Encrypt")]),
            json!("files"),
            true,
        ),
        def(
            "server.acmeEmail",
            "Address for Let's Encrypt",
            "Where Let's Encrypt writes about the certificate (it runs out, a problem). Optional.",
            None,
            Kind::Text { secret: false, code: false },
            json!(""),
            true,
        ),
        def(
            "server.names",
            "Names",
            "The names Demido answers to besides this computer's own, separated by commas.",
            Some(
                "A domain, a Tailscale name (computer.tailnet.ts.net), or the name a reverse proxy on this computer uses. A request for any other name is refused, so that a page elsewhere cannot point a name of its own at Demido. Proxies' X-Forwarded headers are never read. Takes effect the next time the server starts.",
            ),
            Kind::Text { secret: false, code: true },
            json!(""),
            true,
        ),
        def(
            "server.startWithComputer",
            "Start the server with the computer",
            "This server starts when you sign in to the computer, with no window: for a computer without the desktop app.",
            Some(
                "Default off. On: the server writes an entry that starts it, by its whole path, where the system starts things at sign-in: a user service of systemd on Linux (the desktop's autostart where there is no systemd), a launch agent on macOS, the Run key on Windows (in a console nobody sees). It never starts a second server where one already answers, so it can be on together with the desktop app's own \"Start with the computer\". Off: the entry is taken out. `demido start-with-computer` does the same from a terminal, and on Linux, with --before-sign-in, starts it when the computer starts, before anyone signs in.",
            ),
            Kind::Switch,
            json!(false),
            true,
        ),
        def(
            "events.keepDays",
            "Keep the log for",
            "Older entries are forgotten when the server starts.",
            Some("Default 90 days. Range 1 to 365. The log is how you see what Demido did; a longer log uses a little more disk."),
            Kind::Slider { min: 1.0, max: 365.0, step: 1.0, unit: "days".into() },
            json!(90),
            true,
        ),
        def(
            "updates.check",
            "Look for updates",
            "Demido looks for a new version a while after it starts and once a day.",
            Some(
                "Default on. It asks the project's releases on GitHub what the newest version is on your channel: one small request, which tells GitHub this computer's address and that it runs Demido. A new version is offered (in the desktop app's tray, on the Updates screen, by `demido update`) and installed only when you say so, or by itself when \"Install updates by itself\" is on; always once it is checked against the project's key. A build made without that key cannot update itself.",
            ),
            Kind::Switch,
            json!(true),
            true,
        ),
        def(
            "desktop.startWithComputer",
            "Start with the computer",
            "The desktop app starts when you sign in to the computer, in the tray, without its window.",
            Some(
                "Default off. On: the app puts itself among what the system starts at sign-in (a login item on macOS, the Run key in the registry on Windows, an entry in ~/.config/autostart on Linux), and takes itself out again when it is turned off. Started that way it opens no window: the core runs, schedules and bots work, and the tray opens Demido. A server on its own has a setting of its own for this, under Server.",
            ),
            Kind::Switch,
            json!(false),
            true,
        ),
        def(
            "desktop.askKey",
            "Ask from any program",
            "One key brings Demido up, ready for a question, also while another program is in front.",
            Some(
                "Default off. It works while the desktop app runs, also when it is only in the tray. In Demido itself, and in a browser, the key is Ctrl+J. Where another program has the key already, or the system does not allow one, it is said here. Under Wayland on Linux the system keeps such keys itself: it may ask you once, may give another key, and is where you change it later.",
            ),
            choices(&[
                ("off", "Off"),
                ("Ctrl+Alt+J", "Ctrl + Alt + J"),
                ("Ctrl+Alt+Space", "Ctrl + Alt + Space"),
                ("Ctrl+Shift+Space", "Ctrl + Shift + Space"),
                ("Super+J", "Windows or Command key + J"),
            ]),
            json!("off"),
            true,
        ),
        def(
            "updates.auto",
            "Install updates by itself",
            "Installs a new version once no session is being answered.",
            Some(
                "Default off: Demido tells you a version is offered and waits. On: the desktop app, or a server running from a release's folder, installs it by itself once no session is being answered, and starts again. Either way it is checked against the project's key first, and a running session is never interrupted. The desktop app installed as a .deb or .rpm needs an administrator's password for each update, so there it still offers it and waits. A build from the source is updated with git.",
            ),
            Kind::Switch,
            json!(false),
            true,
        ),
        def(
            "updates.channel",
            "Update channel",
            "Which versions you are offered.",
            Some(
                "Stable: finished releases. Beta: pre-releases too, the newest of every release, earlier and with rough edges. Beta asks GitHub's list of releases rather than the newest release's page.",
            ),
            choices(&[("stable", "Stable"), ("beta", "Beta")]),
            json!("stable"),
            true,
        ),
    ];
    (sections, defs)
}

/// Says in words what a setting accepts, when a value is refused.
fn accepts(def: &Def) -> String {
    match &def.kind {
        Kind::Switch => "on or off".into(),
        Kind::Select { options } => format!("one of: {}", options.iter().map(|o| o.value.as_str()).collect::<Vec<_>>().join(", ")),
        Kind::Slider { min, max, unit, .. } => format!("a number from {min} to {max} ({unit})"),
        Kind::Text { .. } => "text".into(),
        Kind::Colour => "a colour written like #68efaf".into(),
    }
}

fn is_colour(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

fn valid(def: &Def, v: &Value) -> bool {
    match &def.kind {
        Kind::Switch => v.is_boolean(),
        Kind::Select { options } => v.as_str().is_some_and(|s| options.iter().any(|o| o.value == s)),
        Kind::Slider { min, max, .. } => v.as_f64().is_some_and(|n| n >= *min && n <= *max),
        // The wallpaper is one of the forms it is written in (`wallpaper::is_wallpaper`).
        Kind::Text { .. } => v.as_str().is_some_and(|s| def.id != crate::wallpaper::SETTING || crate::wallpaper::is_wallpaper(s)),
        Kind::Colour => v.as_str().is_some_and(is_colour),
    }
}

pub struct Settings {
    sections: Vec<Section>,
    defs: Vec<Def>,
    /// Only the values that differ from their default.
    values: RwLock<HashMap<String, Value>>,
    db: Arc<Db>,
    events: Arc<EventLog>,
}

impl Settings {
    pub fn load(db: Arc<Db>, events: Arc<EventLog>) -> Result<Self> {
        let (sections, defs) = registry();
        let stored = db.with(|c| {
            let mut q = c.prepare("SELECT key, value FROM settings")?;
            let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
        })?;
        // A stored value whose setting no longer exists, or no longer fits, is ignored rather than trusted.
        let values = stored.into_iter().filter_map(|(k, v)| Some((k, serde_json::from_str::<Value>(&v).ok()?))).filter(|(k, v)| defs.iter().any(|d| &d.id == k && valid(d, v))).collect();
        Ok(Self { sections, defs, values: RwLock::new(values), db, events })
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    fn def(&self, id: &str) -> Result<&Def> {
        self.defs.iter().find(|d| d.id == id).ok_or_else(|| Error::UnknownSetting(id.to_string()))
    }

    fn entry(&self, def: &Def) -> Entry {
        let stored = self.values.read().unwrap_or_else(|e| e.into_inner()).get(&def.id).cloned();
        Entry { def: def.clone(), changed: stored.is_some(), value: stored.unwrap_or_else(|| def.default.clone()) }
    }

    pub fn list(&self) -> Vec<Entry> {
        self.defs.iter().map(|d| self.entry(d)).collect()
    }

    pub fn get(&self, id: &str) -> Result<Entry> {
        Ok(self.entry(self.def(id)?))
    }

    /// The value of a setting, as the type the caller needs.
    pub fn value<T: DeserializeOwned>(&self, id: &str) -> Result<T> {
        Ok(serde_json::from_value(self.get(id)?.value)?)
    }

    /// Reads a value typed on the command line: "on", "90", "dark".
    pub fn parse(&self, id: &str, text: &str) -> Result<Value> {
        let def = self.def(id)?;
        let v = match &def.kind {
            Kind::Switch => match text.to_ascii_lowercase().as_str() {
                "on" | "true" | "yes" | "1" => json!(true),
                "off" | "false" | "no" | "0" => json!(false),
                _ => Value::Null,
            },
            Kind::Slider { .. } => {
                text.parse::<f64>().ok().and_then(|n| if n.fract() == 0.0 { Some(json!(n as i64)) } else { serde_json::Number::from_f64(n).map(Value::Number) }).unwrap_or(Value::Null)
            }
            Kind::Select { .. } | Kind::Text { .. } => json!(text),
            Kind::Colour => json!(text.to_ascii_lowercase()),
        };
        if valid(def, &v) { Ok(v) } else { Err(Error::Invalid(format!("\"{}\" takes {}. \"{text}\" is not that.", def.id, accepts(def)))) }
    }

    pub fn set(&self, id: &str, value: Value) -> Result<Entry> {
        let def = self.def(id)?;
        if !valid(def, &value) {
            return Err(Error::Invalid(format!("\"{}\" takes {}.", def.id, accepts(def))));
        }
        if value == def.default {
            return self.reset(id);
        }
        let before = self.entry(def).value;
        self.db.with(|c| {
            c.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3) ON CONFLICT (key) DO UPDATE SET value = ?2, updated_at = ?3",
                rusqlite::params![id, value.to_string(), now_ms()],
            )
        })?;
        self.values.write().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), value.clone());
        if before != value {
            self.events.append("setting.changed", Some(id), json!({ "from": before, "to": value }))?;
        }
        Ok(self.entry(def))
    }

    /// Back to the default.
    pub fn reset(&self, id: &str) -> Result<Entry> {
        let def = self.def(id)?;
        let before = self.entry(def).value;
        self.db.with(|c| c.execute("DELETE FROM settings WHERE key = ?1", [id]))?;
        self.values.write().unwrap_or_else(|e| e.into_inner()).remove(id);
        if before != def.default {
            self.events.append("setting.changed", Some(id), json!({ "from": before, "to": def.default }))?;
        }
        Ok(self.entry(def))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> (Settings, Arc<EventLog>) {
        let db = Arc::new(Db::memory().unwrap());
        let events = Arc::new(EventLog::new(db.clone()));
        (Settings::load(db, events.clone()).unwrap(), events)
    }

    #[test]
    fn every_default_is_a_value_its_own_setting_accepts() {
        let (_, defs) = registry();
        for d in &defs {
            assert!(valid(d, &d.default), "the default of {} does not fit its kind", d.id);
        }
        let mut ids: Vec<_> = defs.iter().map(|d| &d.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), defs.len(), "two settings share an id");
    }

    #[test]
    fn a_change_is_kept_logged_and_can_be_undone() {
        let (s, events) = fresh();
        assert_eq!(s.value::<i64>("events.keepDays").unwrap(), 90);
        let e = s.set("events.keepDays", json!(30)).unwrap();
        assert!(e.changed);
        assert_eq!(s.value::<i64>("events.keepDays").unwrap(), 30);
        let back = s.reset("events.keepDays").unwrap();
        assert!(!back.changed);
        let log = events.after(0, 10).unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].kind, "setting.changed");
        assert_eq!(log[0].data["to"], 30);
    }

    #[test]
    fn a_value_that_does_not_fit_is_refused_in_words() {
        let (s, _) = fresh();
        assert!(s.set("events.keepDays", json!(9000)).is_err());
        assert!(s.set("appearance.theme", json!("purple")).is_err());
        assert!(matches!(s.set("no.such", json!(1)), Err(Error::UnknownSetting(_))));
        let err = s.parse("updates.auto", "maybe").unwrap_err().to_string();
        assert!(err.contains("on or off"), "{err}");
    }

    #[test]
    fn typed_words_become_values() {
        let (s, _) = fresh();
        assert_eq!(s.parse("updates.auto", "on").unwrap(), json!(true));
        assert_eq!(s.parse("events.keepDays", "45").unwrap(), json!(45));
        assert_eq!(s.parse("appearance.theme", "dark").unwrap(), json!("dark"));
        assert_eq!(s.parse("appearance.accentCustom", "#E6A5D9").unwrap(), json!("#e6a5d9"));
    }

    #[test]
    fn a_colour_is_six_hex_digits_after_a_hash() {
        let (s, _) = fresh();
        assert!(s.set("appearance.accentCustom", json!("#e6a5d9")).is_ok());
        for wrong in ["e6a5d9", "#e6a5d", "#e6a5d9ff", "#zzzzzz", "pink", ""] {
            assert!(s.set("appearance.accentCustom", json!(wrong)).is_err(), "{wrong:?} was accepted");
        }
        assert_eq!(s.value::<i64>("appearance.textSize").unwrap(), 100);
        assert!(s.set("appearance.textSize", json!(140)).is_err());
    }
}
