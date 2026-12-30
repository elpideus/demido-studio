# Work list: items 6, 8, 9, 7, 5, 10

The owner's direction, 2026-11-23: do plan items 6, 8, 9, 7, 5 and 10, in that order, while they are away.
Skip what needs them, and do the most that can be done without them. Each box is checked when it is done,
in the same commit as the work. The plan's table (`docs/PLAN.md`, "What is left, piece by piece") says what
each item is; DECISIONS says what is already decided for it.

How each item goes: research first where nothing is researched yet (a note in `docs/research/`), the
decisions written down in DECISIONS, then built and tested, and what is not built or not tried said so.
Marked **(needs you)**: skipped, and left for the owner.

## What is left before 0.1.0 (written 2026-12-29)

This page said that everything was built. The items below are, but going through Demido as a person would, beside the
programs it is compared with, showed what a first release still lacks. Each is taken off this list when it is done:

- **The interface**: every screen in the one look (Sessions and Settings are done), everything in it found by one search,
  and a model able to open and arrange windows.
- **Each app beside the real one**: chats, mail, markets, notes, files and the browser compared with the programs people know,
  and what is missing built. An ad blocker for the browser.
- **Models**: one on a server of the person's own; one that loads holds up no other; stopping while one loads.
- **Schedules** that do anything a person can ask for, and background work that never ends in silence.
- **Tools**: servers reached over the network (MCP), and the parts of a skill or a package that are not read yet.
- **Safety and repair**: a way back from an update, a plain reason when Demido does not start, the smaller gaps of signing in,
  a check for known flaws in what it is built with on every change, and a security review of the whole.
- **Windows and macOS**: installing, updating and removing on a real Windows; a Mac's permissions for the microphone and the camera.
- **The release itself**: every download installed and opened once, the notices of what Demido is built with, and the public documents.

## What a first release needs from you (written 2026-12-21)

These four are yours, in this order:

1. **The key updates are signed with** (F11, F21, R17, R18): you make it, with a password, and give GitHub its two halves:
   the public one as the repository variable `DEMIDO_UPDATE_KEY`, the private one and its password as the secrets of an
   environment called `release`. The steps are in the README, "Once, before the first release". Without it a release does
   not begin. A minisign key of the project's (C7) also signs Demido's own list of tools (C19).
2. **Signing the Windows and macOS builds** (R7): it costs money every year; without it Windows warns, and stops it
   altogether where Smart App Control is on, and macOS opens it only after "Open Anyway" in its settings
   (`docs/INSTALL.md`). You said "not now" on 2026-12-04; a first release can go out without it, with a line saying so.
3. **A last look on your own desktop**: the desktop app on your computer, and a first run there (Getting started, F31).
4. **The version tag**: `git tag v0.1.0` and pushing it starts the release workflow, which builds, tries, signs and publishes
   the release. To write its text yourself, save a draft for the tag first (R20). Nothing does this but you.

## How to work (the owner's standing rules)

