# Contributing

Thank you for looking. Demido is before its first release, and much of it still moves. The most useful things now are, in this order:

1. **Say what went wrong.** [Open an issue](https://github.com/elpideus/demido-studio/issues) with your system, what you did, what you
   expected and what happened. `demido log` prints the end of the server's log, without keys; read it before you paste it, since names of
   your files can be in it. A security problem goes [another way](SECURITY.md).
2. **Try it where nobody has**: Windows, macOS, an AMD or Intel graphics card, a screen reader, a language that is not English.
3. **Mend something small** and send a pull request.

For anything larger, open an issue first and wait for an answer, so that you do not build what is already being built or was decided
against. [`docs/DECISIONS.md`](docs/DECISIONS.md) holds every decision with its reason; a pull request that goes against one should say why
the reason no longer holds.

## Setting up

[What building needs](docs/INSTALL.md#from-the-source), then [running it and working on the window](README.md#run-it-from-the-source).
`pnpm core:dev` starts a throw-away Demido with a home and a port of its own, so that the one you use is never touched.

## What is asked of a change

- **It mends the cause**, not the place where it showed, and does one thing.
- **It has a test** that fails without it. Tests are named after what they show, in plain words.
- **It is tried in the real app**, by mouse and by keyboard, in light and in dark, in a small window (1280 × 720) and a large one, with
  nothing in it and with far too much in it.
- **It fits the look**: `brand/` holds the colours, the spacing and the parts (`pnpm brand:serve` shows them). The words of the window are
  plain, short, and say what happens.
- **It says what was not tried.** "Not tried on a Mac" is a good sentence.
- **Each dependency earns its place**, is the newest version, and has a licence that fits GPL-3.0-or-later (`pnpm licences`).
- **No keys, no mail, no chats, no names of real people**, not in the code, the tests, the pictures or the commit.

Run the [checks](README.md#checks) before you send it; GitHub runs the same on Linux, Windows and macOS.

A commit says in its first line what is different for the person who uses Demido, and in the rest why.

## Work made with an AI

Welcome, and much of Demido is made so. You answer for it as for your own: read every line, try it, and be able to say why it is right.

## Licence

What you send is given under Demido's own licence, [GPL-3.0-or-later](LICENSE). The name and the logo are
[another matter](brand/NAME-AND-LOGO.md).
