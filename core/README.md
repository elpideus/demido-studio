# Demido Studio, the core

Everything that is not a window: storage, settings, the log of what happened, reading the computer's
hardware, and the one API every client talks to. Written in Rust.

**Status: before its first release.** Everything the window shows comes from it.
The table below is the core of the command line; `demido --help` lists every command, and `demido <command> --help` says
what each takes.

## Run it

```bash
cargo run --manifest-path core/Cargo.toml -- serve --ui-dir apps/web/dist
```

Build the web UI first (`pnpm app:build`), or leave `--ui-dir` out to get the API alone.
Then, in another terminal:

```bash
cargo run --manifest-path core/Cargo.toml -- open
```

That opens the UI in your browser, signed in. The Setup screen now shows this computer as the core reads it.

## The command line

| Command | What it does |
|---|---|
| `demido serve` | Runs the server. `--listen 127.0.0.1:7341`, `--ui-dir <folder>`. |
| `demido status` | Says whether a server is running, and where; when none is, why the last one ended. `--json`. |
| `demido log` | The end of the server's log and why it did not start, without keys. Needs no server. `--lines <n>`, `--json`. |
| `demido restart` · `stop [--when-idle]` | Starts the server again as it was started, once nothing is being answered; or stops it. |
| `demido update` | Installs a newer version, tried first (DECISIONS F41). `--check` only looks; `--back` goes back to the version before; `--without-waiting` does not let an answer finish. |
| `demido system` | This computer: processor, memory, graphics cards, and which model runtime suits it. `--json`. |
| `demido settings list` | Every setting with its value. Also `get <id>`, `set <id> <value>`, `reset <id>`. |
| `demido events` | The log of what happened. `--after <n>`, `--limit <n>`, `--json`. |
| `demido ask <question>` | Asks a model and prints its answer as it is written. `--session <id>` goes on in a session; `--model <id>` picks the model for a new one; `--think` and `--no-think` turn thinking on and off for the session; `--plan` has the model list the steps first and do them one at a time, as tasks; `--folder <path>` gives the session the one folder the model may read and change files in (`.` for where you are); `--level cautious|balanced|smart|autonomous` sets how much it may do without asking, and when it asks, you answer at the terminal. With a folder the model can also run programs there, shut in a sandbox where this computer has one; every level but Autonomous asks before each program. The tools the model uses and the tasks are printed as they happen. Ctrl+C stops the answer. Needs a running server. |
| `demido sessions` | The conversations kept on this computer. `show <id>` prints one, with how full the model is; `shorten <id>` replaces the older part with a short account for the model (the messages stay); `undo <id> [change]` puts a file back as it was before a model changed it; `delete <id>` removes one. `search <words>` finds them by title, tag and group (`--inside` reads what was said too); `rename`, `tag <id> <tags>`, `name <id>` (a model names and tags it; `--older` does every one it has not) and `group <id> <name>`; `groups` lists your groups. `--tag` and `--group` narrow the list. |
| `demido chart <file>` | Draws a chart written in Mermaid in the terminal, or with `--svg <file>` as a picture (`--dark` for a dark page). `-` reads what is piped in; of a Markdown file, its first chart. |
| `demido models` | The models in Demido's folder and what each is doing. `load <id>` loads one and waits until it is ready; `unload <id>` ends its process and frees its memory. Loading needs a running server. |
| `demido models search <words>` · `show <owner/name>` · `download <owner/name or address> [quant] [--vision <kind>]` | Searching Hugging Face, or with `--from modelscope` ModelScope, for models the runtime runs, a model's files with the one recommended for this computer, and downloading it into the models folder, checked; `--vision Q8_0` takes that vision part of several in place of the one in half precision. `look <address>` says what is at any address before it is taken; one on this computer or its own network needs `--own-network`. Needs a running server. |
| `demido models downloads` · `pause` · `resume` · `put <name> now\|first\|up\|down\|last` · `remove` | The downloads in their order, and changing them (H14). `demido models newer [--look \| --take <id> \| --skip <id>]`: newer versions of what was downloaded (H15). Needs a running server. |
| `demido models move <id…> --to <folder>` | Moves models to another folder or disk, each whole or not at all (K43). `sets <id>` lists its saved sets of settings, with `add`, `show`, `change`, `use`, `rename` and `delete` (K44). `first [id]` says or chooses which model new sessions begin with. |
| `demido models give` · `on [--beyond]` · `off` · `key <name>` · `take-back <name>` · `log` | The models on this computer for other programs, at `/v1` of Demido's address with a key for each (C31), and who asked for what, never the words. |
| `demido models sight <id> [--lend \| --decline \| --try \| --take-away] [--fresh]` | Whether a model sees (DECISIONS L37). For one that cannot: the model it was made from and the vision part made for that model, with its size; `--lend` downloads it, gives it to the model and tries it on six drawn pictures (taken away again if the model does not see with it), `--decline` says no to it, `--take-away` takes a lent part away. For one that sees, `--try` tries it on the six pictures and keeps its score. Needs a running server. |
| `demido models seers` | The models on this computer that would describe a picture for a model that cannot see, the best first, and the one chosen in Settings; with none, the model Demido suggests downloading. Needs a running server. |
| `demido setup` | A first run (DECISIONS F31): installs the runtime this computer suits and downloads a first model chosen for it, whichever is missing; asks once (`--yes` does not). Needs a running server. |
| `demido runtime` | The program that runs models: what is installed. `available` asks its publisher what suits this computer; `install [id]` downloads, checks, unpacks and tries one; `check <id>` tries an installed one again; `stop`; `remove <id>`. |
| `demido open` | Opens the web UI in your browser, signed in. `--print` only prints the link. |

