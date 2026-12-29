# Plan

The order of the first three steps is the owner's (brief section 0). Everything after is proposed.

## Where we are

**Step 1, brand kit: approved** (2026-11-20), with the accent changed to Demido green and made a setting.

**Step 2, interactive preview: approved** (2026-11-21), after four rounds of changes.

**Step 3, real feature work: started.** The first slice of the core is built and tested (DECISIONS, section K):

- `demido serve` runs the server; `demido` is also the command line (`status`, `system`, `settings`,
  `events`, `open`).
- Storage, the settings registry, the event log with its live stream, the key and the browser link, the
  API with its own description.
- It reads this computer's real hardware and recommends the model runtime build to download.
- Served by the core, four things are real. Sessions: a conversation with a model on this computer, its
  answer written as you watch, kept by the core (`demido ask` does the same from a terminal); the model
  can read the clock and calculate, and work can be split into tasks that are ticked off as you watch.
  Given a folder, it can read and change the files in it and run programs there, and nowhere else; it
  asks first where the session's level says so, and each change, a program's too, can be undone. Setup:
  this computer's hardware, and installing the model runtime. Models › On this computer: the models in
  Demido's folder, loaded and unloaded for real, with the indicator in the corner following. Settings:
  Appearance, Models and memory, Context and compaction, Tools and tasks, Permission levels, the listen address and the log's length. The rest
  followed screen by screen, and on 2026-12-29 the scripted preview was taken out of the window: it has one version of
  each screen, which talks to a core (the code of Messages still holds its own, never shown, until its step is done).
- The project is public at `github.com/elpideus/demido-studio`. Every change is checked on Linux, Windows
  and macOS; a version tag builds six archives (DECISIONS, section R).

Run it: `pnpm core:serve`, then `cargo run --manifest-path core/Cargo.toml -- open`.

What the preview rounds changed, for the record (the preview itself is gone since 2026-12-29):

Changed on 2026-11-20, first round: voice mode as a screen of its own (DECISIONS V); Markets with green and
red candles, indicators and a Pine editor (DECISIONS M).

Changed on 2026-11-20, second round:

- **Markets**: TradingView sign-in behind a warning, then automatic (favourites, scripts, chart layouts,
  colours), modelled on the previous version; indicators by TradingView or by Demido; symbol search, more
  timeframes, chart types, zoom, drawing tools, alerts. DECISIONS M10 to M14.
- **Sessions**: groups; a session folder with `@` for its files; a shield per permission level; the right
  panel can be closed. DECISIONS S.
- **Models**: a list with rising models and pages, and a model card. **Tools**: every file of a tool can be
  edited. **Providers**: several accounts each. **Updates**: version label, update screen. DECISIONS X.
- **Browser**: annotation tools; an ad blocker that models know about. DECISIONS X3, X4.
- **Email**: account switch, folder icons, search, filters, date and time range, sorting. DECISIONS X5.
- **Messaging**: WhatsApp, Telegram and Discord with your own account (after a warning), and bots for
  Telegram and Discord. DECISIONS G.

Changed on 2026-11-20, third round:

- **Messaging**: a conversation with the model beside the open chat (it can type into the message box);
  "Draft" continues from what you typed; "Improve" with tones or your own instruction; Discord laid out as
  Discord is. DECISIONS G8 to G10.
- **Email**: write, reply, reply to everyone, forward, drafts, undo send, file, label, star, delete, and
  acting on several messages at once. DECISIONS X5a.

Changed on 2026-11-20, fourth round:

- **Email**: "Ask Demido about this" opens a panel beside the message instead of leaving the screen; a
  switch to always load images and styles. DECISIONS X5b, X5c.
- **WhatsApp and Telegram**: profile pictures in the list and at the top; pressing the name opens details
  with media, links and docs. DECISIONS G11.

## Next

### Research still owed

Done directly and narrowly, each before the feature that needs it. None of the four early reports (01, 05,
06, 08) has been fact-checked; each is checked when its feature starts.

1. ~~The small-model techniques: before the chat loop.~~ Done on 2026-11-21: research note 13, with a
   measurement on the two test models. ~~Settings per model~~ done on 2026-11-22 (research note 19).
