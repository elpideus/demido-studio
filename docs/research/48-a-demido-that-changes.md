# 48. A Demido that changes when asked, and its wallpaper

Written 2026-12-07, after waves A to D of the desktop (research note 44). The owner: "models can add new windows (and
therefore new icons/items to the 'taskbar') as well as modify the already existent ones … transforming Demido Studio
into an ever-evolving user-customizable harness, in which users can just ask for their dream features/fixes/changes
instead of waiting for me to implement them", and "allow users (and models) to change the 'Wallpaper' of Demido
Studio (or use the system's one or from a list of preset abstract wallpapers or from a list of gradients and solid
colors)". What Demido has that this builds on, what others do, how it could be done, and what is the owner's to say.
How sure: **Read** and **Measured**, as marked.

## It is not too late

The desktop was made for it. Every window is a feature found by the registry (`app/registry.ts`: a folder, an
`index.tsx`, nothing listed by hand), the dock is drawn from that list, and themes are already data that a model
installs when asked, their CSS looked at by Demido's code and by a model first (DECISIONS I7). A page a model made
already runs in a frame of no origin of its own (Q15). Demido already runs MCP servers (C14 to C18) and tool
packages (C5). Demido is GPL-3.0 and its repository is public, so the person may change their copy of it, and the
source can travel with a release.

## What others do (Read)

- **MCP Apps** (`io.modelcontextprotocol/ui`, the first official MCP extension, stable since 2026-01-26): a view is
  an HTML resource (`ui://…`) linked to tools; the host shows it in a sandboxed frame whose origin is not the host's,
  with a content policy built from the domains the view declares; the view and the host talk JSON-RPC over
  `postMessage` (the view calls tools through the host, sends a message to the conversation, asks for a link to be
  opened); the host checks and logs each message. Claude, ChatGPT and others show them. A model-made window that
  speaks this is also a window an MCP server can bring, and the other way round.
- **Claude's artifacts with capabilities**: a page declares what it needs (storage, asking a model, files, the
  person's connectors); the viewer grants each, asking at first use, and the page asks for it by name
  (`claude.use("db")`), getting nothing when it is not granted.
- **Obsidian's community plugins and VS Code's extensions** run with the program's whole power; Obsidian keeps them
  off ("restricted mode") until the person turns them on, and says so plainly.
- **Plasma 6 has no call that gives the wallpaper** (KDE bug 506083 asks for one; the old D-Bus query no longer
  answers). It is in `~/.config/plasma-org.kde.plasma.desktop-appletsrc`: for each desktop containment, its plugin
  (`wallpaperplugin=org.kde.image`) and `[Containments][N][Wallpaper][org.kde.image][General] Image=`, a path, a
  `file://` address, or a wallpaper package's folder (`contents/images/<w>x<h>.png`, and `images_dark/`). A
  slideshow's `Image=` lags behind what is shown. GNOME keeps `picture-uri` and `picture-uri-dark` in
  `org.gnome.desktop.background`; macOS gives `NSWorkspace.desktopImageURL(for:)` for each screen; Windows gives
  `SystemParametersInfo(SPI_GETDESKWALLPAPER)`. The `wallpaper` crate (3.2) reads most of these.

## Measured here

On this computer (Plasma 6.8.3, Wayland) the file holds several desktop containments, one per screen and activity,
each with its own `Image=`: one a path in `/usr/share/wallpapers/`, another a `file://` address of a picture in the
person's Pictures folder, with a slideshow group beside it. So "the system's wallpaper" means: the containment of the
current activity on the first screen, read again when the file changes.

## How it could be done: three layers

**1. The wallpaper.** A setting the core keeps (`appearance.wallpaper`), the same in every window: Demido's ground
as now; **the system's** (read by the core from the computer it runs on, as above, served to the window, read again
when it changes; a window on another computer is told that it is the core's computer's, as the system accent is);
**Demido's own abstract wallpapers** (a dozen, made here as SVG, each with a dark and a light form, so nothing is
downloaded and nothing is anyone else's); **gradients** (a list, and the person's own stops and angle); **solid
colours** (a list, and any colour); **a picture of the person's** (from a file, a place, or one a model found).
How it fits (fill, fit, centre, tile) and how much it is dimmed in dark mode. A theme may name a wallpaper and the
person's own choice wins. A model sets it with a tool, `set_wallpaper`, without asking (it changes nothing but how
Demido looks, and the toast that says so has Undo); a picture from the internet comes through Demido's reader,
checked to be a picture and no larger than it needs to be.

