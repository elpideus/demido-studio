#!/usr/bin/env bash
# The desktop shell, tried without touching the person's own screen (plan item 10, DECISIONS F): in a virtual
# screen (Xvfb) with a D-Bus of its own, against a scratch home on port 7399. With no core running there, the
# shell starts one, signs in and shows it. With `probe`, the window's page is the page-frame trial's
# (core/dev/page-frame-trial): a page a model gave, in its frame, tries every way out, towards listeners on this
# computer, which says whether WebRTC reaches them from the shell's webview (IDEAS 142). A picture of the window
# is kept, and what reached the listeners is printed. With `notice`, the shell is given one notice of the core's
# in its news (a canned `notice.new`, through a stand-in for `demido events --follow`: a real run needs a
# model), a stand-in notification server (core/dev/notices-stand-in.py) writes down the notice and clicks it,
# and the window's address afterwards says whether the click opened the run's session. With `autostart`, the
# setting "Start with the computer" is on when the shell starts and turned off while it runs (DECISIONS F19):
# its entry among what the system starts at sign-in is looked for, in a home of the scratch's own.
# Needs: cargo build (core), cargo build (apps/desktop/src-tauri), pnpm app:build, Xvfb, dbus-run-session, import.
# With `keep`, the app stays up on its virtual screen until Ctrl+C, to be driven (DISPLAY=:77 xdotool ...) and looked
# at (import -window root): the desktop of windows and windows out of Demido were tried this way (DECISIONS I5);
# core/dev/window-close.py closes a window as a window manager would.
# Usage: core/dev/desktop-trial.sh [window|probe|notice|autostart|keep] [picture.png]
#   WEBRTC=on   a development build of the shell with WebRTC on: the control, to show the probe would see it.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
MODE="${1:-window}"
PICTURE="${2:-}"
D="$REPO/core/target/debug/demido"
SHELL_BIN="$REPO/apps/desktop/src-tauri/target/debug/demido-desktop"
[ -x "$D" ] && [ -x "$SHELL_BIN" ] && [ -f "$REPO/apps/web/dist/index.html" ] || { echo "Build the core, the shell and the window first." >&2; exit 1; }
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/demido-desktop-XXXXXX")"
PICTURE="${PICTURE:-$SCRATCH/window.png}"
mkdir "$SCRATCH/home"
export DEMIDO_HOME="$SCRATCH/home" DEMIDO_VAULT=file DEMIDO_CORE="$D"
"$D" settings set server.address 127.0.0.1:7399 >/dev/null
if [ "$MODE" = autostart ]; then
  # Never the person's own ~/.config/autostart: the library that writes the entry goes by $HOME alone (not
  # XDG_CONFIG_HOME), so the shell is given a home of the scratch's own. Tried without it once (2026-12-05):
  # the entry was written into the person's folder and taken out again three seconds later.
  SHELL_HOME="$SCRATCH/shell-home"
  mkdir -p "$SHELL_HOME"
  "$D" settings set desktop.startWithComputer true >/dev/null
fi
if [ "$MODE" = probe ]; then
  cp -r "$REPO/apps/web/dist" "$SCRATCH/ui"
  # After signing in the window goes to "/", which is then the probe's parent page.
  cp "$HERE/page-frame-trial/parent.html" "$SCRATCH/ui/index.html"
  cp "$HERE/page-frame-trial/parent.js" "$SCRATCH/ui/"
  cp "$HERE/page-frame-trial/probe.html" "$SCRATCH/ui/probe.txt"
  export DEMIDO_UI_DIR="$SCRATCH/ui"
  python3 -I "$HERE/page-frame-trial/catch.py" "$SCRATCH/caught.log" &
  CATCH=$!
fi
SHELL_CORE="$D"
if [ "$MODE" = notice ]; then
  # The real program for everything but the news, which is one notice of a run that failed, six seconds in.
  cat > "$SCRATCH/demido" <<WRAP
#!/usr/bin/env bash
if [ "\$1 \${2:-}" = "events --follow" ]; then
  sleep 6
  echo '{"kind":"notice.new","subject":null,"data":{"seq":7,"at":0,"kind":"failed","title":"Morning report","text":"Failed. No model answered.","path":"/sessions/0195test-session","waits":false,"quiet":false}}'
  sleep 60
  exit 0
fi
exec "$D" "\$@"
WRAP
  chmod +x "$SCRATCH/demido"
  SHELL_CORE="$SCRATCH/demido"
fi
DISPLAY_NO=77
Xvfb ":$DISPLAY_NO" -screen 0 1280x900x24 -nolisten tcp > "$SCRATCH/xvfb.log" 2>&1 &
XVFB=$!
finish() {
  "$D" stop > /dev/null 2>&1 || true
  kill "${SHELL_PID:-}" "${CATCH:-}" "$XVFB" 2>/dev/null || true
  wait 2>/dev/null || true
  rm -rf "$SCRATCH/home" "$SCRATCH/ui"
}
trap finish EXIT INT TERM
sleep 1
export DISPLAY=":$DISPLAY_NO"
unset WAYLAND_DISPLAY
cat > "$SCRATCH/in-the-bus.sh" <<RUN
#!/usr/bin/env bash
if [ "$MODE" = notice ]; then python3 -I "$HERE/notices-stand-in.py" "$SCRATCH/notices.log" & sleep 1; fi
${SHELL_HOME:+HOME="$SHELL_HOME" XDG_CONFIG_HOME="$SHELL_HOME/.config"} DEMIDO_CORE="$SHELL_CORE" DEMIDO_DESKTOP_WEBRTC="${WEBRTC:-off}" exec "$SHELL_BIN" $( [ "$MODE" = notice ] && echo --hidden )
RUN
chmod +x "$SCRATCH/in-the-bus.sh"
dbus-run-session -- "$SCRATCH/in-the-bus.sh" > "$SCRATCH/shell.log" 2>&1 &
SHELL_PID=$!
sleep "${WAIT:-14}"
import -window root -display ":$DISPLAY_NO" "$PICTURE"
echo "core: $("$D" status | head -1)"
echo "shell: $(kill -0 "$SHELL_PID" 2>/dev/null && echo running || echo ended)"
echo "picture: $PICTURE"
grep "^demido-desktop:" "$SCRATCH/shell.log" || true
if [ "$MODE" = notice ]; then
  echo "--- the notification server was given:"
  cat "$SCRATCH/notices.log" 2>/dev/null || echo "nothing"
  grep "^demido-desktop: opened" "$SCRATCH/shell.log" || echo "no session opened"
fi
if [ "$MODE" = autostart ]; then
  echo "--- started with the computer, the setting on:"
  ls "$SHELL_HOME/.config/autostart" 2>/dev/null && grep -h "^Exec=" "$SHELL_HOME/.config/autostart/"* || echo "no entry"
  "$D" settings set desktop.startWithComputer false >/dev/null
  sleep 3
  echo "--- and turned off while it runs:"
  ls "$SHELL_HOME/.config/autostart" 2>/dev/null | grep . || echo "no entry"
fi
if [ "$MODE" = keep ]; then
  echo "The app is on display :$DISPLAY_NO, its core on 127.0.0.1:7399, its home $DEMIDO_HOME. Ctrl+C ends it."
  wait "$SHELL_PID" || true
fi
if [ "$MODE" = probe ]; then
  echo "--- reached the listeners:"
  grep -v listening "$SCRATCH/caught.log" || echo "nothing"
fi