2. Search engines and the named third-party projects (licences, look-alike repos): before search and fetch.
3. Voice, email and messaging libraries; a local Pine Script engine; price feeds: before each of those.
4. ~~How well small models choose among models, and in what words to tell them about the others~~ Done on
   2026-11-22 (research note 20, DECISIONS O8 to O12): two of the four test models choose well with plain
   labels; whether a model may choose is to be tried for each model. And whether mechanical work should go
   to the fastest model (research note 21): not on these models; a fresh context for the same model helps
   instead (O13, decided: off by default; O14, on hold with the rest of agents).

### Step 3. Real feature work

The order. Items 1 and 2 are done; item 3 is nearly done; item 4 (the chat loop) is under way: its research
is done (note 13, DECISIONS L) and plain chat works for real. Item 4 (the chat loop) is built: plain chat,
the switch for thinking, making a long conversation shorter, turns with tools, and the task list. Item 5
is under way: a session can have a folder, a model can read and change files in it and nowhere else, the
four permission levels decide when it asks, and every change can be undone. It can also run programs in
that folder, shut in a sandbox on Linux, with the folder saved first so that all a program did can be put
back (DECISIONS T). And it can read from the internet: search, and read a page from its address, with
rules in code for what may leave the computer (DECISIONS N). Left in item 5: the sandbox on macOS and
Windows, and tools other people write.

1. Repository on GitHub: confirm the account, rename the old repo, create the new one, release CI on tag.
   Done on 2026-11-21 (DECISIONS, section R). The old repository is now `demido-studio-fourth`.
2. Core skeleton: daemon, API, storage, settings system, event log, CLI. Includes the Accent setting and
   reading the system accent (Linux portal first).
   Done on 2026-11-21 (DECISIONS, section K). The system accent on Windows and macOS came later (K33).
3. Local inference: runtime install, hardware detection, load / unload, memory budget.
   Hardware detection and the installer are built (DECISIONS K8, K9, K15 to K21), and the real runtime is
   installed on the owner's computer (CUDA 13.5, 170 MB; it starts and sees the card). Loading, unloading
   and unloading when idle are built too (DECISIONS K22, K23): the runtime's own router does the fitting
   into memory, tried on the real card before it was relied on. The indicator in the corner shows the
   real graphics memory. A context for each model is built too (DECISIONS K32).
4. Chat loop with the small-model techniques: constrained tool calls, repair, task list, compaction.
   Built on 2026-11-21 (DECISIONS L): plain chat, the thinking switch with "Answer now", compaction, turns
   with tools (the clock, the calculator, a plan), the task list that Demido walks, stopping a model that
   goes round. Measured on four models and tried on them for real (note 13): 4, 5, 6 and 7 of 8 everyday
   requests came out right. Left open inside it: the wording of the tool question chosen per model (no
   one wording suits two families; set aside by the owner, `docs/LATER.md`); chains of two tools, which did not once come about by themselves; a
   check that an account is a good one; a default compaction size worked out per model (done 2026-12-04: K35); showing a plan
   for approval before it is walked.
5. Tools system, permission levels, sandbox, injection defence.
   First part built on 2026-11-21 (DECISIONS T, research note 14): a folder for a session, tools that read
   and change files in it, the four levels, asking first, undo, and cleaning of text from outside. Tried
   on four models with real files. Then running programs: a sandbox on Linux (bubblewrap), the folder
   saved before each program, one Undo for all a program did. Then reading from the internet (DECISIONS N,
   research note 15): search that tries sources in turn (your own SearXNG, Exa, DuckDuckGo, Wikipedia with
   Mwmbl), reading a page as text, an address a model wrote
   itself always asks, only the public internet, and a change to a file asks once a page was read. Tried
   on four models: 5, 6, 7 and 7 of 8 everyday requests right; a page that gave orders changed nothing.
   Then the whole of what a program printed, kept, with a short view for the model and a way to read on;
   and what each change changed, as a diff (DECISIONS T18, T19; research note 16).
   The sandbox on macOS is built too (DECISIONS T20): Seatbelt, tried on the checks' Mac.
   Next inside it: the sandbox on Windows; tools other people write, with their browser and
   updater.
