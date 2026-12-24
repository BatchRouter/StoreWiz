# Add an app

## 1. Make the package

Pack your program as a `.ewz` file with [ExeWiz](https://github.com/BatchRouter/ExeWiz). Run `ewiz inspect YourApp.ewz` and note the id, version and targets it prints.

Sign the package if you can. ExeWiz does not replace an installed unsigned copy, so StoreWiz has to remove it and install the new one for every update.

## 2. Publish the file

Attach the file to a release on GitHub, or put it at another https address. Never change a file after you publish it. A new build needs a new version and a new address.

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
  "version": "1.0.0",
  "released": "2026-01-31",
  "packages": [
    {
      "targets": ["windows-x64", "linux-x64"],
      "url": "https://github.com/example/notes/releases/download/v1.0.0/Notes-Setup.ewz",
      "size": 1234567,
      "sha256": "0000000000000000000000000000000000000000000000000000000000000000"
    }
  ]
}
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

Target `dev`. The checks run the same two commands. An entry appears in the library after it has moved to `main` and a maintainer has published the pages.

## What reviewers look at

* The publisher, web page, source and download address belong together.
* The name and icon do not imitate another program or company.
* The description says plainly what the program does.
* The license is the one the source shows.

## What the checks prove

The checks prove that the file at the address has the listed size and SHA-256, and that ExeWiz reads the listed id, version and targets from it. They do not run the program. They do not prove that it was built from the linked source, or that it is safe.
