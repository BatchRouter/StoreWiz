#!/usr/bin/env python3
"""Take new versions from GitHub releases, for entries that have a `github` field.

    follow.py look [--ewiz PATH]              compare GitHub, the entries and the published list
    follow.py update ID... [--ewiz PATH]      write the newest version into the entries
    follow.py publish                         start the run that publishes the website
    follow.py tell                            open issues for what `look` found

BatchRouter's own apps move to a new version by themselves. A new version from someone else waits
until a person merges it. The published list is the memory: with it, an older version or a file
that was changed under the same version is noticed. Without --ewiz, the pinned ExeWiz for Linux
is fetched. GH_TOKEN is used when it is set.
"""

import argparse
import base64
import dataclasses
import http.client
import json
import os
import re
import subprocess
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

import library

API = "https://api.github.com"
LIVE = library.HOMEPAGE + "library/index.json"
THIS = library.REPOSITORY.removeprefix("https://github.com/")
MAX_ANSWER = 32 * 1024 * 1024


class Refused(Exception):
    """A release that cannot be listed. The text is the same every time, so it is told only once."""


@dataclasses.dataclass
class Result:
    found: list  # What to publish: pairs of entry and icon, as library.load gives.
    waiting: list  # New versions from other publishers: complete entries.
    problems: list  # One sentence each.


def read(url, token=None):
    request = urllib.request.Request(url, headers={"User-Agent": "StoreWiz-library-check"})
    if token:
        # Unredirected, so that the token never follows a redirect to another server.
        request.add_unredirected_header("Authorization", f"Bearer {token}")
    with urllib.request.build_opener(library.OnlyHttps).open(request, timeout=60) as response:
        data = response.read(MAX_ANSWER + 1)
    if len(data) > MAX_ANSWER:
        raise OSError(f"the answer from {url} is too large")
    return json.loads(data)


def releases_of(repository):
    try:
        return read(f"{API}/repos/{repository}/releases?per_page=30", os.environ.get("GH_TOKEN"))
    except urllib.error.HTTPError as error:
        if error.code == 404:
            raise Refused(f"there is no public repository {repository}") from error
        raise


def published():
    """The list that people get now. Without it there is no memory, so nothing goes on."""
    try:
        live = read(LIVE)
        if live["format"] != 1:
            raise ValueError("its format is another one")
        return live
    except (OSError, ValueError, KeyError, TypeError, http.client.HTTPException) as error:
        raise library.Invalid([f"cannot read the published list: {error}"]) from error


def order(version):
    """A key that sorts versions as semver.org says."""
    core, _, before = version.split("+")[0].partition("-")
    parts = tuple((0, int(part), "") if part.isdigit() else (1, 0, part) for part in before.split("."))
    return tuple(map(int, core.split("."))), (0, parts) if before else (1, ())


def newest(entry, releases):
    """The newest release of an entry, without the targets."""
    github = entry["github"]
    early = github.get("prereleases", False)
    versions = {}
    for release in releases:
        version = release["tag_name"].removeprefix("v")
        if (release["draft"] or len(version) > 100 or not library.SEMVER.fullmatch(version)
                or not early and (release["prerelease"] or "-" in version.split("+")[0])):
            continue
        versions.setdefault(version, release)
    if not versions:
        raise Refused(f"{github['repository']} has no release with a version number")
    version = max(versions, key=order)
    release = versions[version]
    assets = {asset["name"]: asset for asset in release["assets"] if asset["state"] == "uploaded"}
    packages = []
    for file in github["files"]:
        start, name = library.release_file(github, version, file)
        if name not in assets:
            raise Refused(f"release {version} has no file {name}")
        asset = assets[name]
        url = asset["browser_download_url"]
        if urllib.parse.unquote(url) != f"{start}{release['tag_name']}/{name}":
            raise Refused(f"{github['repository']} was moved or renamed")
        digest = asset.get("digest") or ""
        if not re.fullmatch(r"sha256:[0-9a-f]{64}", digest):
            raise Refused(f"GitHub has no SHA-256 for {name} in release {version}")
        packages.append({"url": url, "size": asset["size"], "sha256": digest.removeprefix("sha256:")})
    return {"version": version, "released": release["published_at"][:10], "packages": packages}