6. Models browser. Providers (Anthropic API, Gemini, OpenRouter, Claude Code, OpenCode). Usage.
   The models browser and downloader are built (DECISIONS H, research note 17): searching Hugging Face for
   GGUF models, whether each fits this computer, a quantization recommended, downloads checked and resumable,
   a vision part downloaded with its model. Settings for each model are built (DECISIONS K26 to K30, research
   note 19): each model is asked the way its maker recommends, thinking and not, and the person can set their
   own. A model can be deleted from the window (K31), have a context of its own (K32), and a gated
   one is downloaded with the person's Hugging Face token (H8).
   The vault and three providers are built (DECISIONS U, research note 18): keys in the system keyring (a
   file only the user can read where there is none), never shown again and never seen by a model; Anthropic,
   Gemini and OpenRouter in sessions, chosen by the person, with what each answer cost and a limit for the
   month. Tried against stand-ins; the first real request waits for the owner's key. Claude Code and OpenCode
   are built too (DECISIONS U15 to U31): Demido's own copies, downloaded from their makers on demand,
   checked, kept in its own folder with profiles of their own (nothing installed on the system), their
   tools shown, what they ask asked in Demido's window, the folder saved before each turn. Both tried for
   real. Several accounts at one provider are built too (DECISIONS U32 to U37, the owner's direction,
   2026-11-22): several keys at an API and several Claude Code sign-ins, each named, one the default, any of
   them chosen in a session, each one's cost counted on its own.
