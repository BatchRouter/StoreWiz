# StoreWiz

StoreWiz is a desktop app that finds, installs, updates and removes programs packed as `.ewz` files. It reads its list of programs from a library. A library is one `index.json` file on a web server.

![StoreWiz showing the first library](docs/store.png)

This repository holds the app and the first library. The library lists tools from BatchRouter.

## What you need

StoreWiz installs and opens programs with [ExeWiz](https://github.com/BatchRouter/ExeWiz/releases/latest). Install ExeWiz first. StoreWiz also uses `curl` for downloads. Windows, macOS and most Linux systems already have it.

StoreWiz was built and run on Linux. The Windows and macOS builds are not tested yet.

## Install

There is no StoreWiz release yet. Build it from source with a current stable Rust:

```sh
cargo build --release
```

The program is `target/release/storewiz` (`storewiz.exe` on Windows).

On Linux you first need the usual desktop build packages:

```sh
sudo apt-get install build-essential pkg-config libxkbcommon-dev libwayland-dev libx11-dev \
  libxcursor-dev libxi-dev libxrandr-dev libgl1-mesa-dev libegl-dev
```

## Use

Pick an app and choose Install. StoreWiz downloads the file and compares its size and SHA-256 with the library. Then ExeWiz reads the package, and its id and version must match the entry. A file that fails a check is deleted and nothing is installed.

Updates lists the apps that have a newer version in a library. ExeWiz does not replace an installed unsigned copy with another one. For unsigned packages StoreWiz asks you, removes the old copy and installs the new one. If the new one fails, it puts the old one back.

Without a connection StoreWiz shows the last list it saved and says how old it is.

## Add another library

Open Libraries, paste the https address of an `index.json` file and choose Add. When two libraries list the same app, the one higher in the list counts. Add only libraries you trust, because their keeper chooses what you are offered.

To run your own library, see [the library format](docs/library-format.md). To get an app into this one, see [how to add an app](docs/add-an-app.md).

## What a listing means

A listing means the file is the one that was reviewed. It is not a promise that the program is safe. Programs you install run with your own rights.

## License

Apache-2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE). Listed programs have their own licenses.