**2. Windows that models make (apps).** An app is a package: a manifest (its name, its icon, where it sits in the
dock, what it asks for) and its page, and optionally its own tools (C5). It runs as a window like any other, in a
frame with no origin of its own and a policy that lets it reach nothing by itself, and talks to Demido over ~~MCP Apps'
protocol~~ Demido's own messages (the owner, at "Start wave F": "Do we really have to use MCP Apps? We are already
using our own Tools... wouldn't making our own system make more sense?" It does: MCP Apps is a view calling its own MCP
server's tools and posting to a chat; what an app needs is Demido's own (its data, the person's models, their
sessions, chosen sites), which MCP Apps does not name. pi, too, keeps MCP out of its core and offers its own
extensions. A view an MCP server brings can be shown later, by an adapter onto these same messages). What it may do it declares, and the person grants each when it is added, and may take back in Settings:
keep its own data (in the core), ask one of the person's models, read the sessions and send to one, read or write in a
place the person names, reach given sites through Demido's proxy (the public internet only), notify, open a window.
A model makes one when asked (`make_app`), changes one (`change_app`), and each version is kept so that any can be
undone. Before a version is used, Demido's code reads it (what it asks for, where its page sends anything) and one of
the person's models looks at it, as with a theme; the person says yes, seeing what it asks for. Apps are files, so
they can be shared; one from someone else is looked at the same way. An MCP server's views show in the same frames.

**3. Changing Demido's own windows, in place.** An app beside Demido's windows cannot fix a bug in the Sessions
window, or move its button. ~~A copy of the window's source, changed in a session and built by Demido apart~~ (built
first as DECISIONS I17 to I20, then struck: the owner meant a Demido that adapts while it runs, "without having to
copy the codebase over and run from a new codebase"). As built (I21 to I24): the window ships its own source beside
its build; the person says what they want ("move this button to the bottom right", "add a way to select them all",
"group these by date and let me sort them"), in any session or by pointing at the part with **Change this**; a model
reads that part's file and writes a new version of it; the core compiles that one file (oxc, no Node) and the window
swaps it in while it runs, with Undo. This code is not in a frame: it has the window's whole power, so a change is
made only for the person's own words, Demido's code reads every change, one that touches how Demido asks the person
is asked for every time, a part that breaks is put back at once, and Demido's own window, without any change, is
always at /demido/ (and `demido changes off` from a terminal). When Demido is updated, the changes are carried onto
its new window (a three-way merge); one that no longer fits is set aside for a model to make again from the person's
words. The core (Rust) is not changed this way: new abilities come as apps with tools (layer 2) or from the owner.

## Waves

- **E, the wallpaper**: the setting, the system's on Linux (Plasma, GNOME), macOS and Windows, a dozen of Demido's
  own, gradients and colours, a picture of the person's, `set_wallpaper`, Settings' picker drawn as small desktops.
- **F, apps**: the package, the frame and its protocol, what an app may ask for and the person's grants, the dock
  and Settings, `make_app` and `change_app` with versions and Undo, the looking-at before use, sharing as a file.
  ~~MCP servers' views~~ (not built: Demido's own messages instead, I14).
- **G, Demido changes in place**: the source beside the build, the parts swappable while the window runs, the core's
  compiler, Change this, the Changes window, Demido's own window at /demido/, changes carried across updates.

## What is the owner's to say

Waves F and G followed at the owner's word, on the same recommendations (DECISIONS I14 to I16, and I21 to I24 for G as the owner meant it; I17 to I20, a copy built apart, were struck). Wave E was started on 2026-12-07 ("Start wave E"), on the recommendations (DECISIONS I12, I13).

1. **Layer 3, changing Demido's own windows**: offered, with every change shown and approved first and Demido's own
   window always one press away, or only apps beside Demido's own windows. Recommended: offered, as above; without
   it, "fixes" to what exists cannot be asked for.
2. **The core**: never changed by models (recommended: new abilities come as apps with tools), or a later layer.
3. **Who starts an app**: only when the person asks (recommended), or also a model on its own, proposing one the
   person may accept.
4. **The wallpaper by a model**: without asking, with Undo (recommended), or asking each time.

Sources: [MCP Apps specification, 2026-01-26](https://github.com/modelcontextprotocol/ext-apps/blob/main/specification/2026-01-26/apps.mdx),
[MCP Apps, a guide](https://mcp.so/blog/mcp-apps-guide), [KDE bug 506083](https://bugs.kde.org/show_bug.cgi?id=506083),
[KDE bug 481741](https://bugs.kde.org/show_bug.cgi?id=481741),
[How to get the filename of the current wallpaper (KDE Discuss)](https://discuss.kde.org/t/how-to-get-filename-of-current-wallpaper/27640),
[the `wallpaper` crate 3.2](https://docs.rs/crate/wallpaper/latest).