7. Agents (a model for each, chosen by the orchestrating model or by Demido's rule: DECISIONS, section O),
   lending, schedules, session messaging.
8. Files, artifacts, editor. Browser, search, fetch.
9. Voice. Email. Messaging. Markets.
10. Desktop shell, installer, updater, server mode hardening.

Checkpoints: one report per numbered item, more often where a decision is the owner's.

## What is left, piece by piece

One worker does all of it (the owner's direction, 2026-11-21; DECISIONS, section W). For a few hours on that
day the work was split between two models; the owner took that back before any piece was handed over. The
list made for the split stays, because it says what is left and what to watch in each piece.

| # | Remaining work | What to watch |
|---|---|---|
| 5 | ~~The sandbox on macOS (Seatbelt)~~ done (T20); ~~the sandbox on Windows~~ done: a user of Demido's own made at setup (the owner's choice, T26), with a write-restricted token (T27, research note 29); ~~a filter on what a program may ask of the kernel~~ done (T21); ~~loopback shut for it on Windows, and keeping it out of the person's other folders~~ done (T28, T29, tried on the checks' Windows) | Security, and it cannot be tried here: only on the checks' machines |
| 5 | ~~The trial that says whether a small model can give Smart's second look~~ done: none of the test models can (research note 22, T22). The owner chose: at Smart the model decides (T6); ~~not built~~ built, measured how it is asked (research note 27) | How the model says so, measured first; the window says what it risks |
| 5 | ~~Tools other people write: the package, the WebAssembly runtime, what a tool may ask for, signatures~~ built (DECISIONS C6 to C13, research note 34): Wasmtime 51 components, minisign signatures, the folder and hosts as the only asks; `word_count` as the first package | Runs other people's code. Everything later is built on it |
| 5 | ~~The tools browser, the updater's window, editing a tool's guidance in the app~~ built (the Tools screen); ~~bringing in MCP servers and skills once the format stands~~ built (C14 to C18): a server run in the sandbox for each call, in either MCP protocol, its tools read once; a skill as text to follow | Building to a format that is already decided |
| 5 | ~~A model starts a local web server and works with it (4.26)~~ built for Linux (DECISIONS T32 to T35, research note 67): in the sandbox, reached through Demido's bridge in a file; macOS (Seatbelt rules that let a server listen but not connect out) and Windows (a filter that lets one loopback port through for the sandbox's user, T29) not built | A real development server with its packages; the two other systems |
| 6 | ~~Settings for each model: the research, and applying what the makers recommend~~ done (DECISIONS K26 to K30, research note 19) | It meets `docs/LATER.md` 1 |
| 6 | ~~Where keys are kept (the vault) and how a provider is allowed to be used.~~ Done (DECISIONS U). ~~Left from it: search services that need a key (Brave and others)~~ done (N17 to N20, research note 30): Brave, Exa and Tavily with the person's key, asked first, counted with the spending; tried against stand-ins, the first real search waits for the owner's key. The Hugging Face key for gated models is built since (H8) | Secrets and money |
| 6 | ~~Anthropic, Gemini and OpenRouter; usage shown; Claude Code and OpenCode.~~ Done (DECISIONS U), tested against stand-ins: the first real request waits for your key, and the first message to a program for your yes | Documented interfaces, one at a time; never touch a program's login |
| 7 | Agents with a model each, lending a loaded model, fitting several into memory. **On hold** (the owner, 2026-11-22; O13: no second model by default) | The hardest design left, and the product's main promise |
| 7 | ~~Schedules and monitors that run with nobody there~~ built (DECISIONS J1 to J11): always autonomous, every tool, no level; monitors on the shop's own price, or on a price the model reads where a page has none; in the window, on the command line. ~~the desktop shell's own notice~~ built (F7, tried with a stand-in notification server). Left: the two measurements note 24 owes (a run's report from a small model, which needs email; injection inside a run) | Nobody is there to say no, so all a run did must be easy to read |
| 7 | ~~The schedules screen~~ built; ~~messages between sessions shown~~ built (DECISIONS S5 to S7): sessions in one folder are told of each other's changes and can message each other | Window work on a decided design |
| 8 | ~~The session's folder, the viewer, the editor, highlighting and artifacts~~ done (DECISIONS Q1 to Q14, research note 23), and with them a long file written into the folder (T24). ~~Left from the owner's answers of 2026-11-22: highlighting in colours (Q7), and a page a model gave running its scripts (Q15)~~ done; one way out of a running page stays open, WebRTC (Q15, IDEAS 142) | Window work with a clear edge; Q15 runs a model's code in the window |
| 8 | ~~The browser a model drives: what it may see and do. With it: pages that only show their text after running scripts~~ done (DECISIONS Z, research note 31): Demido's own Chrome for Testing headless shell, through a pipe, every request through Demido's proxy (public internet only, WebRTC shut), `open_page`, `press`, `type_text`, `read_page` falling back to it. Left: Windows, tabs, the person driving it, a model's own scripts; logged-in pages are the owner's | Logged-in pages are the most private thing there is |
| 9 | Voice: ~~the libraries, the screen~~ built (DECISIONS V7, V8; research note 28): a conversation in the window, heard and spoken on this computer, stopped when you speak over it. ~~Reading answers aloud and dictation in the message box~~ (V11), ~~the first sound sooner~~ (V14, V15: 0.08 s after a sentence, research note 50), ~~dictation tidied~~ (V16, V17, research note 65). Left: the person's own voice (not offered), a measurement on a real voice | Research and building, little risk |
| 9 | Email and the messaging platforms: reading and sending in a person's name. ~~Gmail by app password first (DECISIONS Y1)~~ email built (Y2 to Y7): IMAP read-only, SMTP behind a yes, the Email screen; tried against a stand-in, the first real mailbox is the owner's. Bots for Telegram and Discord built (G12 to G16, research note 32), tried against stand-ins; the person's own accounts wait for the owner | Messages from outside are injected text; sending cannot be undone |
| 9 | ~~Markets: charts, indicators, the Pine editor~~ built (DECISIONS M15 to M19, research note 33): Kraken, Coinbase and the ECB's rates, Demido's own chart, a Pine-compatible engine of Demido's own, write-run-mend with a model. ~~Stocks~~ with the person's own Tiingo token (M21 to M23). ~~History, backtesting, alerts, layouts, comparing~~ built 2026-12-15 (M24 to M30, research note 63): a strategy tester as TradingView's, models writing strategies that run 9 to 10 times in 10 (M28), an alert seen firing | Nothing here places an order |
| 10 | ~~The desktop shell~~ built (DECISIONS F1 to F8, research note 35): Tauri 2.12.7, a window on the core it starts or joins, a tray, the schedules' notices, WebRTC shut where the webview allows; tried in a virtual screen. ~~the installer for each system~~ built by the release workflow (F9). Left: echo cancelling in its webview (V6), the Linux gate on a real desktop | Packaging, checked on three systems by the checks |
| 10 | ~~The updater~~ built (F10 to F13): offered from the tray, checked against the project's key first, tried with a development key; ~~hardening server mode~~ built (F14 to F18): plain HTTP only on this computer's own address, HTTPS with a certificate beyond it, its names only, not as root. Left: the project's release key and signing releases (the owner's), passkeys for remote use, ACME | A wrong update reaches everyone; an open server is an open computer |
| – | ~~The system accent on Windows and macOS~~ done (K33); ~~the per-model context size~~ done (K32) | Small and bounded |

