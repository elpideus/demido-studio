# 44. A desktop of windows

Written 2026-12-07, at the owner's word: "I want you to take Demido Studio and transform it into a full OS Desktop like
interface, meant to be used maximized or full screen. … The UI should be made of draggable, pinnable and freely
resizable Windows. Dragging a window out of Demido Studio should un-dock it from the main window … windows' positions
and sizes should survive restarts …", with a file manager and an Obsidian-like vault with a graph, one shared browser
whose tabs are grouped by session, the messaging, schedules and characters Demido has, and themes that can move and
resize things. Read the same day: JetBrains' Islands theme (its blog posts and its plugin SDK page), dockview's
documentation and issues, daedalOS's (MIT) stack, Tauri 2.13's own source (`NewWindowResponse`), the W3C draft and
Chrome's guide to the Window Management API, Obsidian's help on how it stores a vault, force-graph and cosmos.gl, and
CodeMirror 6 live-preview projects; and Demido's own window (`apps/web/src/app`), its browser decisions (Z) and its
motion (A10, A15). How sure: **Read** throughout; nothing built or tried yet.

## What the pieces are (Read)

**Islands.** JetBrains' default look since 2025.3: every part of the window (the editor, each tool window, the
panels) is its own rounded island, radius 10 px, on a slightly darker ground, with a gap between them; tool windows
can take a shade of their own. It is a look, not a toolkit: islands of Demido's own tokens (A3's greys, A4's one
green, A7's type), on the canvas `#141414`.

**Windows in a web page.** Two ways in use:
- *Docking* (dockview, MIT, zero dependencies): tabs, splits, floating groups and **popout windows**, the whole layout
  saved and restored as JSON. A popout is `window.open` with the panel moved into it, so it stays the same live app.
  Its known edges: popouts reopen asynchronously; a page refresh with a popout open once reopened it twice (issue
  #851); the browser may block the window, and dockview says so with an event.
- *Free windows* (daedalOS, MIT: react-rnd for moving and resizing, Framer Motion for motion): an OS desktop, windows
  anywhere, over each other.
The owner asks for the second: free windows, over a desktop. Snapping to halves and corners, and tiling, give the
first's order when wanted.

**Out of the main window.** A page can open a window and draw into it: the same JavaScript, the same state, the
window's own document. In the desktop shell, Tauri 2.13 answers a page's `window.open` with a real window of the
system, **related to the page that opened it** (`NewWindowResponse::Create`, on Linux a related WebKit view), so it
shares the page's scripts as a browser's popup does; today the shell refuses every new window (F6). In a browser,
`window.open` with `left`, `top`, `width`, `height`; on another screen through the Window Management API
(`getScreenDetails`, Chromium, asked once: "open and place windows on your screens"). After a restart a browser blocks
a window no click opened: there the windows wait for one press ("Open your 2 windows again"); the shell opens them
itself, where they were.

**A vault.** A folder of Markdown files with YAML properties at the top (`aliases`, `tags`), `[[links]]`,
`![[embeds]]`, callouts and `#tags`, and Obsidian's own settings in `.obsidian/`, which other editors leave alone.
Obsidian's editor is CodeMirror 6, which Demido already uses (`@codemirror/*`); its live preview (the Markdown marks
hidden away from the line being written) is closed source, and open ones of the same idea exist (MIT: silkdown,
codemirror-live-markdown, codemirror-markdown-hybrid), all walking the Lezer Markdown tree. A graph of notes: SVG
fails past a few thousand nodes; canvas (force-graph, MIT, shown with about 75,000 elements) or WebGL (cosmos.gl,
MIT) hold.

## What Demido has already