- Technical decisions are made here. Research first where nothing is researched yet (the next note in `docs/research/`); decisions go in `docs/DECISIONS.md`, progress in `docs/PLAN.md`, ideas in `docs/IDEAS.md`. Say plainly what is not built and what is not tried; never claim more than was tried.
- Never look at previous Demido Studio versions: never clone, read, search or reference the folder `/mnt/Storage/Development/Demido Studio Project - OLD - DO NOT READ OR EVEN OPEN/` or the repositories `elpideus/demido-studio-fourth` and `-third`. When unsure whether something is an old version, ask.
- GPL-3.0-or-later: every dependency must fit (`node scripts/check-licences.mjs`); a new licence name is read before it is added there, with the reason.
- Nothing irreversible and nothing that costs money without the owner: while they are away, skip it and report it.
- One session leads (the owner, 2026-12-29): it hands out work to at most five helpers at a time, never two on the same files, reads every change and sees it work, and is the only one that commits. No Workflow tool.
- Every commit signed (SSH; `git log --format=%G?` shows G) and ending with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`; committed and pushed to main as each piece is done and checked. Never a version tag or a release.
- Downloads the work needs are allowed: official sources, cached, few requests.
- Never the owner's API keys, passwords or tokens, never their phone or its PIN; Demido never reads, keeps or passes on Claude Code's or OpenCode's login.
- Before each piece is committed: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` (in `core/`), `pnpm app:typecheck`, `pnpm app:test`, `pnpm app:build`, the licence check, `node scripts/check-flaws.mjs`.
- The owner's server on 127.0.0.1:7341 runs on their real data in `~/.local/share/demido`, and they use it: disturb neither. Restart it only on a new build, after checking nothing is answering (`sqlite3 -readonly ~/.local/share/demido/demido.db "SELECT count(*) FROM messages WHERE state='answering';"`): kill the pid from `pgrep -x demido` after checking its `/proc/<pid>/cmdline` and that `DEMIDO_HOME` is unset in its environment, then start it from the repository's root with `env -u DEMIDO_HOME setsid nohup core/target/debug/demido serve --ui-dir apps/web/dist > <scratchpad>/server-7341.log 2>&1 < /dev/null &`. Keep a copy of `demido.db` before a new migration.
- Trials on scratch servers on port 7398 or 7399, with `DEMIDO_VAULT=file` (the recipes are in `core/dev/`); a sign-in link with `DEMIDO_HOME=<home> DEMIDO_VAULT=file core/target/debug/demido open --print` (60 s). Never "delete model" on a home whose `models` is linked to the real folder. A scratch home has the internet tools on: test words with nothing personal in them.
- Before a trial on the graphics card or many processor threads, check `nvidia-smi`: while a game or another program holds the card, no model or voice trials; work that needs neither.
- What only Windows or macOS can try goes on a branch (`gh workflow run Checks --ref <branch>`), merged to main once green. Windows code is type-checked and linted here with `cargo xwin check|clippy --target x86_64-pc-windows-msvc`.
- The memory files (`demido-local-test-setup.md` and the rest) say what is installed here and how not to break it.

## Item 6: search services that need a key

- [x] Research the search services that need a key: Brave Search's API first, and the others worth having (what each costs, its free use, its terms, what may be kept of its results). A research note.
- [x] Decide where they go in the ladder of sources (DECISIONS N6) and write it down.
- [x] Build: a key for each service kept in the vault (U), added from the window and from `demido keys`; a keyed service asked first when it has a key; what it costs shown, as for providers.
- [x] Test against a stand-in that answers as the service's documentation shows (as `core/dev/providers-stand-in.py` does for providers). No real request.
- [ ] **(needs you)** The first real search with a key: your key, and maybe money. *(2026-12-04: not now.)*

## Item 8: the browser a model drives

