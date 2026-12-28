import base64
import contextlib
import copy
import hashlib
import io
import json
import subprocess
import sys
import tempfile
import unittest
import urllib.error
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import follow  # noqa: E402
import library  # noqa: E402
from test_library import PNG, entry  # noqa: E402

BODY = b"hello"
SHA = hashlib.sha256(BODY).hexdigest()


def release(version, repository="example/a", tag=None, **changes):
    tag = tag or f"v{version}"
    asset = {"name": "A.ewz", "state": "uploaded", "size": len(BODY), "digest": f"sha256:{SHA}",
             "browser_download_url": f"https://github.com/{repository}/releases/download/{tag}/A.ewz"}
    asset.update(changes.pop("asset", {}))
    return {"tag_name": tag, "draft": False, "prerelease": False,
            "published_at": "2026-02-03T04:05:06Z", "assets": [asset], **changes}


def app(version="1.0.0", own=False, **changes):
    repository = "BatchRouter/A" if own else "example/a"
    return entry(**{"id": "com.batchrouter.a" if own else "org.example.a", "version": version,
                    "github": {"repository": repository, "files": ["A.ewz"]},
                    "packages": [{"targets": ["linux-x64"], "size": len(BODY), "sha256": SHA,
                                  "url": f"https://github.com/{repository}/releases/download/v{version}/A.ewz"}],
                    **changes})


def live(*entries):
    return library.index_of([(value, PNG) for value in entries])[0]


def get(url, path, size):
    path.write_bytes(BODY)
    return len(BODY), SHA


def quiet(call, *arguments, **named):
    with contextlib.redirect_stdout(io.StringIO()) as out:
        value = call(*arguments, **named)
    return value, out.getvalue()


class Website(unittest.TestCase):
    def test_numeric_stars_zero_missing_and_stable_ties(self):
        found = [(entry(name=name, id=f"org.example.{name}", source=f"https://github.com/BatchRouter/{name}"), PNG)
                 for name in "edcba"]
        counts = {app["source"]: n for (app, _), n in zip(found, [None, 0, 1000, 2, 2])}
        index = library.index_of(found, counts)[0]
        self.assertEqual([app["name"] for app in index["apps"]], list("cabde"))
        self.assertEqual(index["apps"][3]["stars"], 0)
        self.assertNotIn("stars", index["apps"][-1])
        html = library.app_list(index)
        self.assertIn("1,000 GitHub stars for c", html)
        self.assertIn("0 GitHub stars for d", html)
        self.assertEqual(html.count("/stargazers"), 4)

    def test_current_versions_and_package_links_stay_together(self):
        value = app("2.0.0", own=True, id="com.batchrouter.storewiz", source=library.REPOSITORY)
        value["packages"][0]["url"] = library.REPOSITORY + "/releases/download/v2.0.0/StoreWiz-Setup.ewz"
        index = library.index_of([(value, PNG)], {library.REPOSITORY: 1})[0]
        page = (library.ROOT / "site/index.html").read_text(encoding="utf-8")
        rendered = library.fill(page, index, {"BuildWiz": {"version": "2.1.0", "stars": 12}})
        self.assertIn('"softwareVersion": "2.0.0"', rendered)
        self.assertIn('/releases/download/v2.0.0/SHA256SUMS', rendered)
        self.assertIn('/releases/tag/v2.0.0">Version 2.0.0', rendered)
        self.assertIn('1 GitHub star for StoreWiz', rendered)
        self.assertIn('/releases/download/v2.1.0/BuildWiz-2.1.0.zip', rendered)
        self.assertNotIn("{{", rendered)

    def test_api_outage_retains_counts_and_resources(self):
        def offline(*_):
            raise OSError("offline")

        old = {"BuildWiz": {"version": "3.0.0", "stars": 14}, "LoginWiz": {"version": "0.1.0"}}
        shown = live(app(stars=7))
        shown["apps"][0]["stars"] = 7
        (counts, resources, _), _ = quiet(follow.web_metadata, shown, lambda _: old, offline, offline)
        self.assertEqual(counts[shown["apps"][0]["source"]], 7)
        self.assertEqual(resources, old)

    def test_star_changes_alone_start_a_publish(self):
        entries = [(app(), PNG)]
        shown = library.index_of(entries)[0]
        source = shown["apps"][0]["source"]
        metadata = {name: {"version": version} for name, version in library.RESOURCES.items()}
        with mock.patch.object(follow, "published", return_value=shown), \
                mock.patch.object(library, "load", return_value=entries), \
                mock.patch.object(follow, "follow", return_value=follow.Result(entries, [], [])), \
                mock.patch.object(follow, "web_metadata", return_value=({source: 0}, metadata, metadata)), \
                mock.patch.object(follow, "output") as output:
            quiet(follow.look, None)
            self.assertTrue(output.call_args.kwargs["publish"])
            shown["apps"][0]["stars"] = 0
            quiet(follow.look, None)
            self.assertFalse(output.call_args.kwargs["publish"])

    def test_new_buildwiz_needs_expected_uploaded_asset_and_digest(self):
        repo = "BatchRouter/BuildWiz"
        release_info = release("2.0.0", repo)
        files = ["BuildWiz-2.0.0.zip", "SHA256SUMS"]
        asset = release_info["assets"][0]
        release_info["assets"] = [{**asset, "name": name, "browser_download_url":
                                   f"https://github.com/{repo}/releases/download/v2.0.0/{name}"} for name in files]
        def resources():
            return quiet(follow.web_metadata, live(app()), lambda _: {}, lambda: {},
                         lambda name: [release_info] if name == repo else [])[0][1]
        self.assertEqual(resources()["BuildWiz"]["version"], "2.0.0")
        release_info["assets"][0]["digest"] = None
        self.assertEqual(resources()["BuildWiz"]["version"], library.RESOURCES["BuildWiz"])