Done from this list on 2026-11-21: reading from the internet, and the facts for it (DECISIONS N). What it
left for later is in the rows it touches: search with a key waits for the vault, pages that need scripts
wait for the browser.

Also done on 2026-11-21: the whole of what a program printed, and what a change changed (DECISIONS T18,
T19).

Also done on 2026-11-21: the models browser and downloader (DECISIONS H).

Also done on 2026-11-21: the vault, and Anthropic, Gemini and OpenRouter with what they cost (DECISIONS U,
research note 18).

Also done on 2026-11-21: Claude Code and OpenCode (DECISIONS U15 to U25).

Also done on 2026-11-22: settings for each model, from what each maker recommends (DECISIONS K26 to K30).

Also done on 2026-11-22: a session's folder in the Files screen, the viewer for what is in it, the editor, and artifacts (DECISIONS Q, research note 23).

Also done on 2026-11-22: a model can write a long file into the folder (T24); a link that leads to nothing is never written through (T25); the window's own pages carry a content policy (K34); a PDF from the internet is read for its text, in a process of its own (N15); a proposal for schedules with nobody there, with one measurement (research note 24, needs the owner).

Also done on 2026-11-22: the owner's decisions on what was waiting for them: Smart (T6), the Windows sandbox
(T26), agents (O13, O14: on hold), schedules (section J), highlighting (Q7), artifacts (Q14), pages that run
(Q15), and email's Google preset (Y1).

Also done on 2026-11-22: highlighting in colours (Q7), and a page a model gave running its scripts in a frame
of no address, with what it can still send out measured (Q15).

Also done on 2026-11-22: Smart as the model deciding (T6), asked both ways round, measured on four models
(research note 27).

Also done on 2026-11-22: schedules and monitors (DECISIONS J1 to J11): made from a sentence read by code, each a
session of its own, run by the server at their time, on their own; monitors read the shop's own price.

Also done on 2026-11-22: what schedules had left: a price read by the model where a page has no product data, the model
unloaded after a run, the model, folder and limit chosen in the window, editing, notices on the desktop from the browser,
a schedule's session marked as one, and `demido schedules`.

Also done on 2026-11-22: voice mode, for real (DECISIONS V7, V8).

Also done on 2026-11-23: voice mode after the owner's first try (DECISIONS V8 to V10); the sandbox on Windows
researched and tried on the checks' Windows machine, five runs (research note 29, T27).

Also done on 2026-11-23: the sandbox on Windows, built as T27 says and tried for real by the checks' Windows
machine.

Also done on 2026-11-23: search with a key (DECISIONS N17 to N20, research note 30): Brave Search, Exa and Tavily, each with
the person's own key, asked before the free ladder, what each search cost counted with the providers' spending and held
by the month's limit; Brave's and Exa's results are not kept, as their terms say (Exa's free service included).

Also done on 2026-11-24: the browser a model drives (DECISIONS Z, research note 31), and WebRTC measured: Chromium's switch
holds in Chrome for Testing's headless shell and not in Arch's Chromium 157; Demido's browser has UDP off and every
connection through its own proxy, which refuses a TURN tunnel.

Also done on 2026-11-26, by the owner's direction: the session's browser live beside the conversation and used
as a browser, with tabs, an address bar, the mouse and the keys, and marks (point, draw, box, note) sent to the
message box as words (DECISIONS Z12 to Z17).

