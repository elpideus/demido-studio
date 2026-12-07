"""Closes a window as a window manager does when its close button is pressed: WM_DELETE_WINDOW, sent to it. For the
desktop app's trial on a virtual screen, which has no window manager (core/dev/desktop-trial.sh keep).

    python3 -I core/dev/window-close.py :77 <window id from xdotool search>
"""
import sys
from Xlib import X, display
from Xlib.protocol import event
d = display.Display(sys.argv[1])
win = d.create_resource_object('window', int(sys.argv[2]))
protocols = d.intern_atom('WM_PROTOCOLS')
delete = d.intern_atom('WM_DELETE_WINDOW')
ev = event.ClientMessage(window=win, client_type=protocols, data=(32, [delete, X.CurrentTime, 0, 0, 0]))
win.send_event(ev, event_mask=X.NoEventMask)
d.flush()
print('sent')