- [x] Research: which browser is driven and how (a Chromium of Demido's own over its debugging protocol, or the system's), its licence; a profile of its own that holds none of the person's sign-ins; what the model is shown (text, the page's structure, a picture); what it may do (follow, click, type, fill a form) and at which permission level; how a page's text is kept from giving the model orders. A research note.
- [x] Decide and write it down (a section of DECISIONS of its own).
- [x] Build the browser tool: open a page, read it after its scripts have run, follow links; clicking and typing under the permission levels; what the model saw shown in the window.
- [x] Pages that only show their text after running scripts: reading from the internet (N) falls back to the browser when a page has no text of its own.
- [x] Tests, with pages served on this computer (as `core/dev/page-frame-trial/`).
- [x] The way out that stays open in a page a model gave: WebRTC (DECISIONS Q15, IDEAS 142). Measure what can shut it; build it where the webview allows (it may wait for item 10's shell).
- [x] **(needs you)** Anything in the person's own logged-in accounts. *(2026-12-04: a model asks the person to sign in when a site needs it, or uses the sign-ins without asking when told so: DECISIONS Z19.)*

## Item 9: voice, email, messaging, markets

Voice:
- [x] Reading an answer aloud in a session (a speaker on each answer), with voice mode's engine. *(Built 2026-11-24, tried 2026-12-05: V11.)*
- [x] Dictation in the message box (the microphone button), with voice mode's engine. *(Built 2026-11-24, tried 2026-12-05: V11.)*
- [x] Demido's voice a frame at a time (IDEAS 146): Pocket TTS's parts driven through `ort`, checked against sherpa-onnx's own sound, so the first sound comes sooner. *(Built 2026-12-10: V14, V15, research note 50; the first sound of a sentence after 0.08 s, not 1 s.)*
- [ ] **(needs you)** The second try with your own voice, and V9 (1.5 s more silence for an unsure judgement) to confirm. *(2026-12-04: will do.)*
- [x] **(needs you)** What a voice interruption does to a running task (IDEAS 42). *(Answered 2026-12-04: DECISIONS L25.)*

Email:
- [x] Build Gmail by app password (DECISIONS Y1, research note 26): the preset, the password kept in the vault, reading by IMAP, sending by SMTP, and the email screen in the window made real. What other people write is data; sending asks first and cannot be undone.
- [x] Test against a mail server stand-in on this computer. No real mailbox.
- [ ] **(needs you)** A real mailbox and its app password. *(2026-12-04: will do.)*

Messaging (WhatsApp, Telegram, Discord):
- [x] Finish the research owed (DECISIONS G7 started it): the libraries and their licences, the services' terms, what each risks for the account. A research note.
- [x] Build what needs no phone and no account: the screens made real over a store of chats; Telegram and Discord bots (G4) tested against stand-ins.
- [ ] **(needs you)** Linking WhatsApp or Telegram as you (codes on your phone; never your phone or its PIN), and making a Discord bot of your own. *(WhatsApp and Telegram linked; the Discord bot: will do, 2026-12-04.)*

Markets:
- [x] Research price feeds (DECISIONS M7: public exchange feeds first; what there is for stocks and currencies) and the chart (M9: Lightweight Charts, Apache-2.0 with its attribution, or Demido's own). A research note.
- [x] Build the real Markets screen: Demido's own chart, the indicators worked out on this computer (M2), live prices from a public feed.
- [x] A Pine-compatible engine of Demido's own (M3, M4, M5): a first part of the language, so that a model can write a script, run it on the chart, read the error and mend it.
- [ ] **(needs you)** TradingView's sign-in (M10), with an account of yours. *(2026-12-04: will do.)*

## Item 7: what is left of agents and schedules

- [x] Messages between sessions, shown in the window.
- [x] ~~The two measurements research note 24 owes: a run's report from a small model (with item 9's email, against the stand-in), and injection inside a run.~~ (measured 2026-12-11, research note 59: left alone, no test model writes a usable mail report, shown the messages Qwen3 1.7B and 4B do; in a run Qwen3 4B did what a page told it and did not say so. **Two proposals for you**: J14, J15.)
- [x] The schedules' desktop notice: done with item 10's shell.
- [x] **(needs you)** Agents with a model each: on hold by your decision (O13). *(2026-12-04: build it all, DECISIONS O15.)*

## Item 5: tools other people write

- [x] Research again where note 08 is old: the WebAssembly component runtime (Wasmtime) and its licence, the interface a tool is written to, what a tool may ask for, and how a package is signed and checked. A research note.
- [x] Decide and write it down (DECISIONS C5 is the direction).
- [x] Build: the package (manifest, guidance, the WebAssembly part), the runtime, asking before what a tool asks for, the signature check, installing and removing.
- [x] One tool of Demido's own made as a package, to prove the format.
- [x] The tools browser, the updater's window, editing a tool's guidance in the app.
- [x] Bringing in MCP servers and skills once the format stands (C5: "External", "Deprecated").

## Item 10: the desktop shell, the installer, the updater, server mode

- [x] The desktop shell: Tauri 2, kept thin (DECISIONS C1 to C3): a window, a tray, starting or joining the core. With it: the schedules' notice (item 7), and echo cancelling tried in its webview (V6). *(Echo cancelling is the box below: trying it plays sound aloud and listens to the room.)*
- [ ] **(needs you)** Echo cancelling tried in the shell's webview (V6), and the window on your own desktop (note 01's Linux gate: frame times, blur, resizing with the NVIDIA card). *(2026-12-04: will do.)*
- [x] The installer for each system, built by the checks.
- [x] The updater: what it checks, and an update checked against its signature before anything is replaced.
- [x] Hardening server mode (research note 05, section 3.5): what may listen where, and never plain HTTP on an address other than this computer's own.
- [ ] **(needs you)** The key releases are signed with, and publishing a release or pushing a version tag. *(2026-12-04: will do.)*
- [ ] **(needs you)** Signing the Windows and macOS builds, which costs money every year (R7). *(2026-12-04: not now.)*
- [x] **(needs you)** Whether the previous Demido checked `elpideus/demido-studio` for updates. *(Answered 2026-12-04: yes. What to do about it before the first release: DECISIONS R13.)*

