# 42. What pi does, beside Demido

Written 2026-12-07, at the owner's word: "please take a good look at how this harness works, especially related to
integrated tools, but not only, and please give me a breakthrough of what we need and should
copy/implement/re-implement, and what you think is not needed or just fluff." Read the same day: `earendil-works/pi`
(MIT, commit `e7138f1`): its coding agent (`packages/coding-agent`: the tools, the system prompt, sessions,
compaction, codemode, skills, project trust, llama.cpp), its loop (`packages/agent`), its model layer
(`packages/ai`: constrained sampling), and the READMEs of its other packages and apps. Compared with Demido's chat
loop (`chat.rs`, `chat/turn.rs`), tools (`tools.rs`, `tools/files.rs`) and decisions. How sure: **Read**, from the
source and its documents; nothing of pi was run, and nothing below was measured on Demido's models yet.

## What pi is

A harness for capable models, mostly the providers' frontier ones, written in TypeScript: "minimal, extensible,
make it your own". Few tools, a short system prompt, no permission system, no sub-agents, no plan mode; everything
else comes from extensions (TypeScript loaded into its process), skills, prompt templates and themes, shared as npm
or git packages. One loop behind a terminal UI, a print mode, a JSON event stream, an RPC mode over standard input
and output, and an SDK. Around it: `pi-ai` (one API over some forty providers), `pi-durable` (a harness that commits
every step before showing it and picks a turn up after a crash), `pi-codemode` (model-written scripts in a QuickJS
sandbox), `pi-mcp` (an MCP client), `pi-env` (tools on another machine over SSH, through a small Rust daemon),
evals, telemetry, and apps built on Chord, Earendil's object runtime. One of them, `p4`, is "one Pi per person": a
server on the person's computer with a worker per session and a page in the browser, which is Demido's shape.

## How its harness works (Read)

**Tools.** Four by default: `read`, `bash`, `edit`, `write`; `grep`, `find`, `ls` and `powershell` can be turned on.
- `read`: a file's lines from `offset`, at most `limit`, at most 2,000 lines or 50 KB, and when it is cut, how to go
  on ("continue with offset"); pictures go to the model as pictures.
- `edit`: **several replacements in one call** (`edits[]`, each matched against the file as it was, none
  overlapping). Each must match once. When the exact text is not there, it is matched again on a normalized view of
  the file (NFKC; spaces at the ends of lines removed; curly quotes, Unicode dashes and Unicode spaces made plain)
  and, if that matches once, the lines it touches are rewritten and every other line keeps its bytes. Windows line
  endings and a byte-order mark are kept as the file had them. It answers with a diff.
- `bash`: a timeout, the whole process tree ended on a timeout or a stop, the last 2,000 lines or 50 KB shown and the
  whole output saved to a file the model is told of.
- Writes to one file are queued one after another, because tools run in parallel.
- Each tool brings one line for the prompt's list and a rule or two ("Use read to examine files instead of cat or
  sed"), an output schema for scripts that call it, and asks for **strict JSON-schema sampling where the provider
  has it** ("prefer", not "require").

**The loop.** A turn is one model request and the tools it asks for. Tool calls are checked one by one, then run
together; a hook before each call can refuse it, one after can change its result, and a result can mark the run as
finished. **A message the person sends while the model works is not refused**: a "steering" message goes in after
the current turn, a "follow-up" after the run ends; stopping returns both to the editor. The transcript owns the
system prompt: a later system message replaces one named section of it, and a change in the tools is announced in
one, so the beginning of the conversation never changes and a provider's cache holds.

**The prompt.** A sentence on what pi is; the tools' lines; the rules the tools brought, plus "be concise" and
"show file paths clearly"; where pi's own documentation is; the folder's `AGENTS.md`, `CLAUDE.md` and the like,
loaded always ("treat instructions in a folder as untrusted input" is the advice, not a mechanism); the skills by
name and description only, their text read when one is used (the Agent Skills format); the working folder.

