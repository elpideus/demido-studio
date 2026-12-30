//! `demido models …`, the part that came after the first (`main.rs` has the list, loading and the search): addresses and
//! places, the order of downloads, newer versions, moving models, saved sets of settings, which model new sessions begin
//! with, and giving models to other programs. Through the running server, or on the files where that is enough.

use std::io::Write;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use clap::{Subcommand, ValueEnum};
use demido_core::api::Core;
use demido_core::paths::Paths;
use serde_json::{Value, json};

use crate::{Server, ago, mb, print_model_settings, url_words};

/// Where models are looked for.
#[derive(Clone, Copy, Debug, PartialEq, ValueEnum)]
pub(crate) enum From {
    Huggingface,
    Modelscope,
}

impl From {
    pub(crate) fn name(self) -> &'static str {
        match self {
            From::Huggingface => "huggingface",
            From::Modelscope => "modelscope",
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum MoreModels {
    /// Look at a model's address before anything is taken from it: what it is, how large, from where, and whether there
    /// is a checksum. A page on Hugging Face or ModelScope, or the address of a GGUF file.
    Look {
        /// The address, as you have it.
        address: String,
        /// Yes, though it is an address on this computer or its own network.
        #[arg(long)]
        own_network: bool,
    },
    /// Download a model into the models folder, checked, and wait until it is done. Ctrl+C leaves it to the server.
    Download {
        /// `owner/name`, as `demido models search` shows it, or an address.
        model: String,
        /// The quantization, as `demido models show` names it. Without it: the one recommended.
        quant: Option<String>,
        /// For a repository with several vision parts: the one whose file name holds this (`Q8_0`), in place of the
        /// one in half precision.
        #[arg(long)]
        vision: Option<String>,
        /// Where `owner/name` is.
        #[arg(long, value_enum, default_value = "huggingface")]
        from: From,
        /// Yes, though it is an address on this computer or its own network.
        #[arg(long)]
        own_network: bool,
        /// Do not wait: the server downloads it in its turn.
        #[arg(long)]
        no_wait: bool,
    },
    /// The downloads, in their order: pause one, go on with it, put it before the others, take it off the list.
    Downloads {
        #[command(subcommand)]
        command: Option<DownloadsCommand>,
    },
    /// Whether there is a newer version of the models you downloaded, as far as Demido looked.
    Newer {
        /// Ask now. Each place is asked for a model once an hour at most.
        #[arg(long)]
        look: bool,
        /// Download the newer version of this model. It takes the model's place when it is complete and checked.
        #[arg(long, value_name = "MODEL", conflicts_with_all = ["look", "skip"])]
        take: Option<String>,
        /// Pass this model's newer version over: it is said again only when there is another.
        #[arg(long, value_name = "MODEL", conflicts_with = "look")]
        skip: Option<String>,
    },
    /// Move models to another folder or disk. Each is moved whole or stays where it is; one that is loaded is unloaded
    /// first. Shows what it means, and asks.
    Move {
        /// Their names, as `demido models` shows them.
        #[arg(required = true)]
        models: Vec<String>,
        /// The folder, as a whole path. `own`: Demido's own models folder.
        #[arg(long)]
        to: String,
        /// Do not ask.
        #[arg(long, short)]
        yes: bool,
    },
    /// Saved sets of settings of a model: name one, choose, change or delete it.
    Sets {
        /// The model's name, as `demido models` shows it.
        model: String,
        #[command(subcommand)]
        command: Option<SetsCommand>,
    },
    /// Which model new sessions begin with. Without a name: say which.
    First {
        /// Its name, as `demido models` shows it, or `any` for the one that is loaded or was used last.
        model: Option<String>,
    },
    /// Give models to other programs on this computer, asked the way OpenAI's API is: on or off, keys, and who asked.
    Give {
        #[command(subcommand)]
        command: Option<GiveCommand>,
    },
}

#[derive(Subcommand)]
pub(crate) enum DownloadsCommand {
    /// Pause a download. What came of it is kept.
    Pause {
        /// The model's name, or the download's id.
        download: String,
    },
    /// Go on with one that is paused or did not finish.
    Resume {
        /// The model's name, or the download's id.
        download: String,
    },
    /// Change its place in the order.
    Put {
        /// The model's name, or the download's id.
        download: String,
        /// `now` (what goes now waits for it), `first` (next), `up`, `down` or `last`.
        #[arg(value_parser = ["now", "first", "up", "down", "last"])]
        to: String,
    },
    /// Take a download off the list.
    Remove {
        /// The model's name, or the download's id.
        download: String,
        /// Delete what came of it, too. Without this it is kept, and downloading the model again goes on from there.
        #[arg(long)]
        delete: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum SetsCommand {
    /// Save a new set. It begins as the model's usual settings are.
    Add {
        name: String,
        /// Begin as this set is.
        #[arg(long)]
        like: Option<String>,
    },
    /// What a set says.
    Show { set: String },
    /// Change what a set says: `temperature=0.2 top-k=20`, or `temperature=default` for the maker's.
    Change {
        set: String,
        #[arg(required = true, value_name = "NAME=VALUE")]
        values: Vec<String>,
        /// Only for when the model thinks first (`thinking`), or only for when it does not (`plain`).
        #[arg(long, value_parser = ["thinking", "plain"])]
        only: Option<String>,
    },
    /// Give a set another name.
    Rename { set: String, name: String },
    /// Delete a set. Whatever used it goes on with the model's usual settings.
    Delete { set: String },
    /// Use a set for this model, or for one session.
    Use {
        /// The set's name, or `usual` for the model's usual settings.
        set: String,
        /// Only for this session (its id). `demido sessions` shows them.
        #[arg(long)]
        session: Option<String>,
    },
}

#[derive(Subcommand)]
pub(crate) enum GiveCommand {
    /// Let programs with a key ask your models.
    On {
        /// Programs on other devices, too, wherever Demido is reached from.
        #[arg(long)]
        beyond: bool,
    },
    /// Let no program ask.
    Off,
    /// Make a key for a program. It is shown once.
    Key {
        /// What you call it: the program it is for.
        name: String,
    },
    /// Give a key another name.
    Rename { key: String, name: String },
    /// Take a key back: whatever has it is refused from then on.
    TakeBack { key: String },
    /// Who asked for what, and when. Never the texts.
    Log {
        /// How many lines.
        #[arg(long, short, default_value_t = 30)]
        number: usize,
        /// Only lines that hold these words: a program, a model, a key's name.
        words: Vec<String>,
        /// Delete the log.
        #[arg(long, conflicts_with = "words")]
        clear: bool,
    },
}

/// Whether what was written is an address, not `owner/name`.
fn is_address(written: &str) -> bool {
    written.contains("://") || written.matches('/').count() != 1 || written.split('/').next().is_some_and(|host| host.contains('.') && written.ends_with(".gguf"))
}

fn needs_server(server: Option<Server>) -> Result<Server> {
    server.context("This needs Demido's server. Start one first: demido serve")
}

pub(crate) async fn run(paths: &Paths, command: MoreModels) -> Result<()> {
    let server = Server::find(paths);
    match command {
        MoreModels::Look { address, own_network } => look(&needs_server(server)?, &address, own_network),
        MoreModels::Download { model, quant, vision, from, own_network, no_wait } => {
            let s = needs_server(server)?;
            let started = if is_address(&model) { start_address(&s, &model, quant, own_network)? } else { start_named(&s, from.name(), &model, quant, vision)? };
            println!(
                "Downloading {} ({}): {}.",
                started["local_id"].as_str().unwrap_or("?"),
                mb(started["total"].as_u64().unwrap_or(0)),
                started["files"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")
            );
            if no_wait { Ok(()) } else { watch(&s, started["id"].as_str().context("the server gave no download")?) }
        }
        MoreModels::Downloads { command } => downloads(&needs_server(server)?, command),
        MoreModels::Newer { look, take, skip } => newer(&needs_server(server)?, look, take, skip),
        MoreModels::Move { models, to, yes } => move_models(&needs_server(server)?, &models, &to, yes),
        MoreModels::Sets { model, command } => sets(paths, server.as_ref(), &model, command),
        MoreModels::First { model } => first(paths, server.as_ref(), model).await,
        MoreModels::Give { command } => give(paths, server.as_ref(), command),
    }
}

// ───────── addresses and downloads ─────────

fn looked(s: &Server, address: &str, own_network: bool) -> Result<Value> {
    // A slow server elsewhere is waited for longer than this command line waits by itself.
    s.send_patiently("POST", "/api/v1/hub/look", Some(&json!({ "address": address, "own_network": own_network })), Duration::from_secs(90))
}

fn place_named(place: &Value) -> &'static str {
    match place.as_str() {
        Some("modelscope") => "ModelScope",
        Some("huggingface") => "Hugging Face",
        _ => "a web address",
    }
}

fn look(s: &Server, address: &str, own_network: bool) -> Result<()> {
    let seen = looked(s, address, own_network)?;
    match seen["what"].as_str() {
        Some("own_network") => {
            println!("{}", seen["says"].as_str().unwrap_or("It is an address on this computer or its own network."));
            println!("Nothing was asked there. If you mean it: demido models look {address} --own-network");
        }
        Some("model") => {
            let repo = seen["repo"].as_str().unwrap_or("?");
            println!("A model on {}: {repo}", place_named(&seen["place"]));
            let from = if seen["place"] == "modelscope" { " --from modelscope" } else { "" };
            let quant = seen["quant"].as_str().map(|q| format!(" {q}")).unwrap_or_default();
            println!("Its files: demido models show {repo}{from}\nDownload it: demido models download {repo}{quant}{from}");
        }
        _ => {
            let f = &seen["file"];
            println!("{} · {}", f["name"].as_str().unwrap_or("?"), mb(f["size"].as_u64().unwrap_or(0)));
            println!("  From:       {}", f["host"].as_str().unwrap_or("?"));
            let says: Vec<String> = [("title", ""), ("architecture", ""), ("size_label", ""), ("quant", "")].iter().filter_map(|(k, _)| f[*k].as_str().map(str::to_string)).collect();
            println!("  The file:   {}", if says.is_empty() { "a GGUF model that says nothing else of itself".into() } else { says.join(" · ") });
            println!("  Checksum:   {}", checksum_words(f["checksum"] == true));
            if f["resumes"] == false {
                println!("  Broken off: it begins again; this server cannot go on from the middle.");
            }
            if f["encrypted"] == false {
                println!("  The way:    not encrypted. Somebody on the way could change it.");
            }
            let fits = match f["fits"].as_str() {
                Some("fits") => "fits on the graphics card",
                Some("slow") => "only partly on the graphics card: slow",
                _ => "too big for this computer",
            };
            println!("  Here:       {fits}{}", if f["on_disk"] == true { "; it is on this computer already" } else { "" });
        }
    }
    Ok(())
}

fn checksum_words(there: bool) -> &'static str {
    if there { "given there; the download is compared with it" } else { "none is given there: Demido can check the size and that it is a model, not that it is the maker's" }
}

fn start_named(s: &Server, place: &str, repo: &str, quant: Option<String>, vision: Option<String>) -> Result<Value> {
    let quant = match quant {
        Some(q) => q,
        None => {
            let d = s.get(&format!("/api/v1/hub/models/{repo}?place={place}"))?;
            let chosen = d["quants"].as_array().into_iter().flatten().find(|q| q["recommended"] == true).and_then(|q| q["name"].as_str()).map(str::to_string);
            chosen.context("No quantization of it fits this computer. Name one: demido models show shows them.")?
        }
    };
    s.send("POST", "/api/v1/hub/downloads", Some(&json!({ "repo": repo, "quant": quant, "vision": vision, "place": place })))
}

fn start_address(s: &Server, address: &str, quant: Option<String>, own_network: bool) -> Result<Value> {
    let seen = looked(s, address, own_network)?;
    match seen["what"].as_str() {
        Some("model") => {
            let place = seen["place"].as_str().unwrap_or("huggingface").to_string();
            start_named(s, &place, seen["repo"].as_str().unwrap_or_default(), quant.or(seen["quant"].as_str().map(str::to_string)), None)
        }
        Some("own_network") => bail!("{} If you mean it, add --own-network.", seen["says"].as_str().unwrap_or("It is an address on this computer or its own network.")),
        _ => {
            println!("From {}. Checksum: {}.", seen["file"]["host"].as_str().unwrap_or("?"), checksum_words(seen["file"]["checksum"] == true));
            s.send_patiently("POST", "/api/v1/hub/downloads", Some(&json!({ "address": address, "own_network": own_network })), Duration::from_secs(90))
        }
    }
}

/// Follows a download to its end.
fn watch(s: &Server, id: &str) -> Result<()> {
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let now = s.get("/api/v1/hub/downloads")?;
        let Some(d) = now.as_array().into_iter().flatten().find(|d| d["id"] == id) else { bail!("It was taken off the list of downloads.") };
        let (done, total) = (d["done"].as_u64().unwrap_or(0), d["total"].as_u64().unwrap_or(1).max(1));
        match d["state"].as_str() {
            Some("done") => {
                eprintln!();
                let checked =
                    if d["checksum"] == true { "checked against the checksums given there" } else { "though no checksum is given there: only its size, and that it is a model, could be checked" };
                println!("Done, {checked}. It is in the models folder as {}.", d["local_id"].as_str().unwrap_or("?"));
                return Ok(());
            }
            Some("failed") => {
                eprintln!();
                bail!("{}", d["problem"].as_str().unwrap_or("The download did not finish."));
            }
            Some("paused") => {
                eprintln!();
                println!("It is paused. Go on with it: demido models downloads resume {}", d["local_id"].as_str().unwrap_or(id));
                return Ok(());
            }
            Some("waiting") => eprint!("\rWaiting for another download to finish…"),
            _ => match (d["problem"].as_str(), d["per_second"].as_u64()) {
                (Some(_), _) => eprint!("\r{} of {} ({}%), the connection broke: trying again   ", mb(done), mb(total), done * 100 / total),
                (_, Some(speed)) if speed > 0 => eprint!("\r{} of {} ({}%), {} a second, {} left   ", mb(done), mb(total), done * 100 / total, mb(speed), ago((total - done.min(total)) / speed)),
                _ => eprint!("\r{} of {} ({}%)   ", mb(done), mb(total), done * 100 / total),
            },
        }
    }
}

fn print_downloads(list: &Value) {
    let list = list.as_array().cloned().unwrap_or_default();
    if list.is_empty() {
        println!("Nothing is being downloaded.");
    }
    for d in list {
        let (done, total) = (d["done"].as_u64().unwrap_or(0), d["total"].as_u64().unwrap_or(1).max(1));
        let how = match d["state"].as_str() {
            Some("downloading") => format!("{}%", done * 100 / total),
            Some("waiting") => "waits its turn".into(),
            Some("paused") => format!("paused at {}%", done * 100 / total),
            Some("done") => "done".into(),
            _ => format!("not finished: {}", d["problem"].as_str().unwrap_or("it broke off")),
        };
        println!("  {:<40} {:>9}  {how} · from {}", d["local_id"].as_str().unwrap_or("?"), mb(total), d["from"].as_str().unwrap_or("?"));
    }
}

fn downloads(s: &Server, command: Option<DownloadsCommand>) -> Result<()> {
    let list = s.get("/api/v1/hub/downloads")?;
    let Some(command) = command else {
        print_downloads(&list);
        return Ok(());
    };
    let id_of = |named: &str| -> Result<String> {
        let found = list.as_array().into_iter().flatten().rfind(|d| d["id"] == named || d["local_id"].as_str().is_some_and(|l| l.eq_ignore_ascii_case(named)));
        Ok(found.and_then(|d| d["id"].as_str()).with_context(|| format!("There is no download of {named}. The list: demido models downloads"))?.to_string())
    };
    let change = |named: &str, body: Value| s.send("PUT", &format!("/api/v1/hub/downloads/{}", id_of(named)?), Some(&body));
    let list = match command {
        DownloadsCommand::Pause { download } => change(&download, json!({ "paused": true }))?,
        DownloadsCommand::Resume { download } => change(&download, json!({ "paused": false }))?,
        DownloadsCommand::Put { download, to } => change(&download, json!({ "to": to }))?,
        DownloadsCommand::Remove { download, delete } => {
            let id = id_of(&download)?;
            let at = format!("/api/v1/hub/downloads/{id}?discard={delete}");
            // One that is under way is paused by the first, and leaves the list by the second.
            let goes = list.as_array().into_iter().flatten().any(|d| d["id"] == id.as_str() && matches!(d["state"].as_str(), Some("waiting" | "downloading")));
            s.send("DELETE", &at, None)?;
            if goes && !delete {
                s.send("DELETE", &at, None)?;
            }
            s.get("/api/v1/hub/downloads")?
        }
    };
    print_downloads(&list);
    Ok(())
}

// ───────── newer versions ─────────

fn newer(s: &Server, look: bool, take: Option<String>, skip: Option<String>) -> Result<()> {
    if let Some(model) = take {
        let started = s.send_patiently("POST", &format!("/api/v1/models/{model}/newer"), None, Duration::from_secs(90))?;
        println!("Downloading the newer version of {model} ({}). Until it is complete, the one you have stays.", mb(started["total"].as_u64().unwrap_or(0)));
        return watch(s, started["id"].as_str().context("the server gave no download")?);
    }
    let now = match skip {
        Some(model) => s.send("DELETE", &format!("/api/v1/models/{model}/newer"), None)?,
        None if look => s.send_patiently("POST", "/api/v1/models/newer", None, Duration::from_secs(300))?,
        None => s.get("/api/v1/models/newer")?,
    };
    let found = now["models"].as_array().cloned().unwrap_or_default();
    for m in &found {
        println!("  {:<40} {:>9}  from {}", m["model"].as_str().unwrap_or("?"), mb(m["size"].as_u64().unwrap_or(0)), m["from"].as_str().unwrap_or("?"));
    }
    match (found.len(), now["of"].as_u64().unwrap_or(0), now["looked_at"].is_null()) {
        (_, 0, _) => println!("None of your models was downloaded through Demido, so there is nowhere to look."),
        (0, _, true) => println!("Demido has not looked yet. Look now: demido models newer --look"),
        (0, of, false) => println!("No newer version of your {of} downloaded model{}, as far as Demido looked.", if of == 1 { "" } else { "s" }),
        _ => println!("Take one: demido models newer --take <model>. Pass it over: --skip <model>."),
    }
    Ok(())
}

// ───────── moving ─────────

fn move_models(s: &Server, models: &[String], to: &str, yes: bool) -> Result<()> {
    let to = match to {
        "own" => String::new(),
        given => std::path::absolute(given)?.display().to_string(),
    };
    let body = json!({ "models": models, "to": to });
    let plan = s.send("POST", "/api/v1/models/move/plan", Some(&body))?;
    if let Some(why) = plan["problem"].as_str() {
        bail!("{why}");
    }
    let words = |key: &str| plan[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>();
    println!("{} ({}) to {}.", models.join(", "), mb(plan["size"].as_u64().unwrap_or(0)), plan["to"].as_str().unwrap_or("?"));
    if plan["same_disk"] == true {
        println!("It is on the same disk: this takes a moment.");
    } else if let Some(room) = plan["room"].as_u64() {
        println!("There are {} free there. Each is copied and read again before the original goes.", mb(room));
    }
    if plan["new_folder"] == true {
        println!("The folder becomes one of your folders of models.");
    }
    for m in words("unloads") {
        println!("{m} is loaded: it is unloaded first.");
    }
    for folder in words("leaves") {
        println!("They leave {folder}: a program that reads its models there will not find them any more.");
    }
    if !yes {
        print!("Move? [y/N] ");
        std::io::stdout().flush()?;
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        if !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
            println!("Nothing was moved.");
            return Ok(());
        }
    }
    let mut now = s.send_patiently("POST", "/api/v1/models/move", Some(&body), Duration::from_secs(60))?;
    while now["state"] == "moving" {
        std::thread::sleep(Duration::from_millis(400));
        now = s.get("/api/v1/models/move")?;
        let (done, total) = (now["done"].as_u64().unwrap_or(0), now["total"].as_u64().unwrap_or(1).max(1));
        let step = if now["step"] == "checking" { "read again to be sure" } else { "copied" };
        eprint!("\r{}: {}% {step}   ", now["now"].as_str().unwrap_or(""), done * 100 / total);
    }
    eprintln!();
    let moved = now["moved"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
    match now["state"].as_str() {
        Some("done") => println!("Moved: {moved}."),
        _ => {
            if !moved.is_empty() {
                println!("Moved: {moved}. The others are where they were.");
            }
            bail!("{}", now["problem"].as_str().unwrap_or("The move was stopped."));
        }
    }
    Ok(())
}

// ───────── saved sets ─────────

/// `top-k=20`, as a field of the settings and its value; `null` for `default`.
fn value_of(written: &str) -> Result<(String, Value)> {
    let (name, value) = written.split_once('=').ok_or_else(|| anyhow!("Write it as name=value: temperature=0.2"))?;
    let name = name.trim().to_lowercase().replace('-', "_");
    if !["temperature", "top_p", "top_k", "min_p", "presence_penalty", "repeat_penalty"].contains(&name.as_str()) {
        bail!("A set says temperature, top-p, top-k, min-p, presence-penalty and repeat-penalty. It has no {}.", name.replace('_', "-"));
    }
    let value = match value.trim() {
        "default" | "" => Value::Null,
        v if name == "top_k" => json!(v.parse::<u32>().map_err(|_| anyhow!("top-k is a whole number."))?),
        v => json!(v.parse::<f64>().map_err(|_| anyhow!("{v} is no number."))?),
    };
    Ok((name, value))
}

/// The sets of a model, through the server or on the files.
struct Sets<'a> {
    server: Option<&'a Server>,
    core: Option<Core>,
    model: &'a str,
}

impl Sets<'_> {
    fn all(&self) -> Result<Value> {
        match (self.server, &self.core) {
            (Some(s), _) => s.get(&format!("/api/v1/models/{}/sets", self.model)),
            (_, Some(c)) => Ok(serde_json::to_value(c.engine.model_sets(self.model)?)?),
            _ => unreachable!("one of them is there"),
        }
    }

    fn id_of(&self, name: &str) -> Result<String> {
        let all = self.all()?;
        let found = all["sets"].as_array().into_iter().flatten().find(|s| s["id"] == name || s["name"].as_str().is_some_and(|n| n.to_lowercase() == name.to_lowercase()));
        Ok(found.and_then(|s| s["id"].as_str()).with_context(|| format!("{} has no set called \"{name}\".", self.model))?.to_string())
    }
}

fn sets(paths: &Paths, server: Option<&Server>, model: &str, command: Option<SetsCommand>) -> Result<()> {
    let core = if server.is_none() { Some(Core::open(paths)?) } else { None };
    let sets = Sets { server, core, model };
    let at = format!("/api/v1/models/{model}/sets");
    // On the files, when no server runs.
    let engine = || sets.core.as_ref().map(|c| &c.engine).expect("there is no server");
    match command {
        None => {
            let all = sets.all()?;
            let list = all["sets"].as_array().cloned().unwrap_or_default();
            let mark = |chosen: bool| if chosen { "  ← in use" } else { "" };
            println!("{model}\n  Usual settings{}", mark(all["chosen"].is_null()));
            for s in list {
                println!("  {}{}", s["name"].as_str().unwrap_or("?"), mark(s["id"] == all["chosen"]));
            }
        }
        Some(SetsCommand::Add { name, like }) => {
            let like = like.map(|l| sets.id_of(&l)).transpose()?;
            match server {
                Some(s) => drop(s.send("POST", &at, Some(&json!({ "name": name, "like": like })))?),
                None => drop(engine().add_set(model, &name, None, like.as_deref())?),
            }
            println!("{model} has a set called \"{name}\" now. Change it: demido models sets {model} change \"{name}\" temperature=0.2");
        }
        Some(SetsCommand::Show { set }) => print_model_settings(&settings_of(&sets, &sets.id_of(&set)?)?),
        Some(SetsCommand::Change { set, values, only }) => {
            let id = sets.id_of(&set)?;
            let all = sets.all()?;
            let mut now = all["sets"].as_array().into_iter().flatten().find(|s| s["id"] == id.as_str()).cloned().context("The set is gone.")?;
            for (name, value) in values.iter().map(|v| value_of(v)).collect::<Result<Vec<_>>>()? {
                for way in ["thinking", "plain"].into_iter().filter(|w| only.as_deref().is_none_or(|o| o == *w)) {
                    match &value {
                        Value::Null => drop(now[way].as_object_mut().and_then(|o| o.remove(&name))),
                        v => now[way][&name] = v.clone(),
                    }
                }
            }
            let view = match server {
                Some(s) => s.send("PUT", &format!("/api/v1/models/{model}/settings?set={id}"), Some(&json!({ "thinking": now["thinking"], "plain": now["plain"] })))?,
                None => serde_json::to_value(engine().change_set(model, &id, serde_json::from_value(now["thinking"].clone())?, serde_json::from_value(now["plain"].clone())?)?)?,
            };
            print_model_settings(&view);
        }
        Some(SetsCommand::Rename { set, name }) => {
            let id = sets.id_of(&set)?;
            match server {
                Some(s) => drop(s.send("PATCH", &format!("{at}/{id}"), Some(&json!({ "name": name })))?),
                None => drop(engine().rename_set(model, &id, &name)?),
            }
            println!("\"{set}\" is called \"{name}\" now.");
        }
        Some(SetsCommand::Delete { set }) => {
            let id = sets.id_of(&set)?;
            match server {
                Some(s) => drop(s.send("DELETE", &format!("{at}/{id}"), None)?),
                None => drop(engine().delete_set(model, &id)?),
            }
            println!("\"{set}\" is deleted.");
        }
        Some(SetsCommand::Use { set, session: None }) => {
            let id = if set == "usual" { None } else { Some(sets.id_of(&set)?) };
            match server {
                Some(s) => drop(s.send("PUT", &format!("/api/v1/models/{model}/set"), Some(&json!({ "set": id })))?),
                None => drop(engine().use_set(model, id.as_deref())?),
            }
            println!("{model} answers with {} from now on.", if id.is_some() { format!("\"{set}\"") } else { "its usual settings".into() });
        }
        Some(SetsCommand::Use { set, session: Some(session) }) => {
            let id = if set == "usual" { set.clone() } else { sets.id_of(&set)? };
            match server {
                Some(s) => drop(s.send("PUT", &format!("/api/v1/sessions/{session}/model-set"), Some(&json!({ "set": id })))?),
                None => {
                    let core = sets.core.as_ref().expect("there is no server");
                    let answers = core.sessions.get(&session)?.model;
                    if answers != model {
                        bail!("That session is answered by {answers}, not by {model}.");
                    }
                    core.engine.set_session_set(&session, model, Some(&id))?;
                }
            }
            println!("That session is answered with {} from now on.", if set == "usual" { "the model's usual settings".into() } else { format!("\"{set}\"") });
        }
    }
    Ok(())
}

fn settings_of(sets: &Sets, id: &str) -> Result<Value> {
    match (sets.server, &sets.core) {
        (Some(s), _) => s.get(&format!("/api/v1/models/{}/settings?set={id}", sets.model)),
        (_, Some(c)) => Ok(serde_json::to_value(c.engine.settings_of_set(sets.model, id)?)?),
        _ => unreachable!("one of them is there"),
    }
}

// ───────── which model a new session begins with ─────────

const FIRST: &str = "sessions.model";

async fn first(paths: &Paths, server: Option<&Server>, model: Option<String>) -> Result<()> {
    let core = if server.is_none() { Some(Core::open(paths)?) } else { None };
    let engine = || core.as_ref().map(|c| (&c.engine, &c.settings)).expect("there is no server");
    let list = match server {
        Some(s) => s.get("/api/v1/models")?,
        None => serde_json::to_value(engine().0.list().await?)?,
    };
    let here = |id: &str| list["models"].as_array().into_iter().flatten().any(|m| m["id"] == id);
    let now = match model {
        None => match server {
            Some(s) => s.get(&format!("/api/v1/settings/{FIRST}"))?["value"].as_str().unwrap_or_default().to_string(),
            None => engine().1.value::<String>(FIRST)?,
        },
        Some(model) => {
            let value = if model == "any" { String::new() } else { model };
            // A model elsewhere is written `provider/name`: whether it is there is said when it is asked.
            if !value.is_empty() && !here(&value) && !value.contains('/') {
                bail!("There is no model called {value}. demido models shows them.");
            }
            match server {
                Some(s) => drop(s.send("PUT", &format!("/api/v1/settings/{FIRST}"), Some(&json!({ "value": value })))?),
                None => drop(engine().1.set(FIRST, json!(value))?),
            }
            value
        }
    };
    // Which one that is just now, where Demido runs to say it.
    let picked = server.and_then(|s| s.get("/api/v1/models/first").ok()).and_then(|f| f["model"].as_str().map(str::to_string));
    match now.as_str() {
        "" => println!("New sessions begin with the model that is loaded, or the one you used last{}.", picked.map(|p| format!(": {p} now")).unwrap_or_default()),
        id if here(id) => println!("New sessions begin with {id}."),
        id if id.contains('/') => println!("New sessions begin with {id}, which runs elsewhere: what you write is sent there."),
        id => println!("New sessions are to begin with {id}, which is not there any more: {} answers.", picked.as_deref().unwrap_or("another on this computer")),
    }
    Ok(())
}

// ───────── for other programs ─────────

fn print_given(state: &Value) {
    if state["on"] == true {
        println!("Programs with a key can ask your models{}.", if state["beyond"] == true { ", from other devices too" } else { ", on this computer only" });
    } else {
        println!("No program can ask your models. Turn it on: demido models give on");
    }
    match state["address"].as_str() {
        Some(a) => println!("  Address: {a}"),
        None => println!("  Address: Demido's server is not running"),
    }
    if let Some(a) = state["remote_address"].as_str() {
        println!("  From other devices: {a}");
    }
    let keys = state["keys"].as_array().cloned().unwrap_or_default();
    if keys.is_empty() {
        println!("  No keys. Make one: demido models give key \"My editor\"");
    }
    for k in keys {
        let used = k["last_used_at"].as_i64().map(|at| format!("last used {} ago", ago(seconds_since(at)))).unwrap_or_else(|| "never used".into());
        println!("  {:<24} {}…  {used}", k["name"].as_str().unwrap_or("?"), k["start"].as_str().unwrap_or(""));
    }
}

fn seconds_since(at_ms: i64) -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or_default();
    ((now - at_ms).max(0) / 1000) as u64
}