def is_new(now, fresh):
    """Whether `fresh` is a later version than `now`. The same version has to be the same files."""
    if order(fresh["version"]) != order(now["version"]):
        if order(fresh["version"]) < order(now["version"]):
            raise Refused(f"version {now['version']} is listed, but GitHub's newest is {fresh['version']}")
        return True
    files = [{name: package[name] for name in ("url", "size", "sha256")} for package in now["packages"]]
    if fresh["version"] != now["version"] or fresh["packages"] != files:
        raise Refused(f"the files of version {now['version']} were changed after it was listed")
    return False


def prove(entry, fresh, ewiz, get, look):
    """The entry with its new version, after ExeWiz read the downloaded packages."""
    packages = []
    for package in fresh["packages"]:
        print(f"Checking {entry['id']} {fresh['version']}: {package['url']}", flush=True)
        with tempfile.TemporaryDirectory(prefix="storewiz-") as folder:
            path = Path(folder) / "package.ewz"
            try:
                library.fetch(package, path, get)
            except ValueError as error:
                raise Refused(f"a file of version {fresh['version']} is not the one GitHub describes") from error
            try:
                info = look(ewiz, path)
                name, version, targets = info["id"], info["version"], library.targets_of(info)
            except (subprocess.CalledProcessError, ValueError, KeyError, TypeError) as error:
                raise Refused(f"ExeWiz cannot read a file of version {fresh['version']}") from error
        if name != entry["id"]:
            raise Refused(f"a file of version {fresh['version']} is another program")
        if version != fresh["version"]:
            raise Refused(f"a file of release {fresh['version']} has another version inside")
        packages.append({"targets": targets, **package})
    new = {**entry, **fresh, "packages": packages}
    problems = []
    library.check_entry(new, entry["id"], problems.append)
    if problems:
        raise Refused(f"version {fresh['version']} cannot be listed: {'; '.join(problems)}")
    return new


def listed(entry, live):
    """An own app with the version that is published now, when that one is later than the entry's."""
    start = library.release_file(entry["github"], "", "")[0]
    for app in live["apps"]:
        if app["id"] == entry["id"] and order(app["version"]) > order(entry["version"]) and all(
                package["url"].startswith(start) for package in app["packages"]):
            return {**entry, **{name: app[name] for name in library.RELEASE_FIELDS}}
    return entry


def follow(found, live, ewiz, releases=releases_of, get=library.download, look=library.inspect):
    """One app that fails keeps its version and does not stop the others."""
    result = Result([], [], [])
    for entry, icon in found:
        now = entry
        if "github" in entry:
            own = library.is_own(entry["github"])
            now = listed(entry, live) if own else entry
            try:
                fresh = newest(entry, releases(entry["github"]["repository"]))
                if is_new(now, fresh):
                    new = prove(entry, fresh, ewiz, get, look)
                    if own:
                        now = new
                    else:
                        result.waiting.append(new)
            except Refused as error:
                result.problems.append(f"{entry['name']}: {error}")
            except (OSError, http.client.HTTPException, subprocess.TimeoutExpired,
                    ValueError, KeyError, TypeError) as error:
                # The next run tries again, so nobody has to hear about it.
                print(f"::warning::{entry['id']}: {str(error).splitlines()[0] if str(error) else 'no answer'}")
        result.found.append((now, icon))
    return result


def newest_library(ewiz, root=library.ROOT, live=None):
    result = follow(library.load(root), live if live is not None else published(), ewiz)
    for problem in result.problems:
        print(f"::warning::{problem}")
    return result


def public_stars():
    """One paged request for the public repositories shared by the library."""
    counts = {}
    for page in range(1, 51):
        repos = read(f"{API}/orgs/BatchRouter/repos?type=public&per_page=100&page={page}",
                     os.environ.get("GH_TOKEN"))
        if not isinstance(repos, list):
            raise ValueError("GitHub did not return a list of repositories")
        for repo in repos:
            path, count = repo["full_name"], repo["stargazers_count"]
            if (isinstance(path, str) and path.startswith("BatchRouter/") and library.GITHUB_NAME.fullmatch(path)
                    and repo.get("private") is False and type(count) is int and count >= 0):
                counts["https://github.com/" + path] = count
        if len(repos) < 100:
            break
    return counts