## The owner's direction, 2026-11-26 (morning)

- [x] A model makes a schedule from a session (the owner: "I tried to schedule something but it did not work"): DECISIONS J13.
- [x] Markets: a screen like TradingView's (a watchlist on the right, search at the top): DECISIONS M20.
- [x] Characters, built in the core and the window (the owner: "There is no Characters system built yet"): DECISIONS E.
- [x] Email, finished: folders, search, read and starred, moving and deleting, replies in their thread, files, drafts: DECISIONS Y8 to Y14 (the rest since: Y16).
- [x] WhatsApp, Telegram and Discord built, with the person's own account on Telegram and Discord, not only bots: DECISIONS G17 to G21 (not tried against the real services: each needs your phone or account; what is still not built: G22).

## Needs you, and not part of these items

- [x] **(needs you)** Search: the two things left out on purpose (a browser's name in place of Demido's; Brave's and Bing's pages, N7). *(2026-12-04: add them, confirmed after being told what it changes: DECISIONS N21.)*
- [x] **(needs you)** Claude Code inside Demido: whether the project accepts Anthropic's Commercial Terms, and whether to ask them to confirm the design in writing (U15). *(Answered 2026-12-04: accepted, not asked in writing: DECISIONS U39.)*
- [ ] **(needs you)** A first real request to a provider, with your own key. *(2026-12-04: will do.)*
- [x] A usage policy for the name and logo (A13). *(2026-12-04: drafted at your request, `brand/NAME-AND-LOGO.md`; 2026-12-29: you approved it, and it is in force.)*
- [x] **(needs you)** Whether to run the research sweep again, or go on researching directly. *(Answered 2026-12-04: research as we go; no sweep.)*
- [x] **(needs you)** The eight items in the brand kit's "For your review". *(Answered 2026-12-04: DECISIONS A20.)*
- [x] **(needs you)** Sixteen places in the navigation, or services shown only once connected (IDEAS 58). *(Answered 2026-12-04: keep every place.)*
- [ ] **(needs you)** The sandbox on Windows on a real Windows 10 or 11, with Windows's prompt for an administrator (T27). *(2026-12-04: not now.)*

## The owner's answers, 2026-12-04 (the "What's left" page)

Every item was answered. What the owner wants built, in their words "Next" unless marked:

- [ ] Messaging: ~~Discord's catch-up~~ (G36, G37; member list G48); ~~calls~~ (WhatsApp voice G42 and video G46, Telegram G49; no Discord calls, G44); ~~Telegram's comments and secret chats~~ (G39, G45); ~~GIF search and sticker stores~~ (G40); ~~who saw the person's stories and status audiences~~ (G41); ~~Telegram's username and stickers from a picture~~ (G35); ~~the WhatsApp helper in the installers and checks~~ (G47; on whatsapp-rust 0.9 since 2026-12-21). ~~WhatsApp's favourite stickers (new in whatsapp-rust 0.9) and saving a found GIF to Telegram's saved GIFs~~ (done 2026-12-21, G50, with Telegram's favourites set from Demido; not tried on real accounts). ~~Telegram's custom emoji and emoji packs~~ (done 2026-12-21, G51, with others' custom emoji reactions; not tried on real accounts). Left: a model drafting in a real chat, tried (needs your account; tried only on stand-ins); WhatsApp's sticker store (G40 says why not).
- [x] Parked before, now to build: ~~WhatsApp's communities and channels; Telegram's topics~~ (done: G38, G39; not tried on real accounts).
- [x] Voice: ~~reading an answer aloud; dictation~~ (built and tried 2026-12-05, V11); ~~the first sound sooner~~ (done 2026-12-10, V14, V15: a sentence's first sound after 0.08 s, and reading aloud kept ready).
- [x] The chat loop: ~~a plan shown for the person's yes~~ (done, L26); ~~compaction sized per model~~ (done, K35); ~~two tools in a row and the wording chosen per model~~ (built 2026-12-08, L30: each model tried and asked in its best wording of both questions); ~~a hand-placed model's source~~ (done, K36). Both measured on the four test models (2026-12-09): the Qwens keep Demido's own words and Granite gains with its own (L30); the makers' settings change nothing measurable (K30).
- [x] ~~Agents and schedules: note 24's two measurements.~~ (done 2026-12-11: research note 59; J15 decided and built as J16, what a run changed listed with Undo; J14 still yours.)
- [x] Email: ~~Y15's list~~ (done 2026-12-10: Cc and Bcc, a copy in Sent, drafts on the server, several at once, Gmail's labels, POP3 and STARTTLS, a model's search of any account, Help me write, Ask Demido: DECISIONS Y16 to Y16b; not tried on a real server or with a real model).
- [x] The browser a model drives: ~~a model's own scripts, the network and console, pictures for models that see (Z11); Z17's list~~ (done 2026-12-10: DECISIONS Z22, Z23; research note 53; sound cannot be had from the headless shell; not tried with a real model). Windows: later.
- [ ] Desktop and server: ~~`demido update` and the rest of F13~~ (done 2026-12-10: DECISIONS F21 to F23; not tried with a real release, whose key is yours to make); ~~passkeys, TOTP and pairing (F17)~~ (done 2026-12-10: DECISIONS F24 to F27; not tried with a real phone or domain); ~~ACME, a LAN authority, the wizard (F18)~~ (done 2026-12-10: DECISIONS F28 to F30; Let's Encrypt itself, a phone and Tailscale Serve not tried). ~~Starting with the computer~~ (done: the desktop app, F19; the server on its own, F20, 2026-12-10; a real sign-in not tried). The shell on Windows and macOS: later.
- [x] Keys and providers: ~~the locked vault for servers~~ (done 2026-12-10: DECISIONS U41 to U43; bots and schedules waiting for it not tried with a real service); ~~pictures to a provider's model~~ (done: L27, and Claude Code and OpenCode too, L31; with Change this, I25; a real model reading one not tried); ~~OpenCode's leftovers (U25)~~ (done 2026-12-10: Claude Code stopped cleanly everywhere, U44; OpenCode's levels of thinking, U45; OpenCode signed in to providers, U46; a Claude plan's limit before the first turn stays as U25 says).
- [x] Small: ~~deleting a folder (Q9)~~ done; ~~a picture and a voice for characters (E5)~~ (done 2026-12-10: DECISIONS E6 to E9, with characters on the command line and as character cards); ~~stocks in Markets~~ (done 2026-12-10: DECISIONS M21 to M23, with your own Tiingo token; not tried with Tiingo itself). The system accent on Windows and macOS: already built (K33).
- [x] ~~Agents with a model each, all of section O (DECISIONS O15), O14's fresh context first~~ (done 2026-12-11: DECISIONS O16 to O24, research note 56; the fresh context helps on real plans, and the trials keep the fastest test model off copying work but Granite's; a model elsewhere and a picture with copying work not tried with real ones).
- [x] ~~Search: a browser's name, and Brave's and Bing's pages (DECISIONS N21)~~ (done 2026-12-11: pages and DuckDuckGo read under a browser's name by default, N22; Brave's and Bing's pages tried and held by protections, N23, research note 57; decided 2026-12-11: Demido's own version of sharp-search, N24 and N25, research note 60).
- [x] ~~The model's browser asks for a sign-in when it needs one, or uses them when told (DECISIONS Z19)~~ (done 2026-12-11: Demido notices a page that asks to sign in, puts it beside the conversation and tells you, Z24; `use_sign_ins` asks only when it changes something, Z25; tried with Qwen3 4B and 1.7B, research note 58. ~~your choice on a model's browser and `robots.txt`, Z26~~: decided 2026-12-11, not held to them, Z27).
- [x] ~~The brand kit's final lockup files with outlined letters (DECISIONS A20)~~ (done 2026-12-11: beside, stacked and small, each in currentColor, white and black, Geologica's outlines with its kerning; DECISIONS A21).
- [x] Ideas the owner wants: ~~41 (small sounds)~~ (done, V12), ~~43 (voice mode in a session)~~ (done, V13), ~~57 (a human pace)~~ (done, G43), ~~66 (one ask panel)~~ (done 2026-12-11, I26), ~~68 (find it in the chat)~~ (done, G43), ~~86 (models folders of the person's choosing, several)~~ (done 2026-12-11, K38), ~~96 (pin a message)~~ (done 2026-12-11, L32), ~~100 (do a failed task again)~~ (done 2026-12-11, L33), ~~120 (models by Demido's measurements, popularity as a second sort)~~ (done 2026-12-11, H11), ~~123 (limits per provider and per answer)~~ (done 2026-12-11, U47).
- [ ] WhatsApp files kept before G24: the owner links WhatsApp again (2026-12-05).
- [ ] Models larger than the card (2026-12-09, K37 built: a model of experts keeps them in the computer's memory, the owner's Qwen4 setup worked out for any such model, on by itself when needed; ~~fit the experts' cache on what a model really takes once loaded~~, K39 built 2026-12-11, Qwen4's cache 3,840 then 5,888 MiB, and from the very first load, K40; note 49); ~~a setup for a dense model too big for the card (`--n-cpu-ffn`)~~ (K41 built 2026-12-21, research note 69: Qwen3 32B on the 12 GB card, 3.05 words a second 8k deep against 1.98 before). Left: tried on Windows and macOS.

The order the owner agreed on (2026-12-04, "Go in this order"):

1. Small things: ~~Telegram's username and stickers from a picture~~ (done 2026-12-04, G35); ~~deleting a folder~~ (done, Q9); ~~compaction sized per model~~ (done, K35: each model's context worked out); a model drafting in a real chat, tried (nothing sent): waits for the owner, who must judge drafts made from their own private chats.
2. Felt every day: ~~reading aloud and dictation~~ (done: V11, with the first sound sooner, V14 and V15, 2026-12-10); ~~the plan shown for a yes~~ (done, L26); ~~two tools in a row~~ (done, L30); ~~pictures to a provider's model~~ (done 2026-12-10: L27, L31, and with Change this in a new or existing session, I25); ~~starting with the computer~~ (done: the desktop app, F19; the server on its own, F20, 2026-12-10).
3. Messaging: ~~Discord's catch-up~~ (done, G36; voice channels G37; the member list is not built, G37 says why); ~~WhatsApp's communities and channels~~ (done, G38); ~~Telegram's topics and comments~~ (done, G39); ~~GIFs and sticker stores~~ (done, G40: WhatsApp's store not built, G40 says why); ~~who saw the person's stories~~ (done, G41, with whom each is for). Then calls and Telegram's secret chats, researched first (researched 2026-12-05, research note 40, DECISIONS G42: WhatsApp voice calls built; no Discord calls, G44; Telegram's secret chats built, G45; WhatsApp video calls built, G46; Telegram's calls not now); ~~the WhatsApp helper in the installers and the checks~~ (done, G47).
The desktop the owner asked for on 2026-12-07 (research note 44: "a full OS Desktop like interface … draggable, pinnable and freely resizable Windows"), in waves: ~~A, the desktop of windows~~ (done, DECISIONS I1 to I6: windows, the dock, snapping, pinning, the layout kept, windows out of Demido tried in the desktop app, screens laid out by their window; on by default); ~~B, themes that can move and resize things~~ (done, DECISIONS I7: four of Demido's own, added from a file, a theme's CSS only with a yes, looked at by Demido's code and by one of the person's models, installed by a model when asked; an audit by a real model not tried yet); ~~C, files and an Obsidian-like vault with a graph~~ (done, DECISIONS I8 to I11: Files over the places the person adds, the Vault read and written as Obsidian's with its graph, Obsidian vaults opened, imported or kept in step both ways, the notes as models' memory; how small models use the note tools not measured yet); ~~D, one browser with tabs grouped by session~~ (done, DECISIONS Z20, Z21: one Browser window with every group of tabs, the person's own kept between restarts, sets of sign-ins kept between restarts and chosen per session, a page opened for the person by a model; a real model meeting a sign-in not tried yet). Note 44's five choices: the owner kept its recommendations (2026-12-07, "Keep the recommendations"). Asked next (2026-12-07): models making new windows and changing Demido's own, and the wallpaper. Research note 48 lays it out as waves ~~E (the wallpaper)~~ (done, DECISIONS I12, I13: Demido's own twelve, gradients, colours, the person's pictures, the system's on Plasma, GNOME, macOS and Windows, `set_wallpaper` with Undo; the system's tried on Plasma only), ~~F (apps that models make, in frames)~~ (done, DECISIONS I14 to I16: apps a model makes when asked or added from a file, in the dock, in frames of their own over Demido's own messages rather than MCP Apps, at the owner's word, with grants, versions and a review; a real model writing one not tried yet) and ~~G (Demido's own windows changed when the person asks)~~ (done, DECISIONS I21 to I24, at the owner's word that G meant changes in place, not a copy built apart (I17 to I20, struck): the person asks in any session, or points with Change this, and a model changes that part of the window while it runs, compiled by the core with oxc and swapped in at once with Undo; only for the person's own words; asked first when it touches Demido's questions; each change undone on its own and carried onto a new Demido; Demido's own always at /demido/ and `demido changes off`; tried with Claude Code's Sonnet on the owner's two examples, which both worked; small models on this computer not tried yet); its four choices were asked, and the owner started wave E on the recommendations.

