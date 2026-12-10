# 53. The rest of the browser's hands

Written 2026-12-10, for wave 4's "The browser a model drives: a model's own scripts, the network and console, pictures
for models that see (Z11); Z17's list" (the owner's order of 2026-12-04). Everything here was tried against the
headless shell Demido downloads (Chrome for Testing 158.0.8127.88, Linux), through its debugging protocol, by
`browser::tests::a_model_runs_its_script_and_reads_the_log_and_the_person_gives_files_copies_finds_and_zooms` and in
the window on a scratch server. How sure each line is: **Tried** or **Read**, as marked.

## What a page can notice (Read; the console's replay Tried)

Owner's decision Z18: Demido's browser does not say it is automated. Some sites' scripts look for the `Runtime`
domain being on: with it on, the browser describes what a page logs (to send it over the protocol), and a page can
catch it doing so through an object whose description runs the page's own code. `Network`, `Log`, the file chooser
held for the protocol (`Page.setInterceptFileChooserDialog`), a world of Demido's own (`Page.createIsolatedWorld`,
`addScriptToEvaluateOnNewDocument` with a world's name) and `Runtime.evaluate` on its own leave nothing a page can
see. So a tab is set up with those, and `Runtime` is turned on only when a model asks what that tab did.

**Tried:** turned on late, `Runtime` says again what the console kept before (`console.log` from the page's first
script, and the error a timer threw a moment after), so nothing of the page's start is lost by waiting.

## A page's errors and Demido's own world (Tried; the reason Read)

A listener for `error` in a world of Demido's own heard nothing of the page's errors: Blink gives an `ErrorEvent`
only to the world whose script threw it (`ErrorEvent::CanBeDispatchedInWorld`). Other events (`contextmenu`, `copy`,
`cut`) do reach a listener there, as extensions' content scripts rely on. So the errors come from `Runtime` with the
console; the right-click and the clipboard are heard in Demido's own world.

## A model's script (Tried)

`Runtime.evaluate` with `replMode` (what DevTools' console uses, for top-level `await` and redeclared `let`) gave back
every object as `{}`, whether asked by value or by a handle. Run plainly, inside a block, a script's last expression is
still its value and what it declares stays its own; a script that waits (`await`) or returns at the top is run again as
the body of an async function. An object is written out in the page itself, as JSON, a part of the page as its HTML.

## The person's hands (Tried)

- **Files for a page**: the held chooser names the field (`backendNodeId`); `DOM.setFileInputFiles` puts the person's
  files in it, the page's own `change` comes, and a script then reads the file's name and size. Dropped files go as a
  drag does (`Input.dispatchDragEvent` with the files' paths): the page's `drop` handler got them by name.
- **Downloads**: `Browser.setDownloadBehavior` (`allowAndName`, for each Private context too) keeps each file in
  Demido's own folder under the browser's name for it; `downloadWillBegin` names the frame, whose owner is known
  from the tab's target (a page's main frame has the target's id).
- **Copying**: a Ctrl+C sent with the editing command `copy` makes the page hear its `copy`; what it puts on the
  clipboard (`clipboardData`), or else the words chosen, is read back in Demido's own world and put on the person's
  clipboard by the window.
- **Input methods**: `Input.imeSetComposition` while words are put together, then `Input.insertText`: the field got
  the written words only.
- **A finger**: `Input.dispatchTouchEvent` start and end on a button pressed it, with no touch emulation turned on.
- **Zoom**: laid out at the view's size divided by the zoom, each pixel drawn that much larger
  (`setDeviceMetricsOverride`'s `deviceScaleFactor`): `devicePixelRatio` and `innerWidth` are what Chrome's own zoom
  gives (1.1, and 1164 for 1280).
- **Finding**: `window.find` in Demido's own world chooses the next match and scrolls to it; the count is the page's
  text's.

## Sound (Read)

The headless shell plays no sound: it has no audio output, Demido starts it with `--mute-audio`, and the protocol has
no way to capture a tab's sound (Chrome's tab capture is for extensions, which the headless shell does not run). A
page's sound would need Chrome itself, which Z1 left out for the person's sign-ins it keeps. Not built.