**Sessions and compaction.** A session is a JSON-lines file of entries in a tree: going back to an earlier entry
and going on makes a branch, and a session can be forked into a new file. Compaction starts when the context passes
the model's window less 16,384 tokens; the newest 20,000 tokens stay word for word, cut at the start of a request of
the person's (or, when one request is longer than that, inside it, with a second summary of its beginning). The
summary has a fixed form (Goal; Constraints and preferences; Progress: done, in progress, blocked; Key decisions;
Next steps; Critical context; "preserve exact file paths, function names and error messages"), and the next
compaction **updates the previous summary** instead of starting again. The files read and the files changed are
carried along mechanically. **A context overflow or an answer cut by length is compacted once and tried again.**

**Codemode.** A tool whose input is a JavaScript script, run in QuickJS compiled to WebAssembly, where the only way
out is `tools.<name>(...)`: the script calls tools, in parallel if it likes, and only what it prints reaches the
model. Scripts find tools with `api()` and a BM25 search; tools of MCP servers can be left out of the prompt
("deferred"), their servers listed one line each, and found from scripts. Small values can be stored between calls.

**Small and local models.** llama.cpp's router mode (many models, loaded on demand). **Chat models as classifiers**:
a question with its answers under one-token labels (letters for a choice, Yes and No, digits for a score), and the
answer read from the probabilities of those labels as the next token, normalized, with a confidence: no text is
generated. Its notes: raw probabilities are overconfident (a temperature softens them); the state is put twice, once
before and once after the questions, which helped small models; small models may obey instructions inside the
state. "Virtual models": a router that picks a real model for each request.

**Trust and safety.** No permission system: "containerize or sandbox Pi". A folder's own settings, MCP servers,
extensions and skills load only once the folder is trusted (asked once, remembered); its `AGENTS.md` loads either
way.

## Beside Demido

| | pi | Demido now |
|---|---|---|
| Who it is for | capable models, mostly providers' | small models on this computer first (research note 13), providers' too |
| Asking for a tool | native tool calls, strict schema where offered | two questions: "a tool, or none?" as a few tokens of JSON held to a schema, then the answer as plain text (L) |
| Edit | several edits, fuzzy fallback, line endings kept, a diff | one exact edit; a hint when only the spaces around differ; Windows line endings not handled |
| Read | 2,000 lines / 50 KB, how to go on, pictures | 300 lines / 20 KB from a line; no pictures |
| Command output | the end shown, the whole in a file | chosen by rules: the lines about something going wrong, then the end, then the start, repeats folded; the whole through `read_output` (Demido's is the better one) |
| Permissions | none; containerize | each tool's reach decides what is asked; a sandbox on every system (T) |
| A message while it answers | queued: steering or follow-up | refused ("wait for it, or stop it") |
| Compaction | fixed form, updated in place, files carried, retried on overflow | free notes of 400 tokens with the earlier notes given again (K35); no retry on overflow |
| The folder's AGENTS.md | always in the prompt | not read |
| Many tools (MCP) | deferred, namespaces, search | every tool listed with the request |
| An answer cut by a restart | picked up again (Durable) | marked stopped, with a note |
| Several tools in one step | parallel calls; codemode scripts | one at a time; chains rarely happen by themselves (PLAN, wave 2) |
| Extensions | TypeScript in its process, all of the person's permissions | tools as signed WebAssembly components with only what they ask for (C, T) |

Already in both, so nothing to take: the llama.cpp router (K22), a decision held to a JSON schema (`turn.rs`), skills
in the Agent Skills format, MCP servers (C14–C16), output too long kept and readable on demand.

## What Demido should take, most useful first

1. **The tool decision read from label probabilities**, as pi's chat-model classifiers do. "Does the request need a
   tool? Yes or No" and then "which: A, B, C…" become one forward pass each, read from the next token's
   probabilities: no JSON to break, an answer even from the smallest model, and a **confidence**, so a doubtful "yes"
   can be treated as "no" (the cheaper mistake, research note 13). Only the arguments are still written. The same
   reading answers Demido's other yes-or-no questions (is this an answer or a refusal, does a result answer the
   request, should the chain go on: the "two tools in a row" question). llama-server gives the probabilities of the
   next token. **To be measured first**, as every wording here was, on the four test models, against today's JSON
   decision: right choices, "none" when none is needed, time. This is the one idea in pi made for small models.
   *Corrected by research note 43*: on JevBench a small chat model's own label probabilities are poorly calibrated
   (Qwen3 at 11 to 35 of 100), so the confidence is not free; a **decision model**, which Demido's runtime already
   serves (`/v1/systemone`), is the one to measure beside it.
