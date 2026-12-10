# 51. A picture with "Change this", and pictures for the programs

Written 2026-12-10, for wave 2's "pictures to a provider's model" (the owner's order of 2026-12-04) and the half of
"Change this" it was owed: the owner asked to be able to give a screenshot or a picture with the words of a change,
in a new session or one that exists. Pictures with a person's message were built before (DECISIONS L27): to the
runtime on this computer and to providers, in the OpenAI form or as Anthropic's blocks, and refused for a model known
not to read them. Two things were missing: Change this took words only, always into a new session; and Claude Code
and OpenCode sessions took no pictures at all (U25), though Change this was tried with Claude Code (I21). How sure
each line is: **Read**, **Tried** or **Measured**, as marked.

## A picture of the part pointed at

Three ways to have it:

1. **Drawn by the page itself**: the part's elements, with their styles, put into an SVG `foreignObject`, drawn into
   a canvas, read back as a PNG. No question to the person, no permission, the part alone. Libraries do this well:
   all MIT with no dependencies (npm, read 2026-12-10): `modern-screenshot` 4.7.0 (29 KB minified), `@zumer/snapdom`
   3.10.0 (347 KB), `html-to-image` 1.11.13, and `html2canvas-pro` 2.6.6, which redraws rather than uses
   `foreignObject` (5.4 MB unpacked).
2. **The browser's screen capture** (`getDisplayMedia`): the person chooses a screen or window each time, in the
   browser's own dialog. Too much for one part of one window.
3. **The desktop shell's snapshot of its own view** (WebKitGTK's `webkit_web_view_get_snapshot`, WKWebView's
   `takeSnapshot`, WebView2's `CapturePreview`): exact, but only in the desktop app, and three systems' code.

The doubt about (1) was WebKit, the desktop app's engine on Linux and macOS: it used to mark a canvas as unreadable
once an SVG with `foreignObject` was drawn into it. **Tried**: WebKitGTK 2.54.4 (this computer's, the shell's
engine on Linux) on a virtual screen draws a styled element into a canvas through `foreignObject` and lets the page
read it back (the right pixel, a PNG). Then `modern-screenshot` on Demido's own window, a scratch home on this
computer, against each engine's own picture of the view:

| | Chromium (the browser pane) | WebKitGTK 2.54.4 |
|---|---|---|
| the dock | | drawn as the view shows it: icons, Demido's type, the divider, the version and its dot |
| the Sessions window (944 × 752 and 1,200 × 784) | 172 ms, as the view shows it | 937 ms the first time (Demido's fonts read and put inside), as the view shows it |

So the page draws it, with `modern-screenshot` (the smallest that does it well; loaded only when Change this is
used). **Not tried:** WKWebView on macOS and WebView2 on Windows (WebView2 is Chromium's engine).

What the picture shows: the window the part is in (or the part itself when it is in no window, the dock's for
instance), with the part outlined, so a model sees both what and where. Drawn at the window's own size in CSS pixels:
a window of 1,200 × 784 is a PNG of about 50 to 100 KB, far under the 5 MB L27 allows, and about 1,250 tokens for
Anthropic's models.

## Pictures for Claude Code and OpenCode

**Claude Code** (2.1.341, `-p --input-format stream-json`): its documentation shows only text in the message it is
given ("headless" and "agent-sdk/streaming-vs-single-mode", read 2026-12-10), and one report says a picture block made
an older version fail on Windows. **Tried** without anyone's login or money: Claude Code run with a scratch
configuration folder, a made-up key and `ANTHROPIC_BASE_URL` pointing at a stand-in for Anthropic's Messages API on
this computer, given a message whose `content` is a list of a text block and an image block (base64 PNG). The
stand-in received the request with the picture in it, whole (`image/png`, the same bytes). So a picture goes to
Claude Code as Anthropic's own image block in the message Demido already writes.

**OpenCode** (2.4.6, `opencode acp`): its answer to `initialize` says
`"promptCapabilities": { "embeddedContext": true, "image": true }` (**Tried**, with a scratch home). The Agent
Client Protocol's image block is `{ "type": "image", "mimeType": …, "data": <base64> }`. Whether the model behind it
reads pictures depends on the model the person chose in OpenCode; Demido cannot tell, so it sends them, and the model
says what it makes of them.

## In a session that exists

Change this starts a session of its own (I22), which lets the person say more there. Sending to a session that
exists instead is the same message: the person's words first, where the part is written, and the pictures. The
session keeps its own model; a session answering now gets it after its answer, as any message sent while it works
(L25).

## Not tried

A real model reading a picture: no model on this computer reads pictures, and a provider or Claude Code's plan would
be the owner's, at their word.
