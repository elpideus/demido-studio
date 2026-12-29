//! `demido own-servers`: the person's own model servers on the command line (LM Studio, Ollama, llama.cpp, vLLM), through
//! the running server, or on the files when none runs.

use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use clap::Subcommand;
use demido_core::api::Core;
use demido_core::paths::Paths;
use demido_core::providers::own::{NewOwnServer, OwnModelChange, OwnServerChange};
use serde_json::{Value, json};

use crate::{Server, ago, read_hidden};

#[derive(Subcommand)]
pub(crate) enum OwnServersCommand {
    /// Your model servers and their models. The same as `demido own-servers`.
    List {
        /// Print JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Add a model server: LM Studio, Ollama, llama.cpp's server, vLLM, or another that is asked the way OpenAI's API is.
    /// It must be running: demido own-servers add 127.0.0.1:1234
    Add {
        /// Its address, as you have it: with or without http://, /v1 or a / at its end.
        address: String,
        /// Your name for it. Left out: its program's.
        #[arg(long)]
        name: Option<String>,
        /// It wants a key. The key is asked for without being shown, or read from a pipe.
        #[arg(long)]
        key: bool,
        /// Send the key though what goes to this address is not encrypted, over the internet.
        #[arg(long)]
        unencrypted_ok: bool,
    },
    /// Change a server's name, address or key. Its models keep the names they have in Demido.
    Change {
        /// Its name, or its id.
        server: String,
        /// Another name.
        #[arg(long = "rename", value_name = "NAME")]
        rename: Option<String>,
        /// Another address.
        #[arg(long)]
        address: Option<String>,
        /// Another key, asked for without being shown, or read from a pipe.
        #[arg(long, conflicts_with = "no_key")]
        key: bool,
        /// It needs no key any more: the one Demido keeps is deleted.
        #[arg(long)]
        no_key: bool,
        /// Send the key though what goes to this address is not encrypted, over the internet.
        #[arg(long)]
        unencrypted_ok: bool,
    },
    /// Ask a server for its models again.
    Look {
        /// Its name, or its id.
        server: String,
    },
    /// Offer one of a server's models in sessions or not, and say of it what the server does not.
    Model {
        /// The server's name, or its id.
        server: String,
        /// The model's name at the server, as `demido own-servers` shows it.
        model: String,
        /// on: sessions may use it. off: they may not.
        #[arg(long, value_name = "on|off")]
        offer: Option<String>,
        /// How many tokens the server gives a conversation with it. 0: as the server says.
        #[arg(long)]
        context: Option<u64>,
        /// Whether it takes pictures: yes, no, or ask (as the server says).
        #[arg(long, value_name = "yes|no|ask")]
        pictures: Option<String>,
        /// Whether it thinks before it answers: yes, no, or ask (as the server says).
        #[arg(long, value_name = "yes|no|ask")]
        thinks: Option<String>,
    },
    /// Remove a server from Demido, with its key. Nothing changes at the server.
    Remove {
        /// Its name, or its id.
        server: String,
    },
}

/// Looking at a server may take a while: one that sleeps, one with a long list.
const PATIENCE: Duration = Duration::from_secs(90);

pub(crate) async fn run(paths: &Paths, command: OwnServersCommand) -> Result<()> {
    let server = Server::find(paths);
    // With a server running, go through it: it keeps what it read of the keys in memory.
    let core = if server.is_none() { Some(Core::open(paths)?) } else { None };
    if let Some(c) = &core
        && !matches!(command, OwnServersCommand::Model { .. })
        && c.providers.vault().is_locked()
    {
        c.providers.vault().unlock(&read_hidden("The keys are locked. Their passphrase: ")?)?;
    }
    let own = core.as_ref().map(|c| c.providers.own());
    let all = async || -> Result<Vec<Value>> {
        let list = match (&server, own) {
            (Some(s), _) => s.get("/api/v1/own-servers")?,
            (None, Some(own)) => serde_json::to_value(own.list()?)?,
            _ => unreachable!(),
        };
        Ok(list.as_array().cloned().unwrap_or_default())
    };
    match command {
        OwnServersCommand::List { json } => {
            // With no server running nobody has looked at them yet.
            if let Some(own) = own {
                for s in own.list()? {
                    own.look(&s.id).await?;
                }
            }
            let list = all().await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&list)?);
                return Ok(());
            }
            if list.is_empty() {
                println!("You have no model server of your own in Demido. Add one while it runs: demido own-servers add 127.0.0.1:1234");
                println!("LM Studio is at port 1234, Ollama at 11434, llama.cpp's server at 8080, vLLM at 8000, unless you set another.");
            }
            for (n, s) in list.iter().enumerate() {
                if n > 0 {
                    println!();
                }
                print_server(s);
            }
        }
        OwnServersCommand::Add { address, name, key, unencrypted_ok } => {
            let key = if key { Some(ask_key(&server, own, &address, unencrypted_ok).await?) } else { None };
            let added = match (&server, own) {
                (Some(s), _) => s.send_patiently("POST", "/api/v1/own-servers", Some(&json!({ "address": address, "name": name, "key": key, "unencrypted_ok": unencrypted_ok })), PATIENCE)?,
                (None, Some(own)) => serde_json::to_value(own.add(NewOwnServer { name, address, key, unencrypted_ok }).await?)?,
                _ => unreachable!(),
            };
            println!("Added:");
            print_server(&added);
        }
        OwnServersCommand::Change { server: named, rename, address, key, no_key, unencrypted_ok } => {
            if rename.is_none() && address.is_none() && !key && !no_key {
                bail!("Say what to change: --rename, --address, --key or --no-key.");
            }
            let list = all().await?;
            let found = find(&list, &named)?;
            let id = text(&found["id"]);
            let key = match (key, no_key) {
                (true, _) => Some(ask_key(&server, own, address.as_deref().unwrap_or(text(&found["address"])), unencrypted_ok).await?),
                (_, true) => Some(String::new()),
                _ => None,
            };
            let changed = match (&server, own) {
                (Some(s), _) => {
                    let mut change = json!({ "unencrypted_ok": unencrypted_ok });
                    for (what, to) in [("name", rename), ("address", address), ("key", key)] {
                        if let Some(to) = to {
                            change[what] = json!(to);
                        }
                    }
                    s.send_patiently("PATCH", &format!("/api/v1/own-servers/{id}"), Some(&change), PATIENCE)?
                }
                (None, Some(own)) => serde_json::to_value(own.change(id, OwnServerChange { name: rename, address, key, unencrypted_ok }).await?)?,
                _ => unreachable!(),
            };
            println!("Changed:");
            print_server(&changed);
        }
        OwnServersCommand::Look { server: named } => {
            let list = all().await?;
            let id = text(&find(&list, &named)?["id"]);
            let now = match (&server, own) {
                (Some(s), _) => s.send_patiently("POST", &format!("/api/v1/own-servers/{id}/look"), None, PATIENCE)?,
                (None, Some(own)) => serde_json::to_value(own.look(id).await?)?,
                _ => unreachable!(),
            };
            print_server(&now);
        }
        OwnServersCommand::Model { server: named, model, offer, context, pictures, thinks } => {
            if offer.is_none() && context.is_none() && pictures.is_none() && thinks.is_none() {
                bail!("Say what to change: --offer, --context, --pictures or --thinks.");
            }
            let list = all().await?;
            let found = find(&list, &named)?;
            // Its name in a session is taken as well.
            let known = found["models"].as_array().into_iter().flatten().find(|m| m["name"] == *model || m["facts"]["id"] == *model);
            let known = known.ok_or_else(|| anyhow!("{} has no model called \"{model}\". `demido own-servers` lists them.", text(&found["name"])))?;
            let chosen = match offer.as_deref() {
                None => None,
                Some("on") => Some(true),
                Some("off") => Some(false),
                Some(_) => bail!("--offer is on or off."),
            };
            // What is not named stays as the person said it before.
            let mut said = known["said"].clone();
            if let Some(n) = context {
                said["context_length"] = if n == 0 { Value::Null } else { json!(n) };
            }
            for (option, field, word) in [("--pictures", "images", pictures), ("--thinks", "thinks", thinks)] {
                match word.as_deref() {
                    None => {}
                    Some("yes") => said[field] = json!(true),
                    Some("no") => said[field] = json!(false),
                    Some("ask") => said[field] = Value::Null,
                    Some(_) => bail!("{option} is yes, no or ask."),
                }
            }
            let (id, name) = (text(&found["id"]), text(&known["name"]));
            let now = match (&server, own) {
                (Some(s), _) => s.send("PUT", &format!("/api/v1/own-servers/{id}/models"), Some(&json!({ "model": name, "chosen": chosen, "said": said })))?,
                (None, Some(own)) => serde_json::to_value(own.change_model(id, OwnModelChange { model: name.into(), chosen, said: Some(serde_json::from_value(said)?) })?)?,
                _ => unreachable!(),
            };
            for m in now["models"].as_array().into_iter().flatten().filter(|m| m["name"] == *name) {
                print_model(m);
            }
        }
        OwnServersCommand::Remove { server: named } => {
            let list = all().await?;
            let found = find(&list, &named)?;
            let id = text(&found["id"]);
            match (&server, own) {
                (Some(s), _) => {
                    s.send("DELETE", &format!("/api/v1/own-servers/{id}"), None)?;
                }
                (None, Some(own)) => {
                    own.remove(id).await?;
                }
                _ => unreachable!(),
            }
            println!(
                "{} is removed from Demido{}. Sessions that used it keep what was said, and need another model.",
                text(&found["name"]),
                if found["key"].is_null() { "" } else { ", with its key" }
            );
        }
    }
    Ok(())
}

