# 71. Demido's browser on Windows

Written 2026-12-21, at night, by Claude working alone on the owner's standing request. The owner marked "the browser on
Windows" for later (TODO, "The order the owner agreed on", point 4). DECISIONS Z2 drives the browser through a pipe,
never a port, and said Windows was not built because there the pipe is given as handles. This note finds out how
Chromium takes the pipe on Windows, and what else stood in the way.
How sure: **Read in Chromium's source** for how the pipe is given. **Tried on the checks' Windows machine** for the
rest (see the last section).

## How Chromium takes the pipe on Windows

On Linux and macOS, `--remote-debugging-pipe` reads on file descriptor 3 and writes on 4. Windows has no inherited
descriptors of that kind. Chromium's current source (`main`, read 2026-12-21) does this:

- `content/browser/devtools/devtools_agent_host_impl.cc`, `StartRemoteDebuggingPipeHandler`: on Windows it reads the
  switch `--remote-debugging-io-pipes`. When it is there, `AdoptPipes` splits it on the comma into exactly two parts:
  the browser's read end first, then its write end.
- `AdoptHandle` reads each part as an unsigned 32-bit number and takes it as a handle. It checks that the handle is a
  pipe (`GetFileType` gives `FILE_TYPE_PIPE`), then makes a C runtime descriptor of it (`_open_osfhandle`). If either
  fails, the pipe handler is not started and the browser is told the session is over.
- Without the switch, it falls back to descriptors 3 and 4 through `_get_osfhandle`. Only a program started by another
  C runtime that hands those descriptors over has them, so Demido does not use that path.
- ChromeDriver does the same from the other side (`chrome/test/chromedriver/net/pipe_builder.cc`). It makes two pipes
  with `CreatePipe` and no security attributes. It writes the browser's two ends as decimal numbers into the switch,
  and asks for only those two handles to be inherited. Its comment gives the reason this works: an inherited handle has
  the same number and rights in the program started.

So Demido does the same: two anonymous pipes, the browser's ends made inheritable, their numbers in
`--remote-debugging-io-pipes=<read>,<write>`, and `--remote-debugging-pipe` as on the other systems. The messages are
the same JSON objects ended by a NUL byte.

## Inheriting only those two handles

ChromeDriver names the handles a program may inherit, through a list given to `CreateProcess`
(`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`). Rust's standard library starts programs with inheritance on, and every handle
marked inheritable goes with it. Its way to give that list (`CommandExt::raw_attribute`, `spawn_with_attributes`,
`ProcThreadAttributeList`) is still nightly-only in Rust 1.100 (issue 114854). Rust's own handles are safe: it makes
them inheritable only while it holds a lock of its own.

Demido marks the two ends inheritable just before it starts the browser and closes them as soon as the browser has
them. The one leftover risk: a program another part of Demido starts in that same instant could inherit them too. That
would keep the pipe open after the browser ended. Demido already tells that the browser ended from the process itself
(`Cdp::running`), not from the pipe, so nothing would wait forever on it. When Rust's list is stable, Demido should
name the two handles instead (an idea for later, IDEAS).

## What else differs on Windows

- **The download.** Chrome for Testing builds the headless shell for `win64` and `win32` (stable 159.0.8154.112, read
  2026-12-21), but not for Windows on Arm. Demido offers it on 64-bit Windows on Intel or AMD only. Windows 11 on Arm
  could run the `win64` build through its emulation, but Windows 10 on Arm cannot, and neither was tried.
- **The program's name.** It ends in `.exe`. The unpacking already looked for that name.
- **The version.** Demido asks the program for `--version`, to send the name an ordinary Chrome of that version sends
  (Z18). Chrome itself does not answer that on Windows (it starts instead), so I first had Demido read the version from
  the note of its own copy there. The checks showed that the headless shell does answer on Windows ("Google Chrome for
  Testing 159.0.8154.112"), and that the note broke the test that drives a browser of its own, which has no note: it
  sent "HeadlessChrome". So Demido asks `--version` on every system, as before.
- **No console window.** The browser is started with `CREATE_NO_WINDOW`.

## What the checks showed

Until now the checks never started the browser: its tests skip unless `DEMIDO_TRY_BROWSER` names a headless shell, and
only this computer set it. The checks now have Demido install its own copy on each system (`demido browser install`
into a home of its own: Google's list, the download, its MD5, the unpacking) and point the tests at it.

The first run on the branch (run 50738290665, 2026-12-21), stable 159.0.8154.112 on each:

| System | Installed and checked | Tests that drive the real browser | `--version` |
|---|---|---|---|
| Linux (Ubuntu 26.04) | yes | 5 of 5 | "Google Chrome for Testing 159.0.8154.112" |
| macOS 26 | yes | 5 of 5 | not seen (the step used `timeout`, which macOS lacks), but the test of the name it sends passed, which needs it |
| Windows Server 2025 | yes | 4 of 5 | "Google Chrome for Testing 159.0.8154.112" |

On Windows the browser started through the inherited pipe and did everything the tests ask: a page opened after its
scripts ran, pressing and typing, only the public internet reached through Demido's proxy, tabs, sign-ins kept across a
restart, a model's script with its log, a file given to a page. The one failure was the version note above. A second
test failed there too, for a reason in the test itself: its stand-in of Google's list held a deliberately wrong
`win64` entry, written when no machine running it could be Windows. It is `win32` now.

The run after both fixes (run 50741840802): all five tests that drive the real browser pass on Linux, macOS and
Windows, and each answered `--version` with "Google Chrome for Testing 159.0.8154.112" (macOS too, once the step
stopped using `timeout`). Every other check passed as well.

## Not tried

- A person's own Windows computer: only the checks' machine, which is a server edition with no one signed in at its
  screen. The browser draws nothing on the screen anyway (it is headless), so this matters less than for the desktop app.
- Windows on Arm (not offered), and a Windows with an antivirus that holds a new program back on its first start.