def web_metadata(live, get=read, counts=public_stars, releases=releases_of):
    """Only take counts and validated resource versions from the last successful website."""
    errors = (OSError, ValueError, KeyError, TypeError, http.client.HTTPException, Refused)
    stars = {app["source"]: app["stars"] for app in live["apps"] if "stars" in app}
    try:
        previous = get(library.HOMEPAGE + "library/github.json")
        if not isinstance(previous, dict):
            previous = {}
    except errors:
        previous = {}
    try:
        stars.update(counts())
    except errors:
        print("::warning::GitHub star counts are unavailable. Keeping published counts.")

    resources = {}
    for name, fallback in library.RESOURCES.items():
        repo = "BatchRouter/" + name
        source = "https://github.com/" + repo
        old = previous.get(name)
        old = old if isinstance(old, dict) else {}
        version = old.get("version")
        if (not isinstance(version, str) or len(version) > 100 or not library.SEMVER.fullmatch(version)
                or order(version) < order(fallback)):
            version = fallback
        # These two tools have no installable library entry. Check their expected assets
        # with the same digest, repository and release-channel rules as the packages.
        files = ["BuildWiz-{version}.zip"] if name == "BuildWiz" else [
            "loginwiz-linux-x64.tar.gz", "loginwiz-windows-x64.zip"]
        github = {"repository": repo, "files": [*files, "SHA256SUMS"], "prereleases": name == "LoginWiz"}
        try:
            fresh = newest({"github": github}, releases(repo))
            if (order(fresh["version"]) > order(version)
                    and f'/releases/download/v{fresh["version"]}/' in urllib.parse.unquote(fresh["packages"][0]["url"])):
                version = fresh["version"]
        except errors:
            print(f"::warning::Could not confirm {name}'s assets, keeping {version}.")
        resources[name] = {"version": version}
        count = stars.get(source, old.get("stars"))
        if type(count) is int and count >= 0:
            resources[name]["stars"] = count
    return stars, resources, previous


def update(ids, ewiz, root=library.ROOT, releases=releases_of, get=library.download, look=library.inspect):
    """Write the newest version into the entries. A new entry may leave out the three fields."""
    problems = []
    for name in ids:
        path = root / "library" / "apps" / f"{name}.json"
        try:
            entry = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=library.no_twice)
            wrong = []
            if not library.check_github(name, entry.get("github"), wrong.append):
                raise Refused("; ".join(wrong))
            fresh = newest(entry, releases(entry["github"]["repository"]))
            if all(field in entry for field in library.RELEASE_FIELDS) and not is_new(entry, fresh):
                print(f"{name} {entry['version']} is the newest.")
                continue
            path.write_text(text_of(prove(entry, fresh, ewiz, get, look)), encoding="utf-8", newline="\n")
            print(f"{name} is now {fresh['version']}.")
        except (Refused, OSError, ValueError, http.client.HTTPException, subprocess.TimeoutExpired) as error:
            problems.append(f"{name}: {error}")
    if problems:
        raise library.Invalid(problems)


def text_of(entry):
    fields = (*library.FIELDS, "github")
    return json.dumps({name: entry[name] for name in fields if name in entry}, indent=2, ensure_ascii=False) + "\n"


def gh(*arguments, data=None):
    """What `gh api` answers, or None when there is nothing at the address."""
    command = ["gh", "api", *arguments, *(("--input", "-") if data is not None else ())]
    done = subprocess.run(command, input=json.dumps(data) if data is not None else None,
                          capture_output=True, text=True, encoding="utf-8", timeout=60)
    if done.returncode:
        if "HTTP 404" in done.stderr:
            return None
        raise library.Invalid([done.stderr.strip()])
    return json.loads(done.stdout) if done.stdout.strip() else {}


def told(api, state):
    pages = api(f"repos/{THIS}/issues?creator=github-actions%5Bbot%5D&state={state}&per_page=100",
                "--paginate", "--slurp")
    return {issue["title"] for page in pages for issue in page}


