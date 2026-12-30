# Installing Demido Studio

Every release is on the [releases page](https://github.com/elpideus/demido-studio/releases). Take one file for your computer.
There are two kinds: the **desktop app** (a window and a tray icon, for the computer you sit at), and the **server** (no window of its
own; you open it in a browser, for a computer you reach from others). Both hold the whole of Demido.

| Your computer | Desktop app | Server |
|---|---|---|
| Debian, Ubuntu, Mint | `demido-studio-desktop-<version>-linux-x64.deb` | `demido-studio-<version>-linux-x64.tar.gz` |
| Fedora, openSUSE | `…-linux-x64.rpm` | the same `.tar.gz` |
| Another Linux | `…-linux-x64.AppImage` | the same `.tar.gz` |
| Windows | `…-windows-x64.setup.exe` | `demido-studio-<version>-windows-x64.zip` |
| Mac with an Apple chip | `…-macos-arm64.dmg` | `demido-studio-<version>-macos-arm64.tar.gz` |
| Mac with an Intel chip | `…-macos-x64.dmg` | `demido-studio-<version>-macos-x64.tar.gz` |

For a Linux or Windows computer with an ARM processor, take the file with `arm64` in place of `x64`.

**What has been tried:** Demido has been used on Linux, on one computer with an NVIDIA card. On Windows (x64) and macOS (Intel) a
script installed the downloads on clean machines, opened them, asked a stand-in model that used a tool, updated them and took them
off again (30 December 2026). No person has used them there for a day's work yet, so expect rough edges. If one gives you trouble,
[say so](https://github.com/elpideus/demido-studio/issues).

**What it needs:** on Linux, a system from 2022 or later (glibc 2.35: Ubuntu 22.04, Debian 12, Fedora 36). Room for the models you
choose: a small one is about half a gigabyte, a good first one 2 to 3 GB, and Demido says how big each is before it downloads it. A
graphics card helps a lot and is not required.

## Why your system warns you

Windows and macOS trust programs whose maker pays for a certificate every year. Demido has none yet, so both will warn you, and they are
right to: do not go past such a warning for a program you did not mean to install. Take Demido only from the releases page, and
[check the file](#checking-the-file) first.

### Windows

1. Open the `setup.exe`. A blue window says **Windows protected your PC**.
2. Press **More info**, then **Run anyway**.

The setup asks for no administrator rights: it installs Demido for you only.

If Windows says instead that **Smart App Control** blocked it, there is no way to let one program through. You can turn Smart App Control
off for the whole computer (Windows Security › App & browser control), which also takes its protection away from everything else you run.
We would not do that for one program: wait for a signed release, or [build Demido from its source](#from-the-source).

### macOS

1. Open the `.dmg` and drag Demido Studio to Applications.
2. Open it. macOS says it could not check it. Press **Done**, not "Move to Bin".
3. Open **System Settings › Privacy & Security**, scroll down to **Security**, and press **Open Anyway** beside Demido Studio. The button
   is there for about an hour after you tried to open it.
4. Give your password. macOS remembers, and opens Demido as any other app from then on.

(Holding Control and choosing Open, which older guides tell you to do, no longer works since macOS 15.)

### Linux

```bash
sudo apt install ./demido-studio-desktop-*-linux-x64.deb
```

```bash
sudo dnf install ./demido-studio-desktop-*-linux-x64.rpm
```

On openSUSE:

```bash
sudo zypper install --allow-unsigned-rpm ./demido-studio-desktop-*-linux-x64.rpm
```

Both bring `bubblewrap` with them, which shuts in the programs a model runs. With the AppImage or the server, install `bubblewrap` from
your system's packages yourself. The AppImage is one file that runs as it is:

```bash
chmod +x demido-studio-desktop-*-linux-x64.AppImage
```

```bash
./demido-studio-desktop-*-linux-x64.AppImage
```

**Ubuntu 24.04 and later** let a program shut others in only when the system has a rule for it. The `.deb` brings that rule. For the
server, add it yourself, once, and start Demido again; it allows this one program that one thing:

```bash
sudo ./demido sandbox allow
```

With the AppImage, Demido shows you the exact line to run when a model or the Browser first needs it: the browser keeps pages in a
sandbox of its own, under the same rule.

**The Browser on a system without a desktop** (a small server, a container) may miss libraries that every Chrome needs. On Ubuntu
24.04 and later and Debian 13:

```bash
sudo apt install libnss3 libnspr4 libatk1.0-0t64 libatk-bridge2.0-0t64 libdbus-1-3 libxcomposite1 libxdamage1 libxfixes3 libxrandr2 libgbm1 libxkbcommon0 libasound2t64 libatspi2.0-0t64
```

## The server

Unpack the archive and start the program in it:

```bash
./demido serve
```

Then, in another terminal, open its window in your browser, signed in:

```bash
./demido open
```

`./demido start-with-computer on` starts it whenever you sign in. To reach it from your other devices, see
[the guide](GUIDE.md#from-another-device).

## Checking the file

`SHA256SUMS.txt`, on the same page, lists the checksum of every file. With it beside the file you downloaded, on Linux:

```bash
sha256sum --check --ignore-missing SHA256SUMS.txt
```

On macOS:

```bash
shasum -a 256 --check --ignore-missing SHA256SUMS.txt
```

On Windows, in PowerShell, compare what this prints with the line in `SHA256SUMS.txt`:

```powershell
Get-FileHash .\demido-studio-desktop-*.exe
```

This shows that the file arrived whole and is the one on the releases page. It cannot show who put it there.

## The first start

Demido opens on **Getting started**. One button downloads the program that runs models (llama.cpp, the build that suits your graphics
card) and a first model chosen for your computer. Nothing is downloaded before you press it. After that Demido works without the internet.

## Removing it

Remove the app as you remove any other. On Windows the setup also offers to take away the sandbox's own user, if you set it up. Your
conversations, models and settings stay, in one folder, unless you tick "Delete the application data" on Windows:

| System | Folder |
|---|---|
| Linux | `~/.local/share/demido` |
| Windows | `%LOCALAPPDATA%\demido\data` |
| macOS | `~/Library/Application Support/demido` |

Delete that folder too if you want nothing left. Models are most of its size. The app's window keeps a small folder of its own (its
place on the screen, and what a browser keeps), which you can delete as well:

| System | Folder |
|---|---|
| Linux | `~/.local/share/studio.demido.desktop` |
| Windows | `%LOCALAPPDATA%\studio.demido.desktop` |
| macOS | `studio.demido.desktop` in `~/Library/Application Support`, `~/Library/Caches` and `~/Library/WebKit` |

On Windows the setup also leaves a small entry in the registry, `HKEY_CURRENT_USER\Software\The Demido Studio authors`: the folder and the
language you chose, for the next time. It goes too when you tick "Delete the application data".

Keys and passwords you gave Demido are in your system's own keyring, under "demido"; the app's Providers and accounts pages remove
them.

## From the source

You need:

- **Rust**: install [rustup](https://rustup.rs); it fetches the version the project uses by itself.
- **Node.js**, the version in `.node-version`, and **pnpm**: `npm install --global pnpm`. It takes the version the project uses by itself.
- **cmake**, a **C and C++ compiler**, and **libclang**: one part, the TLS that pages are read with, is built from C.
- For the desktop app on Linux, the development files of WebKitGTK and of the tray.

On Debian and Ubuntu:

```bash
sudo apt install build-essential cmake pkg-config libclang-dev bubblewrap
```

and for the desktop app as well:

```bash
sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev
```

On Fedora:

```bash
sudo dnf install gcc gcc-c++ cmake pkgconf clang-devel bubblewrap
```

and for the desktop app as well:

```bash
sudo dnf install webkit2gtk4.1-devel libayatana-appindicator-gtk3-devel librsvg2-devel libxdo-devel openssl-devel
```

On Arch, with what the desktop app needs:

```bash
sudo pacman -S --needed base-devel cmake clang bubblewrap webkit2gtk-4.1 libayatana-appindicator librsvg xdotool
```

On macOS, `xcode-select --install` and cmake. On Windows, the Visual Studio Build Tools with "Desktop development with C++", cmake and
LLVM.

These lines are followed as they stand, on clean systems, whenever they change (`scripts/from-source.sh`). The first build takes a while and
about 15 GB of disk. It also downloads one library already built: sherpa-onnx, for voices, from its
makers' releases. What to run then is in the [README](../README.md#run-it-from-the-source).
