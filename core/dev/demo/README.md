# A Demido that has been lived in

A throw-away Demido full of made-up content, to look at every screen, try it and photograph it.

    core/dev/demo/up.sh <demido program> <ui dist folder> <port> [empty|some|full|awkward]

The program must be a **debug** build (it listens to the `DEMIDO_DEV_*` stand-ins); the folder is a built window.
`full` (the default) takes about a minute to fill. It prints a sign-in link and runs until Ctrl+C, which stops all of it.
Its home is a new folder under the temporary folder, removed on stop; `DEMIDO_DEMO_DIR=<folder>` keeps it.
Your data folder and port 7341 are refused; `HOME` is made up too. Needs python3, node, openssl, curl, chromium.

Pictures of every screen, light and dark, at 1440x900 and 1280x720, with console errors and what is too wide:

    node core/dev/demo/look.mjs <demo folder> <pictures folder> [--screens a,b] [--size 1440x900] [--theme light]

Nothing leaves the computer: stand-ins on <port>+1000, +1001 and +1002 answer for the providers, Discord and the
market, model-search and release sites and the MCP registry; Demido's proxy refuses all else (`grep refused <folder>/logs/outside.log`).

Parts: `seed.py` (the API first, then rows and files), `content.py` (words, pictures, documents), `stand_ins.py`.
A column the database no longer has stops `seed.py`, which says which.