class Follow(unittest.TestCase):
    def run_follow(self, value, releases, shown=None, get=get, look=None, inside=None):
        def reads(ewiz, path):
            return {"id": value["id"], "version": inside or releases[0]["tag_name"].removeprefix("v"),
                    "targets": ["web"]}

        def answer(repository):
            if isinstance(releases, Exception):
                raise releases
            return releases

        result, self.said = quiet(follow.follow, [(value, PNG)], live(shown or value), "ewiz",
                                  answer, get, look or reads)
        return result, result.found[0][0]

    def refused(self, expected, value, releases, **named):
        result, now = self.run_follow(value, releases, **named)
        self.assertEqual(len(result.problems), 1, self.said)
        self.assertIn(expected, result.problems[0])
        self.assertEqual(result.waiting, [])
        return now

    def test_versions_sort_as_semver_says(self):
        versions = ["1.0.0-alpha", "1.0.0-alpha.1", "1.0.0-alpha.beta", "1.0.0-beta", "1.0.0-beta.2",
                    "1.0.0-beta.11", "1.0.0-rc.1", "1.0.0", "1.0.9", "1.0.10", "1.10.0", "2.0.0"]
        self.assertEqual(sorted(reversed(versions), key=follow.order), versions)
        self.assertEqual(follow.order("1.0.0+a"), follow.order("1.0.0+b"))

    def test_an_own_app_moves_by_itself(self):
        result, now = self.run_follow(app(own=True), [release("1.1.0", "BatchRouter/A")])
        self.assertEqual((now["version"], now["released"], result.waiting, result.problems),
                         ("1.1.0", "2026-02-03", [], []))
        self.assertEqual(now["packages"][0]["targets"], ["any"])

    def test_another_publisher_waits(self):
        result, now = self.run_follow(app(), [release("1.1.0")])
        self.assertEqual(now["version"], "1.0.0")
        self.assertEqual([new["version"] for new in result.waiting], ["1.1.0"])

    def test_an_own_app_never_falls_back_to_its_older_entry(self):
        shown = app("1.2.0", own=True)
        releases = [release("1.2.0", "BatchRouter/A")]
        result, now = self.run_follow(app(own=True), releases, shown=shown, get=None)
        self.assertEqual((now["version"], result.problems), ("1.2.0", []))
        _, now = self.run_follow(app(own=True), OSError("offline"), shown=shown)
        self.assertEqual(now["version"], "1.2.0")

    def test_the_published_list_does_not_approve_another_publisher(self):
        _, now = self.run_follow(app(), [release("1.2.0")], shown=app("1.2.0"))
        self.assertEqual(now["version"], "1.0.0")

    def test_refusals(self):
        self.refused("GitHub's newest is 0.9.0", app(), [release("0.9.0")])
        self.refused("no SHA-256", app(), [release("1.1.0", asset={"digest": None})])
        self.refused("no SHA-256", app(), [release("1.1.0", asset={"digest": "md5:1"})])
        self.refused("has no file A.ewz", app(), [release("1.1.0", asset={"name": "B.ewz"})])
        self.refused("has no file A.ewz", app(), [release("1.1.0", asset={"state": "starter"})])
        self.refused("moved or renamed", app(), [release("1.1.0", "stranger/a")])
        self.refused("were changed", app(), [release("1.0.0", asset={"digest": "sha256:" + "0" * 64})])
        self.refused("were changed", app(), [release("1.0.0", asset={"size": 6})])
        self.refused("were changed", app(), [release("1.0.0+2")])
        self.refused("no release with a version", app(), [])
        self.refused("another version inside", app(), [release("1.1.0")], inside="1.0.0")
        self.refused("another program", app(), [release("1.1.0")],
                     look=lambda *_: {"id": "org.example.z", "version": "1.1.0", "targets": ["web"]})
        self.refused("cannot be listed", app(), [release("1.1.0")],
                     look=lambda *_: {"id": "org.example.a", "version": "1.1.0", "targets": ["amiga"]})
        self.refused("not the one GitHub describes", app(), [release("1.1.0")],
                     get=lambda url, path, size: (len(BODY), "0" * 64))

        def broken(*_):
            raise subprocess.CalledProcessError(1, "ewiz")

        now = self.refused("cannot read", app(own=True), [release("1.1.0", "BatchRouter/A")], look=broken)
        self.assertEqual(now["version"], "1.0.0")

    def test_a_shaky_network_is_not_told_to_anyone(self):
        for error in (OSError("offline"), ValueError("not JSON"),
                      urllib.error.HTTPError("https://api.github.com", 403, "limit", {}, None)):
            result, now = self.run_follow(app(), error)
            self.assertEqual((result.problems, now["version"]), ([], "1.0.0"))
            self.assertIn("::warning::", self.said)
        result, _ = self.run_follow(app(), [release("1.1.0")], get=lambda *_: (2, "0" * 64))
        self.assertEqual((result.problems, result.waiting), ([], []))
        result, _ = self.run_follow(app(), [{"tag_name": "v1.1.0"}])
        self.assertEqual(result.problems, [])

    def test_one_app_does_not_stop_the_next(self):
        bad, good = app(), app(own=True)

        def answer(repository):
            if repository == "example/a":
                raise follow.Refused("gone")
            return [release("1.1.0", "BatchRouter/A")]

        result, _ = quiet(follow.follow, [(bad, PNG), (good, PNG), (entry(id="org.example.b"), PNG)],
                          live(bad, good), "ewiz", answer, get,
                          lambda *_: {"id": good["id"], "version": "1.1.0", "targets": ["web"]})
        self.assertEqual([now["version"] for now, _ in result.found], ["1.0.0", "1.1.0", "1.0.0"])
        self.assertEqual(result.problems, ["A <b>: gone"])

    def test_which_release_counts(self):
        releases = [release("3.0.0", draft=True), release("2.0.0", prerelease=True), release("1.9.0-rc.1"),
                    release("1.2.0", tag="1.2.0"), release("1.10.0"), release("9", tag="nightly")]
        self.assertEqual(follow.newest(app(), releases)["version"], "1.10.0")
        early = app(github={"repository": "example/a", "files": ["A.ewz"], "prereleases": True})
        self.assertEqual(follow.newest(early, releases)["version"], "2.0.0")
        named = app(github={"repository": "example/a", "files": ["A-{version}.ewz"]})
        url = "https://github.com/example/a/releases/download/v1.1.0/A-1.1.0.ewz"
        found = follow.newest(named, [release("1.1.0", asset={"name": "A-1.1.0.ewz", "browser_download_url": url})])
        self.assertEqual(found["packages"][0]["url"], url)

    def test_the_github_field(self):
        def problems(value):
            said = []
            library.check_entry(value, value["id"], said.append)
            return "\n".join(said)

        self.assertEqual(problems(app()), "")
        github = app()["github"]
        for changes, expected in (
                ({"repository": "example"}, "owner/name"), ({"repository": "../a/b"}, "owner/name"),
                ({"files": []}, "1 to 8"), ({"files": ["a/b.ewz"]}, "1 to 8"), ({"files": ["A.exe"]}, "1 to 8"),
                ({"files": ["A.ewz", "A.ewz"]}, "1 to 8"), ({"prereleases": 1}, "true or false"),
                ({"extra": 1}, "unknown field"), ({"files": ["B.ewz"]}, "same order"),
                ({"repository": "example/b"}, "same order")):
            with self.subTest(changes=changes):
                self.assertIn(expected, problems(app(github={**github, **changes})))
        for name in ("example/a", "BatchRouter-x/a"):
            stolen = app(id="com.batchrouter.a", github={**github, "repository": name})
            self.assertIn("only a BatchRouter repository", problems(stolen))

    def test_the_index_has_no_github_field(self):
        self.assertNotIn("github", live(app())["apps"][0])

    def test_every_wiz_entry_follows_its_own_repository(self):
        for value, _ in library.load():
            self.assertEqual(value["source"], f"https://github.com/{value['github']['repository']}")

    def test_no_token_for_the_program_that_reads_packages(self):
        done = mock.Mock(stdout=b"{}")
        with mock.patch.dict("os.environ", {"GH_TOKEN": "x", "GITHUB_OUTPUT": "x", "ACTIONS_RUNTIME_URL": "x"}), \
                mock.patch("subprocess.run", return_value=done) as run:
            library.inspect("ewiz", "a.ewz")
        self.assertFalse({"GH_TOKEN", "GITHUB_OUTPUT", "ACTIONS_RUNTIME_URL"} & set(run.call_args.kwargs["env"]))
        self.assertIn("PATH", run.call_args.kwargs["env"])

    def test_a_kit_that_is_not_the_pinned_one(self):
        with tempfile.TemporaryDirectory() as folder, self.assertRaisesRegex(library.Invalid, "pinned"):
            library.kit(Path(folder), get)

    def test_no_published_list_stops_everything(self):
        for answer in (OSError("offline"), [{"format": 2}]):
            with mock.patch.object(follow, "read", side_effect=answer), self.assertRaises(library.Invalid):
                follow.published()

    def test_update_writes_the_entry(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "library/apps").mkdir(parents=True)
            path = root / "library/apps/org.example.a.json"
            new = {name: value for name, value in app().items() if name not in library.RELEASE_FIELDS}
            path.write_text(json.dumps(new), encoding="utf-8")
            info = {"id": "org.example.a", "version": "1.1.0", "targets": ["web"]}
            run = lambda: quiet(follow.update, ["org.example.a"], "ewiz", root, lambda _: [release("1.1.0")],
                                get, lambda *_: info)
            run()
            self.assertEqual(json.loads(path.read_text(encoding="utf-8"))["version"], "1.1.0")
            self.assertIn("is the newest", run()[1])
            with self.assertRaisesRegex(library.Invalid, "org.example.z"):
                quiet(follow.update, ["org.example.z"], "ewiz", root)