/// Asks for a server's key, after saying what becomes of it on its way there.
async fn ask_key(server: &Option<Server>, own: Option<&std::sync::Arc<demido_core::providers::own::Own>>, address: &str, unencrypted_ok: bool) -> Result<String> {
    let leads = match (server, own) {
        (Some(s), _) => s.send("POST", "/api/v1/own-servers/where", Some(&json!({ "address": address })))?,
        (None, Some(own)) => serde_json::to_value(own.where_is(address).await?)?,
        _ => unreachable!(),
    };
    if leads["unencrypted"] == true && !unencrypted_ok {
        bail!(
            "{} is on the internet and is not encrypted: anyone on the way could read the key, and everything said. Use its https address, or add --unencrypted-ok if that is how you want it.",
            text(&leads["address"])
        );
    }
    let key = read_hidden(&format!("The key of {}: ", text(&leads["address"])))?;
    if key.is_empty() {
        bail!("No key was given, so nothing was changed.");
    }
    Ok(key)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// A server by its id, or by its name in any case.
fn find<'a>(list: &'a [Value], named: &str) -> Result<&'a Value> {
    list.iter().find(|s| s["id"] == named).or_else(|| list.iter().find(|s| text(&s["name"]).to_lowercase() == named.to_lowercase())).ok_or_else(|| {
        let names: Vec<&str> = list.iter().map(|s| text(&s["name"])).collect();
        if names.is_empty() { anyhow!("You have no model server of your own in Demido.") } else { anyhow!("You have no server \"{named}\" in Demido. You have: {}.", names.join(", ")) }
    })
}