fn give(paths: &Paths, server: Option<&Server>, command: Option<GiveCommand>) -> Result<()> {
    let core = if server.is_none() { Some(Core::open(paths)?) } else { None };
    let files = || core.as_ref().expect("there is no server");
    let state = || -> Result<Value> {
        match server {
            Some(s) => s.get("/api/v1/given"),
            None => Ok(serde_json::to_value(files().given.state()?)?),
        }
    };
    let set = |id: &str, value: bool| -> Result<()> {
        match server {
            Some(s) => drop(s.send("PUT", &format!("/api/v1/settings/{id}"), Some(&json!({ "value": value })))?),
            None => drop(files().settings.set(id, json!(value))?),
        }
        Ok(())
    };
    let key_of = |named: &str| -> Result<String> {
        let state = state()?;
        let found = state["keys"].as_array().into_iter().flatten().find(|k| k["id"] == named || k["name"].as_str().is_some_and(|n| n.to_lowercase() == named.to_lowercase()));
        Ok(found.and_then(|k| k["id"].as_str()).with_context(|| format!("There is no key called \"{named}\"."))?.to_string())
    };
    match command {
        None => print_given(&state()?),
        Some(GiveCommand::On { beyond }) => {
            set("models.give", true)?;
            set("models.giveBeyond", beyond)?;
            print_given(&state()?);
        }
        Some(GiveCommand::Off) => {
            set("models.give", false)?;
            println!("No program can ask your models any more. Its keys are kept for when you turn it on again.");
        }
        Some(GiveCommand::Key { name }) => {
            let made = match server {
                Some(s) => s.send("POST", "/api/v1/given/keys", Some(&json!({ "name": name })))?,
                None => serde_json::to_value(files().given.add_key(&name)?)?,
            };
            // Only the key on the ordinary output: it can go straight into a file.
            println!("{}", made["secret"].as_str().unwrap_or_default());
            eprintln!("Copy it now: Demido does not keep it and cannot show it again. Take it back: demido models give take-back \"{name}\"");
        }
        Some(GiveCommand::Rename { key, name }) => {
            let id = key_of(&key)?;
            match server {
                Some(s) => drop(s.send("PATCH", &format!("/api/v1/given/keys/{id}"), Some(&json!({ "name": name })))?),
                None => drop(files().given.rename_key(&id, &name)?),
            }
            println!("The key is called \"{name}\" now.");
        }
        Some(GiveCommand::TakeBack { key }) => {
            let id = key_of(&key)?;
            match server {
                Some(s) => drop(s.send("DELETE", &format!("/api/v1/given/keys/{id}"), None)?),
                None => drop(files().given.remove_key(&id)?),
            }
            println!("\"{key}\" is taken back: whatever has it is refused from now on.");
        }
        Some(GiveCommand::Log { clear: true, .. }) => {
            match server {
                Some(s) => drop(s.send("DELETE", "/api/v1/given/log", None)?),
                None => files().given.clear_log().map(drop)?,
            }
            println!("The log is empty.");
        }
        Some(GiveCommand::Log { number, words, .. }) => {
            let words = words.join(" ");
            let log = match server {
                Some(s) => s.get(&format!("/api/v1/given/log?limit={number}&q={}", url_words(&words)))?,
                None => serde_json::to_value(files().given.log(None, number, None, &words)?)?,
            };
            let lines = log["lines"].as_array().cloned().unwrap_or_default();
            if lines.is_empty() {
                println!("No program asked{}.", if words.is_empty() { "" } else { " that fits those words" });
            }
            for l in lines {
                let who = [l["program"].as_str(), l["key_name"].as_str()].into_iter().flatten().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(", ");
                let tokens = l["written"].as_u64().map(|w| format!(", {w} tokens written")).unwrap_or_default();
                let why = l["why"].as_str().map(|w| format!(": {w}")).unwrap_or_default();
                println!(
                    "  {:>8} ago  {:<28} {} {} · {}{tokens}{why}",
                    ago(seconds_since(l["at"].as_i64().unwrap_or(0))),
                    if who.is_empty() { "a program without a key".to_string() } else { who },
                    l["what"].as_str().unwrap_or("?"),
                    l["model"].as_str().unwrap_or(""),
                    l["state"].as_str().unwrap_or("?"),
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_told_from_a_models_name() {
        for address in ["https://example.org/m.gguf", "example.org/m.gguf", "huggingface.co/unsloth/Qwen3-GGUF", "hf.co/a/b/resolve/main/c.gguf"] {
            assert!(is_address(address), "{address}");
        }
        for name in ["unsloth/Qwen3-8B-GGUF", "org.name/model"] {
            assert!(!is_address(name), "{name}");
        }
    }

    #[test]
    fn a_sets_values_are_read_as_written() {
        assert_eq!(value_of("top-k=20").unwrap(), ("top_k".into(), json!(20)));
        assert_eq!(value_of("Temperature = 0.2").unwrap(), ("temperature".into(), json!(0.2)));
        assert_eq!(value_of("min-p=default").unwrap(), ("min_p".into(), Value::Null));
        assert!(value_of("top-k=0.5").is_err() && value_of("seed=1").is_err() && value_of("0.2").is_err());
    }
}