class GitHub:
    """Enough of GitHub's API to remember issues, branches and one file."""

    def __init__(self, value=None):
        self.issues, self.calls = [], []
        self.files = {"dev": value and follow.text_of(value).encode()}
        self.runs = []

    def __call__(self, *arguments, data=None):
        address = next(argument for argument in arguments if argument.startswith("repos/"))
        self.calls.append((address, data))
        if "/issues?" in address:
            return [[i for i in self.issues if "state=all" in address or i["state"] == "open"]]
        if address.endswith("/issues"):
            self.issues.append({**data, "state": "open"})
        elif "/git/ref/heads/" in address:
            return {"object": {"sha": "top"}} if address.split("/heads/")[1] in self.files else None
        elif address.endswith("/git/refs"):
            self.files[data["ref"].removeprefix("refs/heads/")] = self.files["dev"]
        elif "/contents/" in address and data:
            self.files[data["branch"]] = base64.b64decode(data["content"])
        elif "/contents/" in address:
            content = self.files[address.split("?ref=")[1]]
            return content and {"sha": "s", "content": base64.b64encode(content).decode()}
        elif "/runs?" in address:
            return {"workflow_runs": self.runs}
        return {}

    def started(self):
        return [data for address, data in self.calls if address.endswith("/dispatches")]