def tell(waiting, problems, api=gh):
    """Open an issue for each new thing. A closed one stays closed."""
    known = told(api, "all")
    for problem in problems:
        problem = problem[:250]  # GitHub allows 256 characters in a title.
        if problem not in known:
            issue(api, problem, "The library keeps the version it has. This is said only once.\n\n"
                                "Close this when it is solved. The library looks again every hour.")
    for new in waiting:
        # The job that made this read other people's packages, so it is checked again here.
        wrong = []
        library.check_entry(new, new["id"], wrong.append)
        if wrong or "github" not in new or library.is_own(new["github"]):
            raise library.Invalid(wrong or ["this is not an update from another publisher"])
        title = f"{new['name']} {new['version']} is ready to review"
        if title in known:
            continue
        path = f"library/apps/{new['id']}.json"
        file = api(f"repos/{THIS}/contents/{path}?ref=dev")
        entry = json.loads(base64.b64decode(file["content"])) if file else None
        if entry is None or order(entry["version"]) >= order(new["version"]):
            continue  # Someone already did it on dev.
        branch = f"update/{new['id']}-{new['version'].replace('+', '-')}"
        if api(f"repos/{THIS}/git/ref/heads/{branch}") is None:
            top = api(f"repos/{THIS}/git/ref/heads/dev")["object"]["sha"]
            api(f"repos/{THIS}/git/refs", data={"ref": f"refs/heads/{branch}", "sha": top})
        text = text_of({**entry, **{name: new[name] for name in library.RELEASE_FIELDS}}).encode()
        there = api(f"repos/{THIS}/contents/{path}?ref={branch}")
        if base64.b64decode(there["content"]) != text:
            api("-X", "PUT", f"repos/{THIS}/contents/{path}", data={
                "message": f"Update {new['name']} to {new['version']}", "branch": branch,
                "sha": there["sha"], "content": base64.b64encode(text).decode()})
        page = f"https://github.com/{new['github']['repository']}/releases"
        issue(api, title, f"The file is the one GitHub describes, and ExeWiz reads the right id and version "
                          f"from it. That does not say the program is safe.\n\n"
                          f"1. Read [what changed]({page}).\n"
                          f"2. [Open the pull request]({library.REPOSITORY}/compare/dev...{branch}?expand=1) "
                          f"and merge it after its checks.\n\nTo skip this version, close this issue.")


def issue(api, title, body):
    api(f"repos/{THIS}/issues", data={"title": title, "body": body})
    print(f"Told: {title}")


def publish(api=gh):
    """Start the run that publishes, unless one is busy. A failed one is told and tried again."""
    where = f"repos/{THIS}/actions/workflows/library.yml"
    runs = api(f"{where}/runs?branch=main&event=workflow_dispatch&per_page=1")["workflow_runs"]
    if runs and runs[0]["status"] != "completed":
        print("The website is being published already.")
        return
    title = "The app list could not be published"
    if runs and runs[0]["conclusion"] != "success" and title not in told(api, "open"):
        issue(api, title, f"The [last run]({runs[0]['html_url']}) did not finish. It is tried again every hour.\n\n"
                          "Close this when it works again.")
    api(f"{where}/dispatches", data={"ref": "main"})
    print("Started the run that publishes the website.")


def output(**values):
    if path := os.environ.get("GITHUB_OUTPUT"):
        with open(path, "a", encoding="utf-8") as file:
            file.writelines(f"{name}={json.dumps(value)}\n" for name, value in values.items())


def look(ewiz):
    live = published()
    result = follow(library.load(), live, ewiz)
    stars, resources, previous = web_metadata(live)
    index = library.index_of(result.found, stars)[0]
    before = {app["id"]: app["version"] for app in live["apps"]}
    for app in index["apps"]:
        if before.get(app["id"]) != app["version"]:
            print(f"{app['name']}: {before.get(app['id'], 'not listed')} -> {app['version']}")
    for new in result.waiting:
        print(f"{new['name']} {new['version']} waits for a review.")
    for problem in result.problems:
        print(f"::warning::{problem}")
    changed = index != live or resources != previous
    print("The website is out of date." if changed else "The website is up to date.")
    output(publish=changed, waiting=result.waiting, problems=result.problems)


def main(arguments=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("look").add_argument("--ewiz")
    updating = commands.add_parser("update")
    updating.add_argument("ids", nargs="+")
    updating.add_argument("--ewiz")
    commands.add_parser("publish")
    commands.add_parser("tell")
    args = parser.parse_args(arguments)
    try:
        if args.command == "publish":
            publish()
        elif args.command == "tell":
            tell(json.loads(os.environ["WAITING"]), json.loads(os.environ["PROBLEMS"]))
        else:
            with tempfile.TemporaryDirectory(prefix="storewiz-kit-") as folder:
                ewiz = args.ewiz or library.kit(Path(folder))
                look(ewiz) if args.command == "look" else update(args.ids, ewiz)
    except library.Invalid as error:
        print(error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