4. The rest, then what the owner marked "Later": ~~the browser on Windows~~ (done 2026-12-21: DECISIONS Z2, research note 71; tried on the checks' Windows machine, not on a person's own), the shell on Windows and macOS. (The system accent on Windows and macOS was already built: DECISIONS K33.)

Added in the second round, placed here: ideas 41 and 43 go with wave 2's voice work; ideas 57 and 68 with wave 3 (both built 2026-12-05, DECISIONS G43); agents, search, sign-ins, the lockup files and the other ideas with wave 4.

## In the brief, and on no list until 2026-12-14

Found by reading the brief against the code, when the owner asked how far the version is. The owner's order: session
search first.

- [x] Sessions grouped, searched, named and tagged by themselves (brief 4.21): done 2026-12-14, DECISIONS S1, S12 to S14, research note 61; a model elsewhere naming one not tried.
- [x] Mermaid charts in answers (4.5): done 2026-12-14, DECISIONS L34 to L36, research note 62; a model at a provider and a program (Claude Code) writing one not tried.
- [x] Markets: history download and backtesting (4.30), with Pine's `strategy`; alerts, saved layouts and comparing symbols. *(2026-12-15: the core built and tested, research note 63, DECISIONS M24 to M30: history kept and written as CSV, `strategy` backtested, `if` blocks, alerts checked by the core, layouts; 2026-12-15: the window's part built (strategy tester, markers, history dialog, alerts, layouts, comparing) and the desktop notice; models writing strategies measured again with a clearer ask (M28: scripts that run 9 to 10 of 10, Qwen3 4B as asked 9 of 10); an alert seen firing for real.)*
- [x] A model starts a local web server and works with it (4.26). *(Done 2026-12-20: DECISIONS T32 to T35, research note 67: the server runs in the sandbox and is reached through Demido's bridge in a file, its ports noticed; `start_server`, `server_log`, `stop_server`; opened in Demido's browser and from the window. 6 of 8 tasks done by the test models. Linux only; macOS and Windows not built.)*
- [x] Tools: a list to browse and install from, and an audit by a model the person picks, before an install or an update (4.12, DECISIONS C13). *(Done 2026-12-20: DECISIONS C19 to C21, research note 66: signed lists added by address and key, every package looked at by Demido's code and the chosen model, updates by themselves when turned on. Demido's own list waits for the project's signing key; an update installed by itself tried live on 2026-12-20.)*
- [x] Adding abilities to a model that lacks them, such as sight (4.8). *(2026-12-15: researched and measured, research note 64; built and tried, DECISIONS L37: a vision part lent where one was made for the model, else a description by a model that sees. Hearing and vision parts trained by Demido: not now.)*
- [ ] Voices: a browser of voices, and cloning one's own with consent (4.22). The owner chose donated voices only for the first build (V7): ask before building.
- [x] Dictation tidied of "ehm", repeated words and self-corrections (4.22). *(Done 2026-12-19: DECISIONS V16, V17, research note 65: Demido's rules by default, a model on this computer if chosen, "As said" to put a sentence back; measured on 250 recordings, tried in the window with a recording as the microphone. A person's own voice not tried.)*
- [x] The README says "Nothing runs models yet", and that there is no desktop window and no installer: to be rewritten before the first release. *(Rewritten 2026-12-15: what is built, how to run it from the source, the checks, the releases; `core/README.md` and `apps/web/README.md` no longer say nothing runs.)*
