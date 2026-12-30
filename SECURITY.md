# Security

## Reporting a problem

**Please do not write the details in a public issue.** On the project's GitHub page, open **Security**, then **Report a vulnerability**:
only the maintainers see what you send there. If that button is not there,
[open an issue](https://github.com/elpideus/demido-studio/issues/new) that says only that you have a security problem to report, with
nothing about what it is, and you will be told where to send it.

What helps: the version (`demido --version`), your system, what you did, what happened, and what an attacker could gain by it. Never send
your own keys, conversations or database.

Only the newest release is mended. Fixes are named in the [changelog](CHANGELOG.md) once they are out, with your name if you want it there.

Demido is a free project: there is no money for rewards.

## What Demido is meant to withstand

Demido gives language models tools, and models, small ones above all, do what the last thing they read tells them. So nothing here rests on
a model behaving well. These are promises; anything that breaks one is a security problem:

- **A model does not go beyond the level you chose** for its session. Whether something needs your yes is decided by code, from what the
  tool does, never by the model or by text it read.
- **The question you are asked says what will really happen.** It is written from the request itself, never by the model.
- **File tools stay in the session's folder.** Programs a model runs are shut in a sandbox (bubblewrap on Linux, Seatbelt on macOS, a user
  of its own on Windows) with that folder and no network; where there is no sandbox, you are told so in the question.
- **What other people wrote is data**: pages, mail, chats and files cannot give a model rights it did not have.
- **Nobody reaches your Demido but you.** It answers only this computer until you open it to others, then only over HTTPS and only to
  devices you let in. A web page in your browser cannot use it either.
- **Keys and passwords do not leave their place.** They are kept in your system's keyring, are never shown again, and are not in the log.
- **An update is installed only when the project's key signed it**, and tools others make only when their publisher's did.

## What it does not withstand

- **Autonomous** asks only where a yes would reach further than the session. It sends mail and chat messages without asking. A model at that
  level that obeys a page or a message it read can write to someone, or send what it has read to any address. It is for sessions that hold
  nothing you would mind losing.
- A program that already runs as you, or a person with your unlocked computer: it can read what you can read.
- The services you connect (a model provider, your mail, your chats) see what you send them.
- The builds are not signed for Windows or macOS yet: see [installing](docs/INSTALL.md#why-your-system-warns-you).
