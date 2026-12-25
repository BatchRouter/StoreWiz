#!/usr/bin/env python3
"""Check the library, build its pages, and verify the packages it lists.

    library.py check
    library.py build OUT
    library.py verify [ID...] --ewiz PATH
    library.py packages FOLDER --ewiz PATH --url-base URL

Only the standard library is needed (Python 3.11 or later).
"""

import argparse
import datetime
import hashlib
import html
import ipaddress
import json
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import unicodedata
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
NAME = "BatchRouter"
HOMEPAGE = "https://batchrouter.github.io/StoreWiz/"
REPOSITORY = "https://github.com/BatchRouter/StoreWiz"
CATEGORIES = ("files", "system", "developer", "work", "internet", "media", "games", "other")
TARGETS = ("windows-x64", "windows-arm64", "linux-x64", "linux-arm64",
           "macos-x64", "macos-arm64", "any")
FIELDS = ("id", "name", "summary", "description", "publisher", "homepage", "source",
          "license", "categories", "version", "released", "packages")
PACKAGE_FIELDS = ("targets", "url", "size", "sha256")
LENGTHS = {"name": 60, "summary": 90, "description": 1000, "publisher": 60, "license": 100}
MAX_ENTRY = 64 * 1024
MAX_ICON = 64 * 1024
MAX_PACKAGE = 4 * 1024**3
MAX_INDEX = 4 * 1024 * 1024