fn print_server(s: &Value) {
    let place = match text(&s["place"]) {
        "here" => "on this computer",
        "home" => "on your home network",
        _ if s["unencrypted"] == true => "on the internet, not encrypted",
        _ => "on the internet",
    };
    println!("{} ({}): {}, {}, {place}", text(&s["name"]), text(&s["id"]), text(&s["kind_name"]), text(&s["address"]));
    if let Some(key) = s["key"].as_object() {
        let kept = match key["kept_in"].as_str() {
            Some("keyring") => "system keyring",
            Some("locked") => "locked file",
            _ => "file only your user can read",
        };
        println!("  its key ends in …{}, kept in the {kept}", key["ends_with"].as_str().unwrap_or_default());
    }
    if let Some(problem) = s["problem"].as_str() {
        let last = s["looked_at"].as_i64().map(|at| format!(" It last answered {} ago.", ago(((demido_core::now_ms() - at) / 1000).max(0) as u64)));
        println!("  {problem}{}", last.unwrap_or_default());
    }
    let models = s["models"].as_array().map(Vec::as_slice).unwrap_or_default();
    if models.is_empty() {
        println!("  It has no model to talk with yet. Get one there, then: demido own-servers look {}", text(&s["id"]));
    }
    models.iter().for_each(print_model);
}

/// A model: the name a session knows it by, and what is known of it.
fn print_model(m: &Value) {
    let f = &m["facts"];
    let not_known = |what: &str| f["unknown"].as_array().is_some_and(|u| u.iter().any(|w| w == what));
    let has = |list: &str, what: &str| f[list].as_array().is_some_and(|l| l.iter().any(|w| w == what));
    let mut facts = Vec::new();
    match (f["context_length"].as_u64(), m["most_context"].as_u64()) {
        (Some(n), Some(most)) if most > n => facts.push(format!("holds {n} tokens, of {most} it could")),
        (Some(n), _) => facts.push(format!("holds {n} tokens")),
        (None, _) => facts.push("how much it holds is not known".into()),
    }
    if not_known("images") {
        facts.push("pictures not known".into());
    } else if has("takes", "images") {
        facts.push("takes pictures".into());
    }
    if not_known("thinking") {
        facts.push("thinking not known".into());
    } else if f["thinking"].as_array().is_some_and(|t| !t.is_empty()) {
        facts.push("thinks".into());
    }
    if let Some(note) = f["note"].as_str() {
        facts.push(note.to_string());
    }
    if f["chosen"] != true {
        facts.push("not offered in sessions".into());
    }
    println!("  {:<44} {}", text(&f["id"]), facts.join("; "));
}