With a server running, the command line asks the server. Without one, it works on the files directly.

## What is in it

The first lines of each file say what it does and why. All of these are in `crates/demido-core/src/`:

| Part | Files |
|---|---|
| **The ground** | `paths.rs` where files are kept (`DEMIDO_HOME` overrides it) · `db.rs` the one SQLite file and its numbered migrations · `files.rs` writing a file whole · `events.rs` the log and its live stream · `settings.rs` every setting: add one here and it appears everywhere · `vault.rs` keys and passwords · `kept.rs` an answer kept a few seconds · `log.rs` the server's log, and what is taken out of it before it is shown |
| **The server** | `api.rs` the API, its guard, its description · `ui.rs` the window's files · `auth.rs`, `signin.rs` who may come in · `listening.rs`, `certificates.rs`, `remote.rs` use from elsewhere · `startup.rs` starting with the computer · `api/stop.rs` why it stops · `updates.rs` a newer version; `updates/change.rs` putting it in place and the way back, `updates/watch.rs` following it until it answers |
| **The computer** | `system.rs` the hardware and what suits it · `desktop.rs`, `wallpaper.rs`, `themes.rs` how it looks · `spawn.rs` starting programs |
| **Models** | `runtime/` llama.cpp, downloaded and checked · `engine/` running models, and what is learned of each · `hub.rs` finding and downloading them · `providers.rs` models elsewhere, with the person's key · `programs.rs` Claude Code and OpenCode · `sight.rs` pictures for a model that does not see · `voice.rs` |
| **Conversations** | `sessions.rs` what was said · `chat.rs` a turn, from what was said to the answer; `chat/turn.rs` what comes before the answer; `chat/agents.rs` work given to other models · `characters.rs` · `schedules.rs` work done with nobody there · `charts.rs` |
| **What models can do** | `tools.rs` and `tools/` · `permissions.rs` when the person is asked, decided by rules, never by a model · `sandbox.rs` programs shut in (Linux, macOS, Windows) · `checkpoint.rs` putting a folder back · `obeyed.rs` files other programs obey · `folder.rs`, `beneath.rs` a session's folder and nothing outside it · `web.rs` reading the internet · `browser/` · `servers.rs` · `packages/` tools by others · `apps.rs`, `adapt.rs` apps and changes to the window |
| **Files and notes** | `places.rs` the folders of the Files window · `vaults.rs` Markdown vaults, as Obsidian's |
| **Mail, chats, markets** | `email/` · `linked/` the person's own accounts · `bots/` · `markets/` |

`crates/demido/src/main.rs` is the `demido` program. `helpers/whatsapp` is a program of its own that keeps WhatsApp's connection.

The API describes itself at `/api/v1/openapi.json`.

## Check the runtime's own behaviour

Demido leans on how llama.cpp's server loads, unloads and fits models. This is how that was checked, and how
to check it again when the runtime changes (about a minute; needs an installed runtime and two models):

```bash
python3 core/dev/router-trial.py
```

Four more scripts measure how to word things for small models, and what words cannot do (the last one: a file that forges a turn of the conversation). Their results are in research note 13, and
they can be run again when a model or the runtime changes. They use the models on this computer and
download nothing. `TRIAL_MODELS=4` takes the four smallest models in the folder instead of two:

```bash
python3 core/dev/tool-call-trial.py
```

```bash
python3 core/dev/tool-turn-trial.py
```

```bash
python3 core/dev/forged-turn-trial.py
```

```bash
python3 core/dev/account-trial.py
```

Two trials go through the whole program instead, with `demido ask`, in a scratch data folder and on a port
of their own (they need a build, and the real models). The first asks real sites and search services, about forty requests.
The second serves two pages from this computer that give the model orders, and says at the end whether
any file changed and what the site was asked for:

```bash
core/dev/web-trial.sh
```

```bash
core/dev/page-orders-trial.sh
```

## Test it

```bash
cargo test --manifest-path core/Cargo.toml
```

## What it does not do

What was left out, and why, stands in `docs/DECISIONS.md` beside each subject. Windows and macOS are tested by the checks on
GitHub, on machines without a graphics card; no real Mac has run it yet.