class Tell(unittest.TestCase):
    def test_a_new_version_gets_one_branch_and_one_issue(self):
        api = GitHub(app(description="Newer words on dev."))
        for _ in range(2):
            quiet(follow.tell, [app("1.1.0")], ["A: gone", "x" * 300], api)
        self.assertEqual([issue["title"] for issue in api.issues],
                         ["A: gone", "x" * 250, "A <b> 1.1.0 is ready to review"])
        written = json.loads(api.files["update/org.example.a-1.1.0"])
        self.assertEqual((written["version"], written["description"]), ("1.1.0", "Newer words on dev."))
        self.assertEqual(json.loads(api.files["dev"])["version"], "1.0.0")

    def test_a_closed_issue_stays_closed(self):
        api = GitHub(app())
        quiet(follow.tell, [app("1.1.0")], [], api)
        api.issues[0]["state"] = "closed"
        quiet(follow.tell, [app("1.1.0")], [], api)
        self.assertEqual(len(api.issues), 1)

    def test_nothing_when_dev_has_it(self):
        for value in (app("1.1.0"), None):
            api = GitHub(value)
            quiet(follow.tell, [app("1.1.0")], [], api)
            self.assertEqual((api.issues, list(api.files)), ([], ["dev"]))

    def test_it_does_not_trust_what_it_is_given(self):
        wrong = copy.deepcopy(app("1.1.0"))
        wrong["id"] = "../../x"
        for value in (wrong, app("1.1.0", own=True), entry()):
            api = GitHub(app())
            with self.assertRaises(library.Invalid):
                quiet(follow.tell, [value], [], api)
            self.assertEqual((api.issues, list(api.files)), ([], ["dev"]))

    def test_publishing(self):
        done = {"status": "completed", "conclusion": "success", "html_url": "https://example.org"}
        for runs, started, told in (([], 1, 0), ([done], 1, 0), ([{**done, "status": "queued"}], 0, 0),
                                    ([{**done, "conclusion": "failure"}], 2, 1)):
            api = GitHub()
            api.runs = runs
            quiet(follow.publish, api)
            if told:
                quiet(follow.publish, api)
            self.assertEqual((len(api.started()), len(api.issues)), (started, told))


if __name__ == "__main__":
    unittest.main()
