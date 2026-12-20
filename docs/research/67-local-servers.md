# 67. A model starts a local web server and works with it

Written 2026-12-20, for brief 4.26 ("models can start a local server and work with the main modern web technologies in
an integrated way"). What was not known: how other harnesses let a model run a development server and look at it, and
how a server can run inside Demido's sandbox, which has no network at all (T14), and still be reached by the model's
browser and by the person. How sure each line is: **Read** (the projects' own pages or tool descriptions, that day),
**Tried** (here, on Linux).

## How others do it

- **Claude Code's desktop app** (**Read**, the descriptions of its own preview tools and its desktop page): servers are
  named in a file in the project, `.claude/launch.json` (a command, its arguments, a port); the model starts one by
  name, a running one is reused rather than started twice, it reads the server's output with a tool of its own, and the
  app opens the port in a browser pane that the model can read, click and screenshot. The server runs as the person,
  outside any sandbox. Research note 05 already marked that as what Demido should not copy.
- **OpenHands** (**Read**, its runtime documentation, mostly the older V0 pages): the agent works in a Docker
  container; a few ranges of ports are mapped from the container to the host, the agent is told which ports it may use
  for apps, and the window shows the app from there. A container brings its own network; ports are reserved in
  advance, not noticed.
- **Bolt / WebContainers** (**Read**, the WebContainer API's guides and README, and bolt.diy's code): Node runs inside
  the browser tab, with a network of its own. Nobody says which port: when a program inside starts listening, the
  container emits `server-ready (port, url)` and `port (port, "open" | "close", url)`, and the preview frame is pointed
  at the URL it gives. The point worth taking: **ports are noticed, not declared**, so any server works without the
  model or the person naming its port.

## What this means for Demido

The sandbox's network is empty, and that is a wall worth keeping: a program a model starts must not reach the internet
or other services on this computer (Demido's own API is one). But an empty network also means nothing outside can
reach a server in there. Three ways were weighed:

1. **Give the sandbox the computer's network for servers.** Rejected: the server could then reach every service on
   this computer and the internet, which is exactly what T14 shuts.
2. **A user-mode network stack with port forwarding** (slirp4netns, pasta). Rejected for now: one more program to
   find on the computer, and by default it lets the sandbox out to the internet, which then has to be shut again.
3. **A bridge through a file** (chosen). A Unix socket is a file: one made in a folder that is inside the sandbox is
   reachable from outside, whatever the network. Demido's own program starts first in the sandbox, starts the server,
   and listens on such a socket; each connection names the port it wants inside, and the bridge connects to it there.
   Asked port 0, it says which ports something listens on, read from the sandbox's own `/proc/net/tcp`, which shows
   only the sandbox's network. Demido asks every few tenths of a second at first, as WebContainers notice a port, and
   gives each port an address on this computer, `127.0.0.1:<free port>`, carried byte for byte through the bridge:
   live reload over a WebSocket, streaming and anything else HTTP does work, because nothing is read on the way.

The server itself still reaches nothing: no internet, no service of this computer. Demido's browser may open those
addresses, and only while the server runs, as the one exception to "only the public internet" (N3). A command a model
runs with `run_command` is in a sandbox of its own, so `curl localhost:3000` from there does not reach the server; the
model is told to open the address instead.

**Not the same on macOS and Windows.** Seatbelt could allow a server to listen on localhost, but then it shares the
computer's loopback: the rules would have to allow listening and refuse connecting out, and Demido would find the port
by other means (lsof). Windows shut loopback for the sandbox's user (T29), and a filter to let one port through would be
needed. Neither is built here; on both, servers are not offered and the model is told why.

**What the sandbox cannot give a server**: packages from the internet. `npm install` cannot run inside (no network), so
a project whose `node_modules` is missing cannot start its development server; the person installs them, or a server
that needs nothing (Python's `http.server`, Node's own `http`, a built site) is used. This is T14's limit, not a new one.

## Tried

**The bridge** (**Tried**, `crates/demido/tests/servers.rs`): `python3 -m http.server` started through the real
bubblewrap and `demido server-bridge`, its port noticed, a page read at the address outside; from inside, neither
1.1.1.1 nor a service of this computer (port 22) could be reached; the same command again was the same server; a stopped
server's address answered no more; a program that ended at once was told with its exit code and what it printed.

**The four test models** (**Tried**, `core/dev/servers-trial.sh`, 2026-12-20, RTX 3060, Autonomous so that no yes was
waited for). Two tasks in a fresh session each: a folder with a small website ("start a web server for it, then tell me
the title of its home page") and a folder with a Node server on port 3000 ("start the app in server.js, then tell me
what its /api/price address answers"). Done means a server was started and the answer holds what only the served page
holds. Five rounds, each changing one thing:

| Round | What changed | Done |
|---|---|---|
| 1 | as first built | 0 of 8 |
| 2 | a command that is not one goes back with the folder's own; a path alone or the inside port made the address outside | 2 (Qwen3 4B both) |
| 3 | the home page read by Demido as soon as it listens, given with the result | 4 (the two small Qwens named the site's title) |
| 4 | `run_command` given a server's command goes back at once, naming `start_server` | 4 |
| 5 | the paths the person named ("/api/price") read with the home page | **6** |

What went wrong first, and why each change: the models wrote a tool's name or an address where the command goes
(`start_server({"command": "start_server"})`, `"http://localhost:8000"`); ran `node server.js` with `run_command` and
waited two minutes for its time to run out; started the server and answered at once without reading it, once taking
"It printed nothing yet" for the page's title; and Qwen3 4B asked `read_page` for `/api/price` alone. In round 5:
Qwen3 4B did both and read the server itself; Qwen3 1.7B did both, the API after being turned from `run_command` to
`start_server`; Qwen3 0.6B named the site's title from the page Demido gave it, and failed the API (a reply that was not
the JSON asked for); Granite 3.3 2B did the API after being turned from `run_command`, and failed the site (it kept the
tool's name as the command, then tried `calculate` with the command). Each task took 2 to 9 seconds in round 5.

**In the window** (**Tried**, a scratch server): the bar above the message box while Qwen3 4B's server ran; What it
printed showed its two requests; Open in Demido's browser opened the session's tab at the address, and the page served
from inside the sandbox showed; Stop ended it.

**Not tried**: a real development server (Vite, Next) with its packages installed by the person, and its live reload
through the bridge; macOS and Windows (not built); a server left running for two hours (the idle stop has no test of
its own).
