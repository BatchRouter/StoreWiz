<p align="center"><img src=".github/wiz-mark.svg" width="96" height="96" alt=""></p>
<h1 align="center">StoreWiz</h1>
<p align="center">Browse apps, install several at once and keep them up to date.</p>

## Install

Linux and macOS, in a terminal:

```sh
curl -fsSL https://github.com/BatchRouter/StoreWiz/releases/latest/download/install.sh | sh
```

Windows, in PowerShell:

```powershell
irm https://github.com/BatchRouter/StoreWiz/releases/latest/download/install.ps1 | iex
```

Both commands install StoreWiz for your account only, and need no administrator rights. They compare the download with the release's SHA-256 list. Read [install.sh](https://github.com/BatchRouter/StoreWiz/releases/latest/download/install.sh) and [install.ps1](https://github.com/BatchRouter/StoreWiz/releases/latest/download/install.ps1) first if you like. StoreWiz is then in your Start menu or app menu. To see which version you have, run `storewiz --version` on Linux, look under Installed apps on Windows, or choose Get Info on StoreWiz in Finder on macOS.

StoreWiz installs and opens apps with [ExeWiz](https://github.com/BatchRouter/ExeWiz). If ExeWiz is not on your computer, StoreWiz gets the newest one by itself.

### Downloads

| System | Installer | Without installing |
| --- | --- | --- |
| Every system, with [ExeWiz](https://batchrouter.github.io/ExeWiz/) | [StoreWiz-Setup.ewz](https://github.com/BatchRouter/StoreWiz/releases/latest/download/StoreWiz-Setup.ewz) |  |
| Windows x64 | [Setup](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-windows-x64-setup.exe) | [ZIP](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-windows-x64.zip) |
| Windows ARM64 | [Setup](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-windows-arm64-setup.exe) | [ZIP](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-windows-arm64.zip) |
| macOS 11 or later | [Disk image](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-macos-universal.dmg), [Package](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-macos-universal.pkg) | [Apple silicon](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-macos-apple-silicon.tar.gz), [Intel](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-macos-intel.tar.gz) |
| Linux x64 | [DEB](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-linux-x64.deb), [RPM](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-linux-x64.rpm) | [AppImage](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-linux-x64.AppImage), [tar.gz](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-linux-x64.tar.gz) |
| Linux ARM64 | [DEB](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-linux-arm64.deb), [RPM](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-linux-arm64.rpm) | [AppImage](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-linux-arm64.AppImage), [tar.gz](https://github.com/BatchRouter/StoreWiz/releases/latest/download/storewiz-linux-arm64.tar.gz) |

Compare a file with [SHA256SUMS](https://github.com/BatchRouter/StoreWiz/releases/latest/download/SHA256SUMS) before you open it. The programs are not signed by Microsoft or Apple, so Windows SmartScreen and macOS can warn about a file you downloaded with a browser. On Linux you need glibc 2.35 or later, OpenGL and `curl`.

## Quick start

![StoreWiz with the list of apps](docs/store.png)

1. Browse popular apps first or search by name. The stars beside a listing are its GitHub stars. The standard library checks for changes every hour.
2. Choose **Install** for one app, or select several apps and choose **Review installs**. Check the publishers and package addresses before confirming.
3. Choose Open when it is done. The app is also in your menu.

Installed lists the apps managed by ExeWiz. Open an app’s details to remove it. Updates lists the apps that have a newer version.

At startup StoreWiz can show the catalog before ExeWiz finishes checking installed packages. You can browse while **Checking installed apps…** is visible. Install and update actions become available after the check succeeds. If the check fails, choose **Retry**. Refresh with F5 to check again.

## Terminal picker

StoreWiz replaces the original StartWiz desktop and terminal pickers. Use the standard library from a terminal with the following commands. If StoreWiz is outside your PATH, use the path to the executable.

| Command | What it does |
| --- | --- |
| `storewiz --list` | List apps, release versions and compatibility for this computer. |
| `storewiz --dry-run CopyWiz ZipWiz` | Review the matching downloads without installing. |
| `storewiz --terminal` | Pick several apps by number. Check the packages and type `yes` to install. |
| `storewiz --plain` | Open the same text menu for small terminals and screen readers. |

On Windows, run the following in PowerShell after using the per-user Windows installer. Waiting for the windowed program keeps the terminal available for the prompts.

```powershell
Start-Process -Wait -NoNewWindow -FilePath "$env:LOCALAPPDATA\Programs\StoreWiz\storewiz.exe" -ArgumentList '--terminal'
```

The picker needs an internet connection and the standard library. Press Enter at the selection prompt to cancel. Use the desktop window for updates, removal and extra libraries.

## Features

### Checks before anything is installed

StoreWiz downloads the file and compares its size and SHA-256 with the library. Then ExeWiz reads the package, and its id and version must match the entry. A file that fails a check is deleted and nothing is installed.

BatchRouter's own apps get their new versions in the library by themselves, after ExeWiz read the new package. A person approves each new program, and each new version from another publisher.

A listing means that the file is the one its publisher released. It is not a promise that the program is safe. Programs you install run with your own rights.

### Updates

ExeWiz does not replace an installed unsigned copy with another one. For unsigned packages StoreWiz asks you, removes the old copy and installs the new one. If the new one fails, it puts the old one back. If that fails too, StoreWiz keeps the old version, says where the file is and offers to put it back, also after a restart.

StoreWiz updates the ExeWiz it set up. If yours came from a Linux package, StoreWiz tells you about a new version and leaves it alone. The same goes for StoreWiz itself, unless you installed it with ExeWiz.

Starting with StoreWiz 0.2.2, an ExeWiz update needs one stable installer for your system in the release checksum list. If StoreWiz cannot identify one, it leaves the existing copy in place. Check the [ExeWiz release](https://github.com/BatchRouter/ExeWiz/releases/latest) and retry later. Changes to build metadata alone do not count as an update.

### Other libraries

A library is one `index.json` file on a web server. Open Libraries, paste the https address and choose Add. When two libraries list the same app, the one higher in the list counts. Add only libraries you trust, because their keeper chooses what you are offered.

An installed app gets its updates only from the library it came from. If StoreWiz does not know that library, the standard library counts when it lists the app. Otherwise StoreWiz asks before it takes the app from another library. Only the standard library can list BatchRouter's own apps.

Search for [ContextWiz](https://batchrouter.github.io/ContextWiz/) to design a right-click menu for compatible apps. The editor supports Windows and Linux on x64 and macOS on Intel and Apple silicon. It leaves system file managers alone.

To run your own library, see [the library format](docs/library-format.md). To get an app into the standard one, see [how to add an app](docs/add-an-app.md).

### Without a connection

StoreWiz shows the last list it saved and says how old it is. It does not install or update from a list older than 7 days. Installed apps open as usual.

### Keyboard

| Key | What it does |
| --- | --- |
| Any letter, or Ctrl+F | Search |
| Up and Down | Move through the list |
| Enter | Open the page of the app |
| Esc | Go back, or clear the search |
| F5 | Get the list again |

## Build from source

The app and its website use the same DesignWiz product colors and artwork. Keep the `wiz-ui` dependency and the `winit` patch at the same DesignWiz commit when you update the lockfile. Check the app and library workflows separately for their BuildWiz revisions.

You need a current stable Rust, 1.92 or later.

```sh
cargo build --release
```

The program is `target/release/storewiz` (`storewiz.exe` on Windows). On Debian and Ubuntu, first install the packages for desktop programs:

```sh
sudo apt-get install build-essential pkg-config libxkbcommon-dev libwayland-dev libx11-dev \
  libxcursor-dev libxi-dev libxrandr-dev libgl1-mesa-dev libegl-dev
```

Before you send a change, run:

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 -B scripts/library.py check
python3 -B -m unittest discover -s scripts
```

To see changes in the window while you write them, use [live mode](https://github.com/BatchRouter/CoreWiz/blob/dev/AI/instructions/live.md) from CoreWiz.

## Goes well with

[StartWiz](https://batchrouter.github.io/StartWiz/) is the web directory for Wiz tools, release notes and individual downloads. [ExeWiz](https://batchrouter.github.io/ExeWiz/) makes and runs the `.ewz` packages. StoreWiz sets up its own ExeWiz launcher. The ExeWiz package in the library adds a separate desktop copy. [CoreWiz](https://batchrouter.github.io/CoreWiz/) lets you browse the Rust source for wiz-mounts offline. The [web library](https://batchrouter.github.io/StoreWiz/#library) links each app to its other installer formats and lists BuildWiz and the LoginWiz test preview separately. The window's design comes from [DesignWiz](https://batchrouter.github.io/DesignWiz/). [BatchRouter](https://batchrouter.com) makes them.

## License

Apache-2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE). Each download includes the licenses of the libraries it uses. Listed programs have their own licenses.