Also done on the night of 2026-11-26, by the owner's direction ("better, cleaner, more professional"): the
pointer over what can be pressed and the page's own cursor in the live browser (A14); Apple-style motion across
the window (A15); right-click menus on what can be acted on (A16); one line per screen with the rest behind an
ⓘ, empty states drawn, facts that read as facts (A17); a desktop app's manners: titles, a few keys, list shapes
while loading, a pill back to the latest (A18); and no empty window after an update (A19).

Next, by the owner's direction of 2026-11-23: items 6, 8, 9, 7, 5 and 10, in that order, skipping what needs
the owner. The work list, checked as it goes, is `docs/TODO.md`. Agents wait.

## Known and not yet explained

Nothing at the moment. Since 2026-12-21 every panic prints its backtrace into the server's log, so the next one names
its caller (a debug build in full; a release build is stripped, so there it gives addresses).

- *Explained and fixed 2026-12-21:* the panic on a server's stop ("Cannot start a runtime from within a runtime",
  first seen 2026-12-20) happened on every stop of a server using the Secret Service. The backtrace showed the vault's
  keyring let go of on one of the server's threads as the last session task ended: the Secret Service's store closes
  its connection by blocking on an async runtime of its own. The vault now lets go of it on a thread of its own, as it
  already made and used it (a test drops it on the runtime's thread). It did no harm (the server had stopped), but it
  hid any real panic behind it.

## Set aside for later

Plans the owner wants tried further down the road are in `docs/LATER.md`. So far: words chosen for each
model, from a short trial when a model is first used.

## Needs the owner before it can start

- **Voice, tried by you, a second time.** Your first try (2026-11-23) found four faults, fixed (DECISIONS V8 to
  V10). Choose the model on the Voice page (Qwen3 4B rather than Granite), open voice mode, and talk: whether it
  waits when you stop to think and answers when you have finished, and whether what is kept after you speak over
  it is what you heard. Also V9, for you to confirm: an unsure judgement is answered after 1.5 s more silence.

Answered on 2026-11-22 and taken off this list: email's Google preset (Y1), schedules (J), the sandbox on
Windows (T26), agents (O13, O14), and Smart (T6).

- **Before the first release:** did the previous Demido check `elpideus/demido-studio` for updates? That name
  now belongs to this repository, so an old installation that checks it would be offered this project's
  releases. I have not looked at the old code and will not. No release exists yet, so nothing is offered today.
- **Search, for your eye.** It now works as the previous version did, a ladder of sources (DECISIONS N6),
  with two things left out on purpose: a browser's name in place of Demido's, and Brave's and Bing's
  pages (N7). Say so if you want either otherwise.
- **Running Claude Code inside Demido, formally.** Anthropic's legal page says that running Claude Code in a
  product "requires agreeing to" its Commercial Terms and two conditions (the program unchanged with every way
  of signing in kept; each person signs in and is billed themselves). Demido meets the two conditions as
  built (DECISIONS U15). Whether the project accepts the Commercial Terms, and whether to ask Anthropic to
  confirm this design in writing, is yours to decide before a release offers it (note 06, open question 2).
- **A first real request to a provider.** Everything for Anthropic, Gemini and OpenRouter is built and
  tested against stand-ins that answer the way their documentation shows. A real request needs your own key,
  which I may not enter for you, and it costs money (OpenRouter's free models cost nothing). When you add a
  key on the Providers screen (or `demido keys add anthropic`), one short question in a session is the trial;
  tell me what it said if anything looks wrong.
- **WhatsApp, Telegram and Discord.** Linking them needs you there: WhatsApp and Telegram link a device by a
  code or a picture shown on your phone, and Discord by a bot of your own. They are plan item 9, with their
  research still owed; I did not use your phone or its PIN.
- Signing the Windows and macOS builds. It costs money every year (DECISIONS R7).
- ~~A usage policy for the name and logo, to replace the holding notice.~~ In force since 2026-12-29 (DECISIONS A13).
- Whether to rerun the research sweep or let it be done directly (the earlier run stalled and has ended).
- The eight items in the kit's "For your review" section.
- What a voice interruption does to a running task (IDEAS 42).
- Whether sixteen places in the navigation is right, or services should appear only once connected (IDEAS 58).
