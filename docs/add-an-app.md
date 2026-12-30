# Add an app

## 1. Make the package

Pack your program as a `.ewz` file with [ExeWiz](https://github.com/BatchRouter/ExeWiz). Run `ewiz inspect YourApp.ewz` and note the id, version and targets it prints.

Sign the package if you can. ExeWiz does not replace an installed unsigned copy, so StoreWiz has to remove it and install the new one for every update.

## 2. Publish the file

Attach the file to a release on GitHub, or put it at another https address. Never change a file after you publish it. A new build needs a new version and a new address.

With a GitHub release, the library can follow your new versions. For that, the release's tag is the version, such as `v1.2.0` or `1.2.0`, and it is the same version as inside the package.

## 3. Write the entry

Fork this repository, branch from `dev` and add two files:

* `library/apps/<id>.json`
* `library/icons/<id>.png`, 128 by 128 pixels, at most 64 KiB

```json
{
  "id": "org.example.notes",
  "name": "Notes",
  "summary": "Write short notes and find them again.",
  "description": "Notes keeps plain text notes on your computer. You can search them by any word.",
  "publisher": "Example",
  "homepage": "https://example.org/notes/",
  "source": "https://github.com/example/notes",
  "license": "MIT",
  "categories": ["work"],
  "github": {
    "repository": "example/notes",
    "files": ["Notes-Setup.ewz"]
  }
}
```

Then let the script add the version, the date and the packages. It downloads your files, so run it on Linux x64, or name your own ExeWiz with `--ewiz PATH`:

```sh
python3 scripts/follow.py update org.example.notes
```

If a file's name has the version in it, write `{version}` there, such as `Notes-{version}.ewz`. Add `"prereleases": true` if the library should also take your prereleases.

### Without GitHub

Leave `github` out and write the three fields yourself. The library does not look for new versions then, so each one needs a pull request.

```json
  "version": "1.0.0",
  "released": "2026-01-31",
  "packages": [
    {
      "targets": ["windows-x64", "linux-x64"],
      "url": "https://example.org/notes/1.0.0/Notes-Setup.ewz",
      "size": 1234567,
      "sha256": "0000000000000000000000000000000000000000000000000000000000000000"
    }
  ]
```

`size` is in bytes. `sha256sum Notes-Setup.ewz` prints the hash on Linux.

The [library format](library-format.md) says what each field allows.

## 4. Check it

```sh
python3 scripts/library.py check
python3 scripts/library.py verify org.example.notes --ewiz "$(command -v ewiz)"
```

The first command reads the entries. The second downloads your package and compares it with the entry.

## 5. Open a pull request

Target `dev`. The checks run the same two commands. An entry appears in the library within a few hours after it has moved to `main`.

## New versions

Every hour the library compares the newest GitHub release of each entry that has `github` with the published list.

* BatchRouter's own apps are published by themselves. Their entries in this repository can be older than the published list.
* For every other publisher, the new version waits. The library makes a branch and opens an issue with a link to the pull request. The version is published after a person has merged it and it has moved to `main`. Closing the issue skips the version.

A version is not taken when GitHub has no SHA-256 for the file, when the id or version inside the package is another one, when it is older than the listed one, or when a listed file was changed without a new version. The library then keeps the version it has and opens an issue once. The other apps go on.

To take back a version of a BatchRouter app, remove `github` from its entry and write the older version there.

## What reviewers look at

* The publisher, web page, source and download address belong together.
* The name and icon do not imitate another program or company.
* The description says plainly what the program does.
* The license is the one the source shows.
* For a Wiz app, follow **Install options** to its card on StartWiz. If the card uses a short ID such as `product-mail` for MailWiz, add the matching slug to `SECTIONS` in `scripts/library.py`. Check the preview label in `PREVIEWS` separately from the release selection rules.

## What the checks prove

The checks prove that the file at the address has the listed size and SHA-256, and that ExeWiz reads the listed id, version and targets from it. They do not run the program. They do not prove that it was built from the linked source, or that it is safe.