2. **A sturdier edit**: Windows line endings and a byte-order mark kept; when the exact text is missing, the
   normalized match pi does (spaces at line ends, curly quotes, Unicode dashes and spaces), used only when it matches
   once; the answer showing what changed. Small models make exactly these slips. Several edits in one call only for
   providers' models: a small model's decision is held to 200 tokens.
3. **A message sent while Demido answers is kept, not refused**: sent after the answer (pi's follow-up), and, during a
   task list, taken in before the next step (steering). Stop still stops.
4. **A context overflow is compacted once and tried again**, for the runtime and for providers, instead of failing
   the turn.
5. **Compaction carries the files** read and changed, from the tools' own record, not from the model; for providers'
   models, pi's fixed form. For small models the present free notes stay until a trial says the form helps them.
6. **A folder's `AGENTS.md` and `CLAUDE.md`**, given to the model as the folder's notes, fenced as someone else's
   (T10), never as Demido's instructions; or as instructions only once the person says the folder is theirs to
   trust, as pi's project trust asks.
7. **Many tools shown by their group first**: an MCP server or a group of Demido's tools as one line, its tools shown
   only when it is chosen. It fits Demido's two questions and a small model's short list; providers' models also get
   a search over the tools.
8. **Codemode, later and for capable models**: a script in QuickJS (through WebAssembly, which Demido already runs
   for tools) that calls tools and prints only what matters. It gives "several tools in a row" to models that can
   write a script; models of 0.6 to 4 B are not expected to, so it waits for a trial with providers' models and the
   larger local ones.
9. **An answer cut by a restart, picked up again** ("Go on"), as pi's Durable does, instead of only marked stopped.
10. **Pictures read from the folder go to a model that sees** (with research note 38's models and U14), and the read
    tool saying where to go on when a file is cut.
11. **Demido's trials as a suite**: the trial scripts in `core/dev` that shaped the loop, run again on the four
    models whenever a wording changes, with the numbers kept, as pi's evals do for its prompts.

## What Demido does not need

- **Extensions as code in the harness's own process**, with all of the person's permissions. Demido's tools are
  signed WebAssembly components with only what they ask for; pi's way is the opposite of Demido's (T, C5).
- **No permission system, "containerize it yourself".** Asking by reach and the sandbox on every system are what
  Demido is for.
- **The terminal: TUI, themes, keybindings, tmux and terminal setup.** Demido has its window.
- **npm and git packages of prompts, themes and templates; a slash command for everything.** Skills and tool
  packages cover what Demido needs.
- **Signing in with the person's Claude or ChatGPT subscription inside the harness.** Demido runs Claude Code and
  OpenCode as programs (U30), which keeps each service's own client and its terms (research note 41's lesson).
- **Parallel tool calls and the queue of writes per file.** Demido asks for one tool at a time, for small models;
  only if parallel calls come.
- **Cache warming**: re-sending a request before a provider's cache expires, so that it stays. It is paid for each
  time; Demido's local runtime keeps its own cache. Not without the person's say, and not now.
- **System-prompt sections replaced mid-conversation.** Demido reaches the same end another way: the first message
  never changes and the tools come with each request (L4).
- **A tree of branches in a session.** Saying a message again and editing it (rewind) do what the person needs;
  a tree is for few.
- **Virtual models** wait for choosing a model by Demido's own measurements (IDEAS 120): the same idea, decided there.
- **Chord, p2, p4's desktop shells, Cloudflare sandboxes, telemetry, pi-env.** Earendil's own infrastructure. `p4`
  confirms Demido's shape (a server per person, a worker per session, a page in the browser) and adds nothing to take
  now; tools on another machine over SSH are for later, if ever.

Sources: [earendil-works/pi](https://github.com/earendil-works/pi) at `e7138f1`, in particular
`packages/coding-agent/src/core/tools/`, `system-prompt.ts`, `compaction/compaction.ts`, `docs/codemode.md`,
`docs/compaction.md`, `docs/llama-cpp.md`, `docs/security.md`, and `packages/agent/README.md`.