# The pattern that semver.org publishes.
SEMVER = re.compile(
    r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(-((0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(\.(0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?"
    r"(\+([0-9a-zA-Z-]+(\.[0-9a-zA-Z-]+)*))?", re.ASCII)
ID_PART = re.compile(r"[a-z0-9][a-z0-9-]*")
RESERVED = {"con", "prn", "aux", "nul", *(f"com{n}" for n in range(10)),
            *(f"lpt{n}" for n in range(10))}
HOST = re.compile(r"(?:[A-Za-z0-9][A-Za-z0-9.-]*|\[(?P<ip>[0-9A-Fa-f:.]+)\])(?::(?P<port>[0-9]{1,5}))?")
LICENSE_ID = r"(?:LicenseRef-)?[A-Za-z0-9][A-Za-z0-9.-]*\+?"
LICENSE_WORD = re.compile(rf"\(|\)|AND\b|OR\b|WITH\b|{LICENSE_ID}|\S")


class Invalid(Exception):
    """Everything that is wrong, one sentence each."""

    def __init__(self, problems):
        super().__init__("\n".join(problems))
        self.problems = problems


def valid_id(value):
    parts = value.split(".")
    return (len(value) <= 100 and parts[0] not in RESERVED
            and all(ID_PART.fullmatch(part) for part in parts))


def plain(text):
    """No control characters and nothing that hides or reorders text."""
    return all(unicodedata.category(c) not in ("Cc", "Cf", "Cs", "Zl", "Zp") for c in text)


def https(url):
    if not isinstance(url, str) or len(url) > 2048 or not plain(url):
        return False
    if not url.startswith("https://") or any(c in url for c in ' \\"#'):
        return False
    return plain_host(re.split("[/?]", url[8:])[0])


def plain_host(host):
    """The same rule as in src/library.rs: plain ASCII with an optional port."""
    found = HOST.fullmatch(host)
    if not found or int(found["port"] or 0) > 65535:
        return False
    try:
        return found["ip"] is None or bool(ipaddress.IPv6Address(found["ip"]))
    except ValueError:
        return False


def spdx(text):
    """A license expression such as `MIT OR (Apache-2.0 WITH LLVM-exception)`."""
    depth, wants_name = 0, True
    for word in LICENSE_WORD.findall(text):
        if word == "(" and wants_name:
            depth += 1
        elif word == ")" and not wants_name and depth:
            depth -= 1
        elif word in ("AND", "OR", "WITH") and not wants_name:
            wants_name = True
        elif wants_name and word not in ("AND", "OR", "WITH") and re.fullmatch(LICENSE_ID, word):
            wants_name = False
        else:
            return False
    return depth == 0 and not wants_name


def png_size(data):
    if len(data) < 24 or data[:8] != b"\x89PNG\r\n\x1a\n" or data[12:16] != b"IHDR":
        return None
    return struct.unpack(">II", data[16:24])


def no_twice(pairs):
    found = dict(pairs)
    if len(found) != len(pairs):
        raise ValueError("a field appears twice")
    return found


def check_fields(value, wanted, where, say):
    if not isinstance(value, dict):
        say(f"{where} has to be an object")
        return False
    for name in sorted(set(value) - set(wanted)):
        say(f"{where} has an unknown field: {name!r}")
    missing = [name for name in wanted if name not in value]
    for name in missing:
        say(f"{where} is missing the field {name!r}")
    return not missing


def check_entry(entry, stem, say):
    if not check_fields(entry, FIELDS, "the entry", say):
        return
    for name in FIELDS:
        if name in ("categories", "packages"):
            continue
        value = entry[name]
        if not isinstance(value, str) or not value.strip():
            say(f"{name} has to be text")
            return
        if not plain(value):
            say(f"{name} has a control or direction character")
        if value != value.strip():
            say(f"{name} has space at its start or end")
    for name, longest in LENGTHS.items():
        if len(entry[name]) > longest:
            say(f"{name} is longer than {longest} characters")
    if not valid_id(entry["id"]):
        say("id has to be lowercase letters, digits and hyphens in parts split by dots")
    if entry["id"] != stem:
        say("id has to be the same as the file name")
    if len(entry["version"]) > 100 or not SEMVER.fullmatch(entry["version"]):
        say("version has to be a semantic version such as 1.2.0")
    try:
        if datetime.date.fromisoformat(entry["released"]).isoformat() != entry["released"]:
            raise ValueError
    except ValueError:
        say("released has to be a date such as 2026-01-31")
    for name in ("homepage", "source"):
        if not https(entry[name]):
            say(f"{name} has to be an https address without a login or #part")
    if not spdx(entry["license"]):
        say("license has to be an SPDX expression such as Apache-2.0")
    categories = entry["categories"]
    if (not isinstance(categories, list) or not categories
            or not all(c in CATEGORIES for c in categories)
            or len(set(categories)) != len(categories)):
        say("categories has to list one or more of: " + ", ".join(CATEGORIES))
    check_packages(entry["packages"], say)


def check_packages(packages, say):
    if not isinstance(packages, list) or not 1 <= len(packages) <= 8:
        say("packages has to list 1 to 8 packages")
        return
    seen = set()
    for number, package in enumerate(packages, 1):
        where = f"package {number}"
        if not check_fields(package, PACKAGE_FIELDS, where, say):
            continue
        targets, url, size, sha = (package[name] for name in PACKAGE_FIELDS)
        if not isinstance(targets, list) or not targets:
            say(f"{where} needs at least one target")
        else:
            for target in targets:
                if target not in TARGETS:
                    say(f"{where} has an unknown target: {target!r}")
                elif target in seen:
                    say(f"{target} is listed twice")
                seen.add(str(target))
        if not https(url) or not urllib.parse.urlsplit(url).path.endswith((".ewz", ".ewiz")):
            say(f"{where} needs an https address of an .ewz file")
        if type(size) is not int or not 1 <= size <= MAX_PACKAGE:
            say(f"{where} needs a size from 1 byte to 4 GiB")
        if not isinstance(sha, str) or not re.fullmatch(r"[0-9a-f]{64}", sha):
            say(f"{where} needs a sha256 of 64 lowercase hex digits")


def load(root=ROOT):
    """All entries with their icons, or Invalid."""
    apps, icons = root / "library" / "apps", root / "library" / "icons"
    problems, found = [], []
    for path in sorted(apps.iterdir()) if apps.is_dir() else []:
        say = lambda text, path=path: problems.append(f"{path.name}: {text}")
        if path.suffix != ".json" or path.is_symlink() or not path.is_file():
            say("only .json files belong here")
            continue
        try:
            if path.stat().st_size > MAX_ENTRY:
                raise ValueError("the file is too large")
            entry = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=no_twice)
        except (ValueError, RecursionError) as error:
            say(f"cannot be read: {error}")
            continue
        before = len(problems)
        check_entry(entry, path.stem, say)
        icon = icons / f"{path.stem}.png"
        data = b""
        if icon.is_symlink() or not icon.is_file():
            say(f"the icon library/icons/{icon.name} is missing")
        elif icon.stat().st_size > MAX_ICON:
            say("the icon is larger than 64 KiB")
        else:
            data = icon.read_bytes()
            if png_size(data) != (128, 128):
                say("the icon has to be a PNG of 128 x 128 pixels")
        if len(problems) == before:
            found.append((entry, data))
    for icon in sorted(icons.iterdir()) if icons.is_dir() else []:
        if icon.suffix != ".png" or not (apps / f"{icon.stem}.json").is_file():
            problems.append(f"icons/{icon.name}: no app uses this file")
    if not problems and not found:
        problems.append("library/apps has no entries")
    if problems:
        raise Invalid(problems)
    return found


def build(out, root=ROOT):
    """Writes OUT/index.html and OUT/library. The same input gives the same bytes."""
    found = load(root)
    target = out / "library"
    if target.exists():
        if not (target / "index.json").is_file():
            raise Invalid([f"{target} exists and is not an earlier build"])
        shutil.rmtree(target)
    (target / "icons").mkdir(parents=True)
    apps = []
    for entry, icon in sorted(found, key=lambda pair: (pair[0]["name"].lower(), pair[0]["id"])):
        sha = hashlib.sha256(icon).hexdigest()
        path = f"icons/{entry['id']}.{sha[:12]}.png"
        (target / path).write_bytes(icon)
        apps.append({**{name: entry[name] for name in FIELDS},
                     "icon": {"path": path, "sha256": sha, "size": len(icon)}})
    index = {"format": 1, "name": NAME, "homepage": HOMEPAGE,
             "updated": max(app["released"] for app in apps), "apps": apps}
    data = (json.dumps(index, indent=1, ensure_ascii=False) + "\n").encode()
    if len(data) > MAX_INDEX:
        raise Invalid(["index.json is larger than the app reads"])
    (target / "index.json").write_bytes(data)
    (out / "index.html").write_bytes(page(index).encode())
    shutil.copyfile(ROOT / "assets" / "storewiz.svg", out / "storewiz.svg")


STYLE = """
:root{color-scheme:light dark;--bg:#f5f7f9;--card:#fff;--line:#dde3ea;--text:#17202b;--muted:#576478;--link:#0b6b53}
@media (prefers-color-scheme:dark){:root{--bg:#11151c;--card:#1e242f;--line:#2d3643;--text:#ebeff4;--muted:#9aa6b9;--link:#6fe2bd}}
*{box-sizing:border-box}
body{margin:0;font:16px/1.5 system-ui,sans-serif;background:var(--bg);color:var(--text)}
main{max-width:46rem;margin:0 auto;padding:2rem 1rem 3rem}
h1{margin:0 0 .25rem;font-size:1.75rem}
h2{margin:0;font-size:1.1rem}
main>h2{margin:1.5rem 0 .25rem;font-size:1.25rem}
p{margin:.25rem 0}
a{color:var(--link)}
.muted{color:var(--muted);font-size:.9rem}
input{width:100%;margin:1.25rem 0 1rem;padding:.6rem .75rem;font:inherit;color:inherit;background:var(--card);border:1px solid var(--line);border-radius:8px}
ul{list-style:none;margin:0;padding:0;display:grid;gap:.75rem}
li{display:flex;gap:1rem;padding:1rem;background:var(--card);border:1px solid var(--line);border-radius:12px}
li[hidden]{display:none}
li img{width:48px;height:48px;flex:none}
li div{min-width:0;overflow-wrap:anywhere}
"""

SCRIPT = """
const box = document.querySelector("input");
const rows = [...document.querySelectorAll("li")];
const none = document.querySelector("#none");
box.hidden = false;
box.addEventListener("input", () => {
  const words = box.value.toLowerCase().split(/\\s+/);
  for (const row of rows) {
    row.hidden = !words.every((word) => row.textContent.toLowerCase().includes(word));
  }
  none.hidden = rows.some((row) => !row.hidden);
});
"""


def source_hash(text):
    import base64
    return "'sha256-" + base64.b64encode(hashlib.sha256(text.encode()).digest()).decode() + "'"


def page(index):
    escape = html.escape
    rows = []
    for app in index["apps"]:
        computers = ", ".join(t for p in app["packages"] for t in p["targets"])
        rows.append(
            f'<li><img src="library/{escape(app["icon"]["path"])}" alt="" width="48" height="48">'
            f'<div><h2>{escape(app["name"])}</h2><p>{escape(app["summary"])}</p>'
            f'<p class="muted">{escape(app["version"])} · {escape(app["publisher"])} · '
            f'{escape(app["license"])} · {escape(computers)}</p>'
            f'<p class="muted"><a href="{escape(app["homepage"])}">Web page</a> · '
            f'<a href="{escape(app["source"])}">Source code</a></p></div></li>')
    policy = (f"default-src 'none'; img-src 'self'; style-src {source_hash(STYLE)}; "
              f"script-src {source_hash(SCRIPT)}; base-uri 'none'; form-action 'none'")
    return (
        '<!doctype html>\n<html lang="en">\n<head>\n<meta charset="utf-8">\n'
        f'<meta http-equiv="Content-Security-Policy" content="{policy}">\n'
        '<meta name="viewport" content="width=device-width,initial-scale=1">\n'
        '<meta name="referrer" content="no-referrer">\n'
        '<title>StoreWiz</title>\n<link rel="icon" href="storewiz.svg">\n'
        f'<style>{STYLE}</style>\n</head>\n<body>\n<main>\n'
        '<img src="storewiz.svg" alt="" width="64" height="64">\n<h1>StoreWiz</h1>\n'
        '<p>Find an app, install it with one click and keep it up to date, on Windows, macOS and '
        f'Linux. <a href="{REPOSITORY}#install">Get StoreWiz</a>.</p>\n'
        '<h2>In the library</h2>\n'
        '<p class="muted">A listing means the file is the one that was reviewed. It is not a '
        'promise that the program is safe.</p>\n'
        '<input type="search" placeholder="Search apps" aria-label="Search apps" hidden>\n'
        f'<ul>\n{chr(10).join(rows)}\n</ul>\n'
        '<p id="none" hidden>Nothing matches.</p>\n'
        f'<p class="muted">Updated {escape(index["updated"])}. '
        f'<a href="library/index.json">index.json</a> · <a href="{REPOSITORY}">Add an app</a></p>\n'
        f'</main>\n<script>{SCRIPT}</script>\n</body>\n</html>\n')


class OnlyHttps(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, fp, code, msg, headers, url):
        if not url.startswith("https://"):
            raise OSError("redirected away from https")
        return super().redirect_request(request, fp, code, msg, headers, url)


def download(url, path, size):
    """Saves at most `size` bytes and returns their length and SHA-256."""
    opener = urllib.request.build_opener(OnlyHttps)
    request = urllib.request.Request(url, headers={"User-Agent": "StoreWiz-library-check"})
    digest, length = hashlib.sha256(), 0
    with opener.open(request, timeout=60) as response, open(path, "wb") as out:
        while chunk := response.read(1 << 20):
            length += len(chunk)
            if length > size:
                raise OSError("the download is larger than the entry says")
            digest.update(chunk)
            out.write(chunk)
    return length, digest.hexdigest()


def inspect(ewiz, path):
    done = subprocess.run([ewiz, "inspect", str(path)], capture_output=True, check=True, timeout=600)
    return json.loads(done.stdout)


def targets_of(info):
    """The entry's names for a package's targets. Portable ones run on any computer."""
    return sorted({"any" if t in ("web", "lua", "wasi") else t for t in info["targets"]})


def describe(folder, ewiz, url_base, look=inspect):
    """The fields of an entry that come from the package files themselves."""
    if not https(url_base):
        raise Invalid(["--url-base has to be an https address"])
    found = []
    for path in sorted(folder.glob("*.ewz")):
        info = look(ewiz, path)
        data = path.read_bytes()
        found.append({"id": info["id"], "name": info["name"], "version": info["version"],
                      "packages": [{"targets": targets_of(info),
                                    "url": url_base.rstrip("/") + "/" + path.name,
                                    "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}]})
    if not found:
        raise Invalid([f"there are no .ewz files in {folder}"])
    return found


def verify(ids, ewiz, root=ROOT, get=download, look=inspect):
    entries = {entry["id"]: entry for entry, _ in load(root)}
    unknown = [wanted for wanted in ids if wanted not in entries]
    if unknown:
        raise Invalid([f"there is no entry {wanted!r}" for wanted in unknown])
    problems = []
    for name in ids or sorted(entries):
        entry = entries[name]
        for package in entry["packages"]:
            print(f"Checking {name} {entry['version']}: {package['url']}", flush=True)
            with tempfile.TemporaryDirectory(prefix="storewiz-") as folder:
                path = Path(folder) / "package.ewz"
                try:
                    length, sha = get(package["url"], path, package["size"])
                    if (length, sha) != (package["size"], package["sha256"]):
                        raise ValueError(f"size or sha256 differs: {length} bytes, {sha}")
                    info = look(ewiz, path)
                    for what, expected, actual in (
                            ("id", entry["id"], info["id"]),
                            ("version", entry["version"], info["version"]),
                            ("targets", sorted(package["targets"]), targets_of(info))):
                        if expected != actual:
                            problems.append(f"{name}: the package's {what} is {actual!r}, "
                                            f"the entry says {expected!r}")
                except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
                    problems.append(f"{name}: {error}")
    if problems:
        raise Invalid(problems)


def main(arguments=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("check")
    commands.add_parser("build").add_argument("out", type=Path)
    checking = commands.add_parser("verify")
    checking.add_argument("ids", nargs="*")
    checking.add_argument("--ewiz", required=True)
    describing = commands.add_parser("packages")
    describing.add_argument("folder", type=Path)
    describing.add_argument("--ewiz", required=True)
    describing.add_argument("--url-base", required=True)
    args = parser.parse_args(arguments)
    try:
        if args.command == "check":
            print(f"{len(load())} entries are fine.")
        elif args.command == "build":
            build(args.out)
            print(f"Built {args.out}")
        elif args.command == "packages":
            print(json.dumps(describe(args.folder, args.ewiz, args.url_base), indent=2))
        else:
            verify(args.ids, args.ewiz)
            print("Every package matches its entry.")
    except Invalid as error:
        print(error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
