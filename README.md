# Demido Studio

A local-first, open-source AI harness that makes small models behave.

![Demido's desktop with two windows side by side: a conversation that worked through a list of tasks, and an inbox with a newsletter open](docs/pictures/desktop.webp)

Demido runs language models on your own computer and gives them what small models need to be useful: a short
question first (does this need a tool, and which) before any tool is used, plans walked one task at a time, what they
write checked and mended (a tool request, a chart), and rules in code where a small model would guess. It also works
with models elsewhere (Anthropic, Gemini, OpenRouter, Claude Code, OpenCode), with your own keys and a limit you set.

**Status: pre-alpha.** Most of it is built and runs, and much of it has been tried with real models on one Linux
computer (an RTX 3060 with Qwen3 0.6B, 1.7B and 4B and Granite 3.3 2B). No release has been published yet. Where
something was not tried with the real service (a real mailbox, a real provider key, a phone), `docs/DECISIONS.md`
says so on its line, and `docs/TODO.md` lists what is left.

## What it does

**Models on this computer.** Demido installs the model runtime (llama.cpp's server, the build that suits your
graphics card), finds models on Hugging Face, recommends the quantization that fits, downloads it checked, and loads
and unloads models as work needs them. A model of experts larger than the card runs with its experts kept in the
computer's memory. Each model is tried on its use of tools after it is downloaded, and models are recommended by what Demido
measured here.

**Sessions.** Conversations kept by the core, the same in the window and on the command line. A model can read the
clock, calculate, split work into tasks you see ticked off, show a plan for your yes, do copying work on a fresh
context (and hand it to a faster model when a trial says it does as well), write charts (Mermaid, drawn by the core as pictures that run nothing), and read pictures
when it can see. Long conversations are made shorter without losing anything. Sessions are found by title, tag and
group, and named and tagged by a model.

**Reaching outside, with permission.** Give a session a folder and its model reads and changes files there and runs
programs there, and nowhere else: inside a sandbox (bubblewrap on Linux, Seatbelt on macOS, a user of its own on
Windows), and everything it changed can be undone.
It can search the internet and read pages (several sources, tried in turn, with or without a key), and drive a
browser of its own. Each session has a level that says what it may do without asking; text from outside is given to
the model as data, not as instructions.

**Models elsewhere.** Anthropic, Gemini and OpenRouter keys kept in your system's keyring; what each answer costs is
counted, with limits for the month, per provider and per answer. Claude Code and OpenCode run inside Demido, in
copies it downloads for itself (never ones installed on the system), signed in with your own account; what they do
is shown and their questions are put to you.

**Around it.** Voice mode, reading answers aloud and dictation, all on this computer. Email (IMAP, POP3 and SMTP,
Gmail by app password): conversations, mail shown as it was made without letting it call home, snooze, undo, sending
later, people, folders and rules. WhatsApp, Telegram and Discord with your own account or a bot, with a model beside
the chat that drafts and improves what you write. Markets: live prices, Demido's own chart and indicators, a
Pine-compatible engine with strategies and backtesting on downloaded history, alerts and layouts. Files and an
Obsidian-compatible vault with its graph. Schedules and monitors that run with nobody there. Characters. Tools other
people write (WebAssembly packages checked against their publisher's signature, MCP servers, skills).

**The window.** A desktop with an AI at its centre: everything is a window you can move, resize and pin, over a home
screen and a wallpaper of your own. Demido is one key away wherever you are, by keyboard or by voice, shows what it is
doing, and arranges windows when you ask. One search goes through all of it. There are three layouts, themes, an app
launcher and a dock with pages; a model can make apps for you and change Demido's own window, each with Undo. It is a
web app served by the core, so it works in a browser, from another computer when you let it, and in the desktop app.

![The home screen: the date, one box to search or to ask Demido, what needs you, and what to go on with](docs/pictures/home.webp)

![Markets, in the dark theme: a chart of Bitcoin in euros with an average, a watchlist and alerts](docs/pictures/markets.webp)

The people, the mail and the chats in these pictures are made up.

## Install it

There is no release yet. When there is, [Installing](docs/INSTALL.md) says which file to take, how to get past the warnings Windows and macOS
give about a program without a paid certificate, and how to remove it again. [The guide](docs/GUIDE.md) says what is where.

## Run it from the source

You need Rust (the version in `rust-toolchain.toml`; rustup installs it), Node.js (the version in `.node-version`),
pnpm, cmake, a C and C++ compiler and libclang. [What to install on each system](docs/INSTALL.md#from-the-source).

```bash
pnpm install
```

```bash
pnpm core:serve
```

That builds the window and starts the server on <http://127.0.0.1:7341>. Then, in another terminal:

```bash
cargo run --manifest-path core/Cargo.toml -- open
```

The window opens in your browser, signed in, on "Getting started": one button installs the model runtime that suits
your computer and downloads a first model chosen for it (Models › Discover finds others). In a terminal the same is:

```bash
cargo run --manifest-path core/Cargo.toml -- setup
```

Everything is also on the command line (`demido --help`; see `core/README.md`), for example:

```bash
cargo run --manifest-path core/Cargo.toml -- ask "What is 18% of 2,340?"
```

The desktop app (`apps/desktop`, Tauri 2: a window and a tray, with the core inside) is built into installers by the
release workflow; `core/dev/desktop-trial.sh` shows how to run a development build of it.

## Work on the window

```bash
pnpm core:dev
```

That starts a throw-away core for the window to talk to: a home of its own (`core/target/scratch-home`, deleted to start
over), a port of its own, nothing of a Demido you use. In another terminal:

```bash
pnpm app:dev
```

The window at <http://127.0.0.1:5173> then follows every change to `apps/web`. Open it with the link the first terminal
prints: it signs the browser in.

## See the brand kit

```bash
pnpm brand:serve
```

Then open <http://127.0.0.1:4173/kit/>, or open `brand/kit/index.html` straight from disk. Rebuild after editing
tokens, components or sections with `node brand/build.mjs`.

## What is here

| Path | What |
|---|---|
| `docs/INSTALL.md`, `docs/GUIDE.md` | For the people who use Demido: installing it, and using it. |
| `CHANGELOG.md`, `SECURITY.md`, `CONTRIBUTING.md` | What is new; reporting a security problem; taking part. |
| `docs/BRIEF.md` | What Demido Studio is meant to be. |
| `docs/DECISIONS.md` | Every decision, its reason and its status, including what is not built or not tried. |
| `docs/TODO.md` | The work list and the owner's standing rules for it. |
| `docs/PLAN.md` | The order of work. |
| `docs/IDEAS.md` | Ideas and pushback, logged as they come up. |
| `docs/LATER.md` | Plans set aside to try later, written out far enough to pick up cold. |
| `docs/research/` | The research and measurements behind the decisions. |
| `core/` | The core, in Rust: the server and the command line. See `core/README.md`. |
| `core/dev/` | Trials and recipes that run real models and scratch servers, to measure and try things. |
| `apps/web/` | The window (React), served by the core. |
| `apps/desktop/` | The desktop app (Tauri 2). |
| `brand/` | The brand kit: logo, tokens, fonts, reference components, voice. |
| `tools/` | The interface tools are written to (`wit/`) and one tool of Demido's own, as a package. |
| `scripts/` | Putting a release together and trying it; checking every dependency's licence and known flaws. |
| `.github/workflows/` | The checks on every change, and the release builds. |

## Checks

Every change is checked on Linux, Windows and macOS. The same checks here:

```bash
cargo fmt --manifest-path core/Cargo.toml --all --check
```

```bash
cargo clippy --manifest-path core/Cargo.toml --workspace --all-targets -- -D warnings
```

```bash
cargo test --manifest-path core/Cargo.toml --workspace
```

```bash
pnpm app:typecheck && pnpm app:test && pnpm app:build
```

```bash
pnpm licences
```

## Releases

Pushing a version tag builds Demido Studio for Linux, Windows and macOS (x64 and arm64 each), installs and opens every
file once on machines of GitHub's, signs the updates, and publishes the release with all its files and their checksums:
an archive of the server, the command line and the window, and the desktop app's installers (.deb, .rpm and .AppImage, a
setup .exe, a .dmg).

```bash
git tag v0.1.0
```

```bash
git push origin v0.1.0
```

The version comes from the tag; a tag with a hyphen (`v0.1.0-alpha.1`) becomes a pre-release.

**To write the release's text yourself**, first save a release for the tag on GitHub with "Save draft", then push the tag.
The draft keeps its title and text, gets its files, and is published. Do not press "Publish release" yourself: the page
would be public without its files until the build ends, about two hours later. If it happened, let the run finish: it
adds them.

**To try all of it without publishing**, start the "Release" workflow by hand on GitHub ("Run workflow"). The files, and
a picture of each app's window, stay with the run for 14 days.

**When a run stops halfway**, use "Re-run failed jobs": a half-filled draft is put right. The files of a release that is
out are never replaced; a mistake in them is put right in a new version.

**To check a file you downloaded**, compare it with `SHA256SUMS.txt`, or ask GitHub whether this workflow made it:

```bash
gh attestation verify demido-studio-0.1.0-linux-x64.tar.gz --repo elpideus/demido-studio
```

The programs are not signed for Windows or macOS.

### Once, before the first release

A release stops at its start, before anything is built, until the owner has set up the key that updates are signed with.

1. Make the key, with a password, outside this folder. Keep both files and the password somewhere safe, and a copy
   somewhere else: without the private half no installed Demido can ever be updated again, and whoever has it can send
   updates to all of them.

   ```bash
   cd apps/desktop && pnpm tauri signer generate --write-keys ~/demido-update.key
   ```

2. On GitHub, Settings, "Secrets and variables", Actions, Variables, "New repository variable": `DEMIDO_UPDATE_KEY`, with
   the one line of `demido-update.key.pub`.
3. Settings, Environments, "New environment": `release`. Under "Deployment branches and tags" choose "Selected branches
   and tags" and add a rule for tags, `v*`, so that nothing but a version tag reaches the key. With "Required reviewers"
   set to yourself, GitHub asks you before the key is used: twice in a release, at its start and before the signing.
4. In that environment, "Add environment secret", twice: `TAURI_SIGNING_PRIVATE_KEY` with the one line of
   `demido-update.key`, and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` with the password. Not as secrets of the repository:
   those are given to every job that asks for them.

## Licence

GPL-3.0-or-later. See `LICENSE`. Bundled fonts and icons keep their own licences (`brand/fonts`, `brand/icons/ui`).

The Demido name and logo are the owner's, and the GPL does not cover them. How others may use them is in
`brand/NAME-AND-LOGO.md`.
