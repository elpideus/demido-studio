# 47. One browser

Written 2026-12-07, for wave D of the desktop (research note 44), at the owner's word: "Start wave D", after the
request for "One shared browser … group their tabs". What Demido has (DECISIONS Z: one headless shell, a context of
its own for each session, emptied when Demido stops), what Chrome does with tab groups and profiles, and one
measurement. How sure: **Read** and **Measured**, as marked.

## What browsers do (Read)

- **Chrome's tab groups** are a name and a colour from a fixed nine (grey, blue, red, yellow, green, pink, purple,
  cyan, orange: `chrome.tabGroups.Color`), folded or not, a tab in one group at a time.
- **Chrome's profiles** are each a folder of their own (`--user-data-dir`): its cookies, storage, history and
  passwords; one browser process holds one such folder. Firefox's containers are cookie jars inside one profile.
- **A browser context** made over the debugging protocol (`Target.createBrowserContext`) is a container of
  Chrome's own: its own cookies and storage, kept in memory and gone when it is closed. That is what Demido gives each
  session today (Z3).

## Measured: what the headless shell keeps

`core/dev/browser-keeps-try.mjs` runs Demido's copy (chrome-headless-shell 158.0.8127.88) on a profile folder of its
own, opens a page of a site on this computer that sets a cookie lasting a day and writes local storage, closes the
browser (`Browser.close`), starts it again on the same folder and reads them: **both were there after the restart**
(`signed=yes`, `token=kept`). A context made in it started empty, as before. So a set of sign-ins kept between
restarts is a profile folder, and one browser process for each.

## What follows

- **Profiles**: the person's sets of sign-ins, each a profile folder in Demido's own (`programs/browser/profiles/`),
  each run as a headless shell of its own when something uses it, and stopped when nothing does. Demido makes one
  first ("Mine"); the person may make more ("Work"), rename them, and delete one, which deletes its sign-ins. Beside
  them **Private**: today's browser, an empty profile and a context of its own for each session, for work that must
  not touch the person's accounts.
- **One browser, grouped by session**: every session's tabs, and the person's own, in one Browser window, each
  session's tabs a group in a colour of Chrome's nine, chosen from the session; the person's own tabs a group of
  their own, in the profile they chose. A session uses one profile (Mine by default, as the owner asked: sign-ins
  kept, in place of Z3's empty context), changed from its browser or by a model the person tells to.
- **A session may open a tab for the person** (`show_page`): when they ask to see something, or when a page needs
  their sign-in (Z19): the model says so, and the page waits for them in the session's browser.

Sources: [chrome.tabGroups](https://developer.chrome.com/docs/extensions/reference/api/tabGroups),
[Chrome's user data directory](https://chromium.googlesource.com/chromium/src/+/main/docs/user_data_dir.md),
[Target.createBrowserContext](https://chromedevtools.github.io/devtools-protocol/tot/Target/#method-createBrowserContext).