- Every screen is a *feature* with its own routes (`registry.ts`): Sessions, Schedules, Models, Tools, Characters,
  Voice, Email, WhatsApp, Telegram, Discord, Markets, Providers, Setup, Settings. Each can run in a window under a
  router of its own (react-router's memory router), unchanged inside.
- The core is the truth for everything (L2): two windows showing one session already agree, through the core's news.
- Motion is decided (A10, A15): springs, interruptible for anything dragged, under 300 ms.
- A file editor (CodeMirror), a folder panel per session, artifacts.
- The browser: Chrome for Testing, headless, driven over a pipe; **a context of its own per session, emptied when
  Demido stops** (Z3); the person sees it live and drives it (Z12, Z13), with marks (Z15); it may use the person's own
  sign-ins, asking (Z19).

## The plan, in waves (for the owner to agree)

**Wave A: the desktop.** The window becomes a desktop: a dock of islands (what is open, what can be opened), windows
with a title bar of their own that are moved, resized from every edge and corner, snapped to halves and quarters,
maximized, minimized to the dock, pinned, and closed, each with its own place in the stack; every screen of today
opens as a window (several of one: two sessions side by side). The layout lives in the core, so it survives a
restart, and on each computer its own. Dragged past the edge of the main window, a window leaves it as a window of
the system, where it was dropped and at its size; dragged back in, or "Back in Demido", it docks again. After a
restart each comes back where it was, on its screen, at its size. Keys for all of it. Motion on A10's springs.
**Wave B: themes.** A theme is a file: its tokens (colours, radii, gaps, type) and its layout (where the dock is, the
windows a fresh desktop opens with, their sizes): it can move and resize things. Demido's dark one by default, a light
one, and any the person adds; shown live while chosen.
**Wave C: files and the vault.** A Files window: the places the person adds, the vault, each session's folder; open,
rename, move, drag between windows and into a session. A Vault window: Obsidian's Markdown (properties, links,
embeds, tags, callouts) in CodeMirror with live preview; backlinks; a graph (canvas, force-directed); search.
Obsidian: open a vault where it is, import one, or keep Demido's vault and an Obsidian vault in step both ways,
changes followed as they happen, a conflict kept as both copies. And the vault as models' memory: tools to search,
read and write notes, each change undoable as file changes are (T).
**Wave D: one browser.** One browser for every session, in a Browser window: tabs grouped and coloured by the session
that opened them, the person's own beside them; a session may open a tab for the person when asked. Sign-ins kept
between restarts (replacing Z3's empty context per session). The person may keep several sets of sign-ins (browser
profiles), choose the one a session uses, and tell a model to use one.
Messaging, schedules and characters, built already, come along as windows in wave A.

## What is the owner's to say

Answered on 2026-12-07: the recommendations, all five ("Keep the recommendations").

1. **The desktop in place of the rail and its pages**, or beside them as a mode. Recommended: in place; an address
   (`#/schedules`) still opens that window.
2. **"Pinned"**: kept above other windows (and, out of Demido, above other programs), or held where it is (not
   moved or closed by mistake), or both. Recommended: both, one press.
3. **"Sessions" in the browser**: Demido's sessions, each with its group of tabs, and, separately, sets of sign-ins
   (profiles) a session uses. Recommended as above.
4. **What Files reaches**: the whole computer, or only the places the person adds (with their home folder offered).
   Recommended: the places they add; a server reached from elsewhere then never shows a disk nobody chose.
5. **The vault**: in Demido's folder (with import and sync both ways to an Obsidian vault), or an Obsidian vault opened
   where it is. Recommended: both, the person choosing per vault.

Sources: [Islands, JetBrains, 2025-12](https://blog.jetbrains.com/platform/2025/12/meet-the-islands-theme-the-new-default-look-for-jetbrains-ides/),
[Supporting Islands](https://plugins.jetbrains.com/docs/intellij/supporting-islands-theme.html),
[dockview](https://dockview.dev/docs/overview/introduction), [dockview issue 851](https://github.com/mathuo/dockview/issues/851),
[daedalOS](https://awesome.ecosyste.ms/projects/github.com%2FDustinBrett%2FdaedalOS),
[Window Management API](https://developer.chrome.com/docs/capabilities/web-apis/window-management),
[W3C draft](https://www.w3.org/TR/window-management/),
[How Obsidian stores data](https://help.obsidian.md/Files+and+folders/How+Obsidian+stores+data),
[force-graph](https://unpkg.com/force-graph@1.49.6/README.md), [cosmos.gl](https://github.com/cosmosgl/graph),
[silkdown](https://sveltethemes.dev/magarcia/silkdown), Tauri 2.13's `src/webview/mod.rs` (`NewWindowResponse`).
