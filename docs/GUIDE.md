# Using Demido Studio

[Installing it](INSTALL.md) comes first. This page says what is where and how to begin; every setting explains itself in the window, with
its default and what changing it does.

## The first five minutes

1. **Getting started** downloads what runs models and a first model that fits your computer. You see how big each is before it begins.
2. Press **Ctrl+J** and ask something. That works wherever you are in Demido.
3. Press **Ctrl+K** to find anything: an app, a conversation, a mail, a note, a file, a setting. Say it in your own words ("make text
   bigger"); you need not know what it is called.

On a Mac, **⌘** does what Ctrl does here.

## The desktop

Everything is a window: conversations, mail, a picture, a call. Drag one by its top, resize it by its edges, double-click its top to fill the
desktop. The dock holds the apps you pinned and the ones that are open; a right click on an app pins it or takes it off.

| Keys | What they do |
|---|---|
| Ctrl+K | Search everything, and every app |
| Ctrl+J | Ask Demido, from anywhere |
| Ctrl+Shift+O | A new conversation |
| Ctrl+, | Settings |
| Ctrl+Alt+← → | The window in the left or the right half |
| Ctrl+Alt+↑ ↓ | Fill the desktop, or put the window down |
| Ctrl+Alt+W | Close the window |
| Ctrl+Alt+D | Show the desktop, and bring the windows back |
| Ctrl+Shift+E | Point at a part of Demido and say how it should change |
| Ctrl+F | Search in the list of the window you are in |

**Settings › Appearance** has the layouts (where the dock and Demido's own place are), themes, colours, wallpapers, text size, and the
home screen, which can be switched off. You can also ask: "Put my mail on the left and the chart beside it."

## Asking, and working with a model

A conversation is a **session**. It keeps its model, its folder and its permission level. Sessions are named and tagged by themselves, can
be pinned and put in groups, and are found by any word said in them.

- **The model** is chosen in the message box. Small models on your computer are free and private, and make mistakes more often; Demido
  helps them by asking them one short question at a time and checking what they write.
- **A folder** gives the model files to work with. It reads and changes files there and nowhere else. **Undo** beside a change puts back
  what was there.
- **Larger work** becomes a plan: a list of tasks you see ticked off. You are shown it first and can change it.
- **Pictures** can be added when the model can see, or when you let another model describe them for it.

### What a model may do without asking

Each session has a level, in the message box:

| Level | It asks you |
|---|---|
| **Cautious** | before anything outside the conversation, reading included |
| **Balanced** (where you start) | before a program runs, before anything goes to other people or to a server elsewhere, and before a change to a file once it has read from the internet |
| **Smart** | when the model itself thinks it should. Small models can be talked out of asking by a page they read: keep it for large ones |
| **Autonomous** | almost never. Only for sessions that hold nothing you would mind losing |

The question says exactly what will happen. **Always here** means that one tool, in that one session.

## Models

**Models** shows what you have, what each is doing and how much memory it takes. **Discover** finds others on Hugging Face or ModelScope and
marks the size that fits your computer. For a model from anywhere else, paste its address into the search: Demido looks first and says what it
is, how large, and who gives it. A model is loaded when it is needed and let go when it is not.

**Downloads** can be paused and put in order, and go on after a break. A model's menu moves it to another disk, or makes it the one new
sessions begin with. On its page you can save several sets of settings and choose which it uses; a session can choose another. When its maker
has put out a newer version, that is said there, and nothing is downloaded until you ask.

**For other programs** lets an editor or a script use your models, as it would OpenAI's: turn it on, make a key, and copy both into the
program. It is off until you turn it on, and for this computer only unless you say otherwise. You see who asked for what, never the words.

**Providers** adds models that run elsewhere: with your own key (Anthropic, Gemini, OpenRouter), with your own subscription (Claude Code,
OpenCode), or on a server of your own (LM Studio, Ollama, llama.cpp, vLLM). What each answer costs is counted, and you can set a limit
for the month. What you ask such a model leaves your computer; its name says where it runs.

## The apps

- **Browser**: a browser inside Demido that a model can use too, with your sign-ins or without them. It has tabs, bookmarks (another
  browser's come in from the file it exports), history, downloads, private tabs and search in the page.
- **Email**: your mailboxes, by IMAP or POP3. For Gmail you make an app password; for most others your address and password are enough.
  After "Send" you have some seconds to take a mail back, or you set a time for it. Pictures in a mail load only when you say so, since
  they tell the sender that you opened it. "?" lists the keys, which are Gmail's. A model beside the mail sums up, drafts and searches.
- **WhatsApp, Telegram, Discord**: your own account or a bot, linked as you would link another device. What a model writes there waits for
  your yes at Cautious and Balanced. While you write, "@" names somebody, and in Discord "#" a channel and ":" one of the server's
  own emoji. A quote leads to the message it answers, however old it is, and the arrow at the bottom leads back.
  Discord's "Friends" holds who asks to be your friend; to ask somebody new, use Discord's own app.
- **Markets**: prices, charts, indicators, scripts written like TradingView's Pine, tests of a strategy on past prices, and alerts
  on a price, a change in percent, the volume or an indicator. It places no orders. Nothing in it is advice.
- **Files**: the folders of this computer that you add. Two of them side by side (F3), search by name or by what is written, archives,
  and other programs to open a file with. Nothing is written over without asking, Ctrl+Z takes back the last thing, and what you delete
  can be put back for 30 days.
- **Vault**: notes as plain Markdown files, which Obsidian can open as well, with links between them, formulas, templates and canvases.
- **Schedules**: "Give me my mail every morning at 7", or "tell me when this costs less than €80". They run while Demido runs, with nobody
  there to ask, so each may do only what you gave it when you made it.
- **Voice**: talk with Demido, have answers read, or dictate. All of it happens on your computer.
- **Characters**: a model with a name, a way of speaking, a picture and a voice.
- **Tools**: what a model can use. Each tool has a switch, for everywhere or for one session. You can add tools other people made, MCP servers
  (a program here, in a folder of yours too, or an address, with a sign-in where one is asked for) and skills. Try a server's tools by hand before a model has them. If a
  server changes what it offers, you are asked again.
- **Apps**: ask for a small app ("a timer for my tea") and a model writes it. It runs shut in, and asks before it may reach more. Give it
  a name of your own with "Rename".

## Changing Demido itself

**Ctrl+Shift+E**, point at something, say how it should be. A model changes the window, you look, and **Undo** takes it back. All changes are
listed under **Changes**. If one ever breaks the window, this turns them all off:

```bash
demido changes off
```

and the window without any change is always at `http://127.0.0.1:7341/demido/`.

## From another device

Demido answers only the computer it runs on until you open it. This asks how you want to, and sets it up:

```bash
demido server expose
```

- **Tailscale** is the easiest and the safest: only your own devices reach it.
- **Your home network**: each device has to trust Demido's certificate once; the wizard says how.
- **A name of your own** on the internet, with a certificate it fetches by itself. Set up a passkey first.

Then **Settings › Signing in** lets devices in, and shows and signs out those that are. There is no phone version yet: the window is made for a
computer's screen.

## Updates, and going back

Demido looks for a new version once a day and never installs one unasked. The new version is tried before it takes the place of the old one, and
the old one is kept: **Updates** goes back to it, or `demido update --back` for the server.

## Your data

Everything is in [one folder](INSTALL.md#removing-it) on your computer: conversations, models, mail, notes and settings. There is no account
with us, and Demido tells us nothing about you. What leaves your computer is what you ask for: a page you or a model opens, a model elsewhere,
mail and chats, prices, and the daily look for a new version (a switch in Settings).

**To keep a copy**, close Demido (`demido stop` for the server) and copy the folder. You can leave out `models` and `runtimes`, which can be
downloaded again. Keys and passwords are in your system's keyring, not in the folder: add them again on a new computer.

## When something is wrong

- **It does not start**: `demido status` says why the last one ended, and `demido log` prints the end of its log.
- **A model answers slowly**: it may not fit your graphics card. **Models** shows how much of it does; try a smaller size.
- **A model says it did something and did not**: small models do. Under an answer you see what was really used; trust that.
- **A chat is disconnected**: its page says why, with a button that tries again.
- **Still stuck**: [open an issue](https://github.com/elpideus/demido-studio/issues), with what `demido log` says. Read it first and take out
  what is private.

Everything in the window can also be done in a terminal: `demido --help`.
