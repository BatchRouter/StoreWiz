#!/usr/bin/env python3
"""Check the library, build its pages, and verify the packages it lists.

    library.py check
    library.py build OUT
    library.py verify [ID...] --ewiz PATH
    library.py packages FOLDER --ewiz PATH --url-base URL
    library.py kit FOLDER

Only the standard library is needed (Python 3.11 or later).
"""

import argparse
import datetime
import hashlib
import html
import ipaddress
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tarfile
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
RELEASE_FIELDS = ("version", "released", "packages")
PACKAGE_FIELDS = ("targets", "url", "size", "sha256")
LENGTHS = {"name": 60, "summary": 90, "description": 1000, "publisher": 60, "license": 100}
MAX_ENTRY = 64 * 1024
MAX_ICON = 64 * 1024
MAX_PACKAGE = 4 * 1024**3
MAX_INDEX = 4 * 1024 * 1024

# The ExeWiz kit that reads the packages, pinned by the release's digest.
EXEWIZ_URL = "https://github.com/BatchRouter/ExeWiz/releases/download/v0.5.6/ExeWiz-0.5.6-linux-x64.tar.gz"
EXEWIZ_SHA256 = "2acef020f51abb5a0d1a8ebc01cbd7cf33f95105c5a07f0a6bafe7359e0ab176"

