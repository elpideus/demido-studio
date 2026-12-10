# 52. The server with the computer

Written 2026-12-10, for wave 2's "starting with the computer" (the owner's order of 2026-12-04). The desktop app
already starts with the computer when asked (DECISIONS F19: a login item on macOS, the Run key on Windows,
`~/.config/autostart` on Linux, through Tauri's own plugin, opening in the tray). What had no way to start with the
computer is the server on its own: a computer without the desktop app, a server reached from elsewhere (F14 to F18),
or the owner's own way of running Demido, a `demido serve` started by hand. How sure each line is: **Read** or
**Tried**, as marked.

## What each system offers (Read)

- **Linux, with systemd** (nearly every desktop and server: CachyOS here, Ubuntu, Fedora, Debian, Arch): a user
  service, `~/.config/systemd/user/demido.service`, started by the person's own service manager when they sign in
  (`WantedBy=default.target`), restarted if it fails (`Restart=on-failure`), its output in the journal
  (`journalctl --user -u demido`). "Enabled" is a link in `default.target.wants/`, which is all `systemctl enable`
  makes for such a unit. A user service starts before the person signs in only when their user "lingers"
  (`loginctl enable-linger`): for a server with nobody at it, asked for on purpose.
- **Linux without systemd**: the desktop's own autostart, `~/.config/autostart/<name>.desktop` (XDG Autostart, what
  the desktop app's plugin writes): started with the graphical session, and only there.
- **macOS**: a launch agent, `~/Library/LaunchAgents/<label>.plist`, loaded by launchd at sign-in (`RunAtLoad`),
  started again if it fails (`KeepAlive` with `SuccessfulExit` false).
- **Windows**: the Run key of the person's own registry (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`), as
  the desktop app uses. `demido.exe` is a console program, so started from there it would open a console window at
  every sign-in. Microsoft documents no way for a console program to start with none from the Run key; a scheduled
  task run "whether the person is signed in or not" opens none but cannot read what Windows keeps for the person
  (their saved keys), so it is not one. What Windows's own pseudo-console uses, and people report working, is
  `conhost.exe --headless <program>`: the program gets a console nobody sees. A Terminal specification proposes a
  "detached" console allocation policy for exactly this; not shipped as far as found.

## What Demido does (DECISIONS F20)

A setting beside the desktop app's, "Start the server with the computer" (`server.startWithComputer`, off by
default), and `demido start-with-computer on|off` for a computer with no window. The entry starts exactly the server
that made it: its own program, by its whole path; the folder of the window it serves, when that is not the one beside
the program; Demido's folder (`DEMIDO_HOME`) when one is set (on Windows as `serve --home`: the Run key carries no
environment). `serve --if-not-running` ends quietly when a server
already answers, so an entry never fights a server started by hand or by the desktop app. A server keeps its entry
pointing at itself each time it starts, and takes it out when the setting is off.

## Tried

On this computer (CachyOS, systemd 262), without touching the owner's own service manager, with a stand-in folder for
the entry (`core/dev/start-with-computer-trial.sh`): the unit written and enabled, and systemd's own
`systemd-analyze --user verify` finding nothing wrong with it (the repository's path has a space, which the unit
quotes); the server started as the unit's `ExecStart=` would start it, and a second start ending quietly ("nothing to
start"); turned on and off through the setting as the window does; an entry spoiled by hand (a program that is not
there) put right when the server started with the setting on; and the switch in the window's Settings writing it and
"Reset to default" taking it out. The checks' machines write it in each system's own place (the Run key, a launch
agent, a user service) and take it out again; they are thrown away after.

**Not tried:** a real sign-in starting it, on any system; whether Windows shows any window at sign-in with
`conhost.exe --headless`; launchd loading the agent.
