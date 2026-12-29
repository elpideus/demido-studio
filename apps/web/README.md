# Demido Studio web UI

One web app for two places: the desktop shell, and a browser talking to a Demido server. Every screen shows what a core
has; when none answers, the window says so and keeps trying.

```bash
pnpm install
pnpm core:dev       # a throw-away core on 127.0.0.1:7342; prints the link to open
pnpm app:dev        # in another terminal: http://127.0.0.1:5173, the window as it is being changed
pnpm app:build      # static files in apps/web/dist, and a check that nothing made up is in them
pnpm app:typecheck
pnpm app:test
```

`pnpm app:dev` hands `/api` and `/enter` on to the core (`vite.config.ts`). `DEMIDO_DEV_CORE` names another core than
`core:dev`'s, as `http://127.0.0.1:<port>`.

## How it is put together

| Path | Holds |
|---|---|
| `src/app/` | The shell: navigation rail, routes, the "Now" panel, toasts. `registry.ts` finds the features. |
| `src/desktop/` | The desktop of windows: the dock, the windows, the launcher, themes and layouts. |
| `src/features/<name>/index.tsx` | One feature per folder. It exports `feature`: its title, icon, route, screen and settings. |
| `src/features/settings/schema.ts` | The shape of a section of settings. |
| `src/data/core.ts` | The one place that talks to the core: finding it, asking it, hearing its news. `read.ts` keeps answers in order. |
| `src/data/settings.ts` | The person's settings: the core's, and those of this window alone. |
| `src/data/toasts.ts` | Notices. |
| `src/data/` (the rest) | What the screens follow of the core, a file for each part of it. |
| `src/ui/` | Thin React wrappers around the brand components. No styles of their own. |
| `src/styles/app.css` | Layout only. Look and tokens come from `brand/`. |
| `tests/` | How the window behaves, against a core made up in the test (`fake-core.ts`). |

## Changing things

- **Add a feature:** add a folder under `src/features` with an `index.tsx` that exports `feature`. It appears in
  the navigation, gets its route, and its settings show up in Settings. Nothing else needs editing.
- **Remove a feature:** delete its folder.
- **Add a setting:** declare it in the core (`core/crates/demido-core/src/settings.rs`): the Settings screen draws it
  from the core's description, under its section. To say where in the section it stands, name its id in the feature's
  `settings`. A setting that is about this window alone (how a chart is drawn) is described there in full, and stays in
  the browser.
- **Change how something looks:** change it in `brand/` (tokens or a component file). The kit page and the app
  both follow.

What does nothing yet wears the "Not built yet" marker, and nothing is shown that is made up.
