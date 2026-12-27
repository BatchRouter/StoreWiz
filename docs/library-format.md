# Library format, version 1

A library is an `index.json` file with icons next to it. Any web server with https can host it.

`python3 scripts/library.py build OUT` writes `OUT/library/index.json` and `OUT/library/icons` from the files in `library/`. If `OUT/index.html` is there, the list also goes between its `<!-- library -->` and `<!-- /library -->` lines. The standard library's web page in `site/` is made that way.

## The index

| Field | Meaning |
| --- | --- |
| `format` | `1`. StoreWiz asks for an update when it sees another number. |
| `name` | The library's name, at most 60 characters. |
| `homepage` | The library's web page. |
| `updated` | The newest release date in the list. |
| `apps` | The entries, at most 5000. |

## An entry

| Field | Meaning |
| --- | --- |
| `id` | Lowercase letters, digits and hyphens in parts split by dots, at most 100 characters. It matches the id inside the package and the name of the JSON file. StoreWiz leaves out ids that start with `com.batchrouter.` when another library than the standard one lists them. |
| `name` | At most 60 characters. |
| `summary` | One line, at most 90 characters. |
| `description` | A few sentences, at most 1000 characters. |
| `publisher` | At most 60 characters. |
| `homepage`, `source` | https addresses. In these and in `url`, the host is written in ASCII, with `xn--` names for other alphabets. |
| `license` | An SPDX expression such as `MIT OR Apache-2.0`. |
| `categories` | One or more of `files`, `system`, `developer`, `work`, `internet`, `media`, `games`, `other`. |
| `version` | A semantic version such as `1.2.0`. |
| `released` | A date such as `2026-01-31`. |
| `packages` | 1 to 8 downloads. |
| `github` | Optional, and only in the files in `library/apps`. The build leaves it out of the index. See below. |
| `icon` | Added by the build: `path` (under `icons/`), `sha256` and `size`. StoreWiz shows a PNG of at most 128 by 128 pixels and 64 KiB. |

All text is plain text on one line. Control characters and characters that hide or reorder text are refused.

## A package

| Field | Meaning |
| --- | --- |
| `targets` | One or more of `windows-x64`, `windows-arm64`, `linux-x64`, `linux-arm64`, `macos-x64`, `macos-arm64`, `any`. A target appears once in an entry. |
| `url` | An https address of an `.ewz` or `.ewiz` file, without a login or a `#` part. |
| `size` | The file's length in bytes, at most 4 GiB. |
| `sha256` | 64 lowercase hex digits. |

`any` is for packages that run on every computer. StoreWiz prefers a package for your own computer and uses `any` otherwise.

## New versions from GitHub

`github` in an entry says where new versions come from. `scripts/follow.py` reads it, and StoreWiz itself never asks GitHub. [Add an app](add-an-app.md#new-versions) tells what happens with a new version.

| Field | Meaning |
| --- | --- |
| `repository` | The owner and name on GitHub, such as `example/notes`. Ids that start with `com.batchrouter.` need a repository of BatchRouter. |
| `files` | 1 to 8 names of `.ewz` or `.ewiz` files in a release, in the order of `packages`. `{version}` stands for the version. |
| `prereleases` | `true` also takes prereleases. Without it, only full releases count. |

## How StoreWiz reads it

StoreWiz refuses an index over 4 MiB. It leaves out an entry that fails a check and keeps the rest. It reads an unknown category as `other`.
