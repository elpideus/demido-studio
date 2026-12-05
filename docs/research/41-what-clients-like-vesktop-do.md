# 41. What clients like Vesktop do

Written 2026-12-05, at the owner's word: "You should look into projects like Vesktop to understand how to make
things properly." Read the same day: Vesktop's source (`Vencord/Vesktop`, GPL-3.0, last pushed 2026-11-29),
Dorion's (`SpikeHD/Dorion`, GPL-3.0, a Tauri app), and Ferdium's recipes (`ferdium/ferdium-recipes`, MIT, for
`ferdium-app`, Apache-2.0), through GitHub's API; press reports on WhatsApp Web's calls; a search on Tauri and
Chromium. How sure: **Read** for the sources; **Read (press)** for what the services shipped.

## What they do (Read)

None of them speaks a service's protocol. Each runs **the service's own web client** and builds what a desktop app
needs around it.

| | Vesktop (Discord) | Dorion (Discord) | Ferdium (many) |
|---|---|---|---|
| Engine | Electron (Chromium) | Tauri: WebView2 on Windows, WKWebView on macOS, **Chromium (CEF) on Linux** through a fork of `tauri-runtime-cef` | Electron, one web view per service |
| Loads | `https://discord.com/channels/@me` | `discord.com` | `web.whatsapp.com`, `web.telegram.org`, `discord.com/app`… |
| Says it is | an ordinary Chrome (`Mozilla/5.0 (X11; Linux x86_64) … Chrome/…`), so Discord treats it as its web client | the same | the same |
| Calls, video, screen share | Discord's own code, as in a browser; Vesktop adds a picker for screens and windows and, on Linux, the sound of what is shared (venmic, PipeWire) | Discord's own code; voice works on Linux only because the Linux build uses Chromium instead of WebKitGTK | each service's own code |
| What it adds | permissions (microphone, camera, screen) for Discord's own pages only, never for others; links open in the system's browser; a tray, the unread count on the icon, starting with the computer; global shortcuts (push to talk) through the desktop's portal on Wayland; deep links; Vencord (plugins and themes) | themes, plugins, profiles; the same permission rule (only the main web view, only microphone, camera, screen and notifications) | a "recipe" per service: a small script in the page that reads the unread count (WhatsApp's from its own IndexedDB, `model-storage`) and passes on notifications |

So what a service does, it keeps doing: calls, video, end-to-end encryption (Discord's DAVE, WhatsApp's Signal
calls), new features the day the service ships them. And the account looks like what it is: the person, in the
service's own client. Nothing has to be rebuilt when the protocol moves.

## What the services' web clients do now (Read (press))

- **WhatsApp Web** has voice and video calls: one to one from February 2026 (beta), group calls, a Calls tab and
  moving a call between devices from late July 2026, end-to-end encrypted.
- **Telegram Web** calls work in Chromium-based browsers; Firefox has none.
- **Discord's web app** has calls, voice channels, video and screen sharing, with DAVE.

## What Demido does today, beside them

Demido speaks each protocol itself, through unofficial libraries: WhatsApp as a linked device (`whatsapp-rust`, a
helper), Telegram through MTProto (`grammers`), Discord through its REST API and Gateway with the person's token
(G17 to G43). That gives what a web client cannot: its own window over all of them, in any browser and on a server,
and models that read, find and draft. It also means rebuilding, feature by feature, what the services' own
clients already do. Calls show the cost most: WhatsApp's voice calls were built on `whatsapp-rust`'s
reimplementation of WhatsApp's media (G42); Discord's would need `songbird` and DAVE (note 40); Telegram's have
no documented media at all. And an unofficial client is what the services' rules watch for (G2).

## What it means for Demido

1. **Calls, video and screen sharing belong to the services' own clients**, as in Vesktop: a window Demido
   opens on the service's own web client, in Chromium (WebKitGTK, the desktop shell's engine on Linux, does not
   carry Discord's voice, which is why Dorion moved to Chromium there), with Vesktop's rules: an ordinary
   Chrome's name, the microphone, camera and screen for that service's pages only, links out to the system's
   browser, a profile of its own per account in Demido's folder, the person signing in there as in any browser.
   Demido's own chat view keeps reading, writing, finding and models; its Call button opens the call there.
2. **The engine for those windows** is a full Chromium. Demido already fetches Chrome for Testing for models'
   browsing (Z1), headless only; the same source has the full browser, which can open a window for one site
   (`--app=`) and be driven over a pipe (Z2) to read an unread count or a call's ringing, as Ferdium's recipes do.
   The other road, Chromium inside the desktop shell, has no stable Tauri runtime yet: `tauri-apps/cef-rs` is
   the Tauri team's bindings, and the runtimes in use (Dorion's, OpenHuman's) are forks of a branch.
3. **What was reimplemented is reconsidered.** WhatsApp's voice calls through `whatsapp-rust` (G42) work against
   the stand-in and were never tried for real; WhatsApp Web now calls itself. Discord through `songbird` is not
   built. Telegram's calls are not reimplemented at all.

Sources: [Vesktop](https://github.com/Vencord/Vesktop), [Dorion](https://github.com/SpikeHD/Dorion),
[Ferdium recipes](https://github.com/ferdium/ferdium-recipes),
[WhatsApp Web calls, July 2026](https://9to5mac.com/2026/07/28/whatsapp-web-rolls-out-audio-and-video-calling-with-call-transfer-support/),
[WhatsApp Web calls, February 2026](https://9to5mac.com/2026/02/09/whatsapp-web-starts-rolling-out-voice-and-video-calls/),
[Telegram Web A in Firefox](https://bugs.telegram.org/c/4004/10),
[Tauri's CEF bindings](https://docsearch.algolia.com/mcp/docs/repo/tauri-apps/cef-rs).