# The pattern that semver.org publishes.
SEMVER = re.compile(
    r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(-((0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(\.(0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?"
    r"(\+([0-9a-zA-Z-]+(\.[0-9a-zA-Z-]+)*))?", re.ASCII)
ID_PART = re.compile(r"[a-z0-9][a-z0-9-]*")
RESERVED = {"con", "prn", "aux", "nul", *(f"com{n}" for n in range(10)),
            *(f"lpt{n}" for n in range(10))}
HOST = re.compile(r"(?:[A-Za-z0-9][A-Za-z0-9.-]*|\[(?P<ip>[0-9A-Fa-f:.]+)\])(?::(?P<port>[0-9]{1,5}))?")
GITHUB_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9-]*/[A-Za-z0-9._-]+")
FILE_NAME = re.compile(r"(?:[A-Za-z0-9._-]|\{version\})+\.(?:ewz|ewiz)")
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


def check_fields(value, wanted, where, say, optional=()):
    if not isinstance(value, dict):
        say(f"{where} has to be an object")
        return False
    for name in sorted(set(value) - set(wanted) - set(optional)):
        say(f"{where} has an unknown field: {name!r}")
    missing = [name for name in wanted if name not in value]
    for name in missing:
        say(f"{where} is missing the field {name!r}")
    return not missing


def check_entry(entry, stem, say):
    if not check_fields(entry, FIELDS, "the entry", say, optional=("github",)):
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
    if "github" in entry and check_github(entry["id"], entry["github"], say):
        check_release(entry, say)


def check_github(name, github, say):
    """Where new versions come from. scripts/follow.py reads it."""
    if not check_fields(github, ("repository", "files"), "github", say, optional=("prereleases",)):
        return False
    repository, files = github["repository"], github["files"]
    if not isinstance(repository, str) or not GITHUB_NAME.fullmatch(repository):
        say("github.repository has to look like owner/name")
        return False
    if (not isinstance(files, list) or not 1 <= len(files) <= 8
            or not all(isinstance(file, str) and FILE_NAME.fullmatch(file) for file in files)
            or len(set(files)) != len(files)):
        say("github.files has to list 1 to 8 names of .ewz files")
        return False
    if type(github.get("prereleases", False)) is not bool:
        say("github.prereleases has to be true or false")
        return False
    if name.startswith("com.batchrouter.") and not is_own(github):
        say("only a BatchRouter repository can have an id that starts with com.batchrouter.")
        return False
    return True


def is_own(github):
    return github["repository"].startswith("BatchRouter/")


def release_file(github, version, file):
    """The start of a file's address, and its name in the release of `version`."""
    return f"https://github.com/{github['repository']}/releases/download/", file.replace("{version}", version)


def check_release(entry, say):
    urls = [package.get("url") for package in entry["packages"] if isinstance(package, dict)]
    wanted = [release_file(entry["github"], entry["version"], file) for file in entry["github"]["files"]]
    if len(urls) != len(wanted) or not all(
            isinstance(url, str) and url.startswith(start) and url.count("/") == start.count("/") + 1
            and url.endswith("/" + name) for url, (start, name) in zip(urls, wanted)):
        say("packages has to list the files of github.files, in the same order, from that repository")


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


def index_of(found, stars=None):
    """The index of these entries, and the icon files that belong next to it."""
    apps, icons = [], {}
    for entry, icon in found:
        sha = hashlib.sha256(icon).hexdigest()
        path = f"icons/{entry['id']}.{sha[:12]}.png"
        icons[path] = icon
        apps.append({**{name: entry[name] for name in FIELDS},
                     "icon": {"path": path, "sha256": sha, "size": len(icon)}})
        count = (stars or {}).get(entry["source"])
        if type(count) is int and count >= 0:
            apps[-1]["stars"] = count
    apps.sort(key=lambda app: (-app.get("stars", -1), app["name"].casefold(), app["id"]))
    return {"format": 1, "name": NAME, "homepage": HOMEPAGE,
            "updated": max(app["released"] for app in apps), "apps": apps}, icons


def build(out, root=ROOT, found=None, stars=None, resources=None):
    """Writes OUT/library and the list in OUT/index.html, when that page is there.

    The same input gives the same bytes."""
    index, icons = index_of(found or load(root), stars)
    target = out / "library"
    if target.exists():
        if not (target / "index.json").is_file():
            raise Invalid([f"{target} exists and is not an earlier build"])
        shutil.rmtree(target)
    (target / "icons").mkdir(parents=True)
    for path, icon in icons.items():
        (target / path).write_bytes(icon)
    data = (json.dumps(index, indent=1, ensure_ascii=False) + "\n").encode()
    if len(data) > MAX_INDEX:
        raise Invalid(["index.json is larger than the app reads"])
    (target / "index.json").write_bytes(data)
    if resources:
        (target / "github.json").write_text(json.dumps(resources, indent=1) + "\n", encoding="utf-8")
    page = out / "index.html"
    if page.is_file():
        page.write_bytes(fill(page.read_bytes().decode("utf-8"), index, resources).encode())


SYSTEMS = {"windows": "Windows", "macos": "macOS", "linux": "Linux"}
CHIPS = {"x64": "x64", "arm64": "ARM64"}


def computers(app):
    """The computers an app runs on, in words: `Windows and Linux, on x64 and ARM64`."""
    targets = {target for package in app["packages"] for target in package["targets"]}
    if "any" in targets:
        return "Every computer"
    groups = {}
    for system, name in SYSTEMS.items():
        chips = " and ".join(text for chip, text in CHIPS.items() if f"{system}-{chip}" in targets)
        if chips:
            groups.setdefault(chips, []).append(name)
    return "; ".join(
        f"{' and '.join(filter(None, (', '.join(names[:-1]), names[-1])))}, on {chips}"
        for chips, names in groups.items())


# Use the permanent product IDs from StartWiz, including shortened IDs.
STARTWIZ = "https://batchrouter.github.io/StartWiz/"
PREVIEWS = {"com.batchrouter." + slug for slug in ("filewiz", "keywiz", "mailwiz", "shellwiz")}
SECTIONS = {
    "apiwiz": "api", "benchwiz": "bench", "bootwiz": "boot", "copywiz": "copy",
    "diskwiz": "disk", "exewiz": "exe", "grepwiz": "grep", "hashwiz": "hash",
    "mailwiz": "mail", "mcpwiz": "mcp", "notewiz": "note", "searchwiz": "search",
    "sortwiz": "sort", "spacewiz": "space",
    "storewiz": "store", "taskwiz": "task", "termwiz": "term", "watchwiz": "watch",
    "zipwiz": "zip",
}


def downloads(app):
    """Offer the exact packages in the feed and the other formats for that release."""
    links = []
    packages = app["packages"]
    for package in packages:
        label = "Download .ewz"
        if len(packages) > 1:
            label += " for " + computers({"packages": [package]})
        links.append((label, package["url"]))
    if app["id"].startswith("com.batchrouter."):
        slug = app["id"].removeprefix("com.batchrouter.")
        links.append(("Install options", STARTWIZ + "#product-" + SECTIONS.get(slug, slug)))
        # Use the same repository and exact tag as the package, including previews.
        repo, marker, asset = packages[0]["url"].partition("/releases/download/")
        if marker and repo.startswith("https://github.com/BatchRouter/"):
            links.append(("All files", repo + "/releases/tag/" + asset.split("/")[0]))
    return "".join(f'<a href="{html.escape(url)}">{html.escape(label)}</a>' for label, url in links)


def release_info(source, tag, label, stars):
    """Keep the linked version and the star count legible even when one is missing."""
    version = html.escape(label)
    if tag:
        version = f'<a href="{html.escape(source)}/releases/tag/{html.escape(tag)}">{version}</a>'
    count = ""
    if type(stars) is int and stars >= 0:
        unit = "star" if stars == 1 else "stars"
        count = (f'<a class="repo-stars" href="{html.escape(source)}/stargazers" '
                 f'aria-label="{stars:,} GitHub {unit} for {html.escape(source.split("/")[-1])}">'
                 f'<span aria-hidden="true">★</span> {stars:,}</a>')
    return f'<span class="release-info">{version}{count}</span>'


def version_link(app):
    """Only link to a release tag that matches the exact listed package."""
    source = app["source"]
    version = app["version"]
    tag = ""
    prefix = source + "/releases/download/"
    url = app["packages"][0]["url"]
    if source.startswith("https://github.com/") and url.startswith(prefix):
        candidate = url.removeprefix(prefix).partition("/")[0]
        if urllib.parse.unquote(candidate).removeprefix("v") == version:
            tag = candidate
    channel = "Preview" if app["id"] in PREVIEWS else "Version"
    return release_info(source, tag, f"{channel} {version}", app.get("stars"))


def app_list(index):
    escape = html.escape
    rows = []
    for app in index["apps"]:
        rows.append(
            f'<li class="feature-card"><img src="library/{escape(app["icon"]["path"])}" alt="" '
            f'width="48" height="48" loading="lazy"><div><h3>{escape(app["name"])}</h3>'
            f'<p>{escape(app["summary"])}</p>'
            f'<p class="library-facts">{version_link(app)}</p>'
            f'<p class="library-facts">{escape(app["publisher"])}, {escape(app["license"])}'
            f'<br>{escape(computers(app))}</p>'
            f'<p class="library-downloads">{downloads(app)}</p>'
            f'<p class="library-facts"><a href="{escape(app["homepage"])}">Web page</a> · '
            f'<a href="{escape(app["source"])}">Source code</a></p></div></li>')
    return ('<ul class="library">\n' + "\n".join(rows) + "\n</ul>\n"
            f'<p class="library-facts">Updated {escape(index["updated"])}.</p>')


RESOURCES = {"BuildWiz": "1.8.1", "LoginWiz": "0.1.0"}


def fill(page, index, resources=None):
    """Put the list between the library markers of a web page."""
    start, end = "<!-- library -->", "<!-- /library -->"
    if page.count(start) != 1 or page.count(end) != 1:
        raise Invalid(["index.html needs one <!-- library --> and one <!-- /library -->"])
    if "{{StoreWiz}}" in page:
        store = next(app for app in index["apps"] if app["id"] == "com.batchrouter.storewiz")
        page = page.replace("{{StoreWiz}}", version_link(store))
        page = page.replace("{{StoreWiz-version}}", store["version"])
        # Pin the download and its checksums to the verified edition shown next to them.
        release, marker, _ = store["packages"][0]["url"].rpartition("/")
        if marker and release.startswith(REPOSITORY + "/releases/download/"):
            page = page.replace(f'href="{REPOSITORY}/releases/latest/download/', f'href="{html.escape(release)}/')
    for name, fallback in RESOURCES.items():
        resource = (resources or {}).get(name, {})
        version = resource.get("version", fallback)
        channel = "Preview" if name == "LoginWiz" else "Version"
        info = release_info(f"https://github.com/BatchRouter/{name}", f"v{version}",
                            f"{channel} {version}", resource.get("stars"))
        page = page.replace("{{" + name + "}}", info)
        page = page.replace("{{" + name + "-version}}", version)
    before, rest = page.split(start)
    return f"{before}{start}\n{app_list(index)}\n{end}{rest.split(end)[1]}"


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


def kit(folder, get=download):
    """Puts the pinned ExeWiz for Linux x64 in FOLDER and returns its `ewiz`."""
    folder.mkdir(parents=True, exist_ok=True)
    archive = folder / "exewiz.tar.gz"
    if get(EXEWIZ_URL, archive, 512 * 1024 * 1024)[1] != EXEWIZ_SHA256:
        raise Invalid(["the ExeWiz kit is not the pinned one"])
    with tarfile.open(archive) as files:
        files.extractall(folder, filter="data")
    return folder / "ewiz"


def inspect(ewiz, path):
    # A package comes from someone else, so what reads it gets no token and none of the run's files.
    clean = {name: value for name, value in os.environ.items()
             if "TOKEN" not in name.upper() and not name.upper().startswith(("GITHUB_", "ACTIONS_"))}
    done = subprocess.run([str(ewiz), "inspect", str(path)], capture_output=True, check=True,
                          timeout=600, env=clean)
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


def fetch(package, path, get=download):
    """Downloads a package and compares it with its entry."""
    length, sha = get(package["url"], path, package["size"])
    if length < package["size"]:
        raise OSError(f"the download stopped after {length} bytes; its size or sha256 differs")
    if (length, sha) != (package["size"], package["sha256"]):
        raise ValueError(f"size or sha256 differs: {length} bytes, {sha}")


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
                    fetch(package, path, get)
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
    commands.add_parser("kit").add_argument("folder", type=Path)
    args = parser.parse_args(arguments)
    try:
        if args.command == "check":
            print(f"{len(load())} entries are fine.")
        elif args.command == "build":
            build(args.out)
            print(f"Built {args.out}")
        elif args.command == "kit":
            print(kit(args.folder))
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
