import contextlib
import hashlib
import io
import json
import struct
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import library  # noqa: E402

PNG = b"\x89PNG\r\n\x1a\n" + struct.pack(">I4sII", 13, b"IHDR", 128, 128) + b"\x08\x06\0\0\0"


def entry(**changes):
    value = {
        "id": "org.example.a", "name": "A <b>", "summary": "Does one thing.",
        "description": "Does one thing well.", "publisher": "Example",
        "homepage": "https://example.org/", "source": "https://example.org/src",
        "license": "MIT OR Apache-2.0", "categories": ["files"], "version": "1.0.0",
        "released": "2026-01-02",
        "packages": [{"targets": ["linux-x64"], "url": "https://example.org/a.ewz",
                      "size": 5, "sha256": hashlib.sha256(b"hello").hexdigest()}],
    }
    value.update(changes)
    return value


class Library(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        (self.root / "library/apps").mkdir(parents=True)
        (self.root / "library/icons").mkdir()

    def write(self, value, name="org.example.a", icon=PNG):
        text = value if isinstance(value, str) else json.dumps(value)
        (self.root / f"library/apps/{name}.json").write_text(text, encoding="utf-8")
        if icon is not None:
            (self.root / f"library/icons/{name}.png").write_bytes(icon)

    def problems(self):
        try:
            library.load(self.root)
        except library.Invalid as error:
            return "\n".join(error.problems)
        return ""

    def test_the_real_library_is_fine(self):
        self.assertGreaterEqual(len(library.load()), 6)

    def test_a_good_entry(self):
        self.write(entry())
        self.assertEqual(self.problems(), "")

    def test_bad_values(self):
        package = entry()["packages"][0]
        cases = [
            ({"name": "x" * 61}, "longer than 60"),
            ({"summary": "x" * 91}, "longer than 90"),
            ({"name": "a\nb"}, "control or direction"),
            ({"description": "a\u202eb"}, "control or direction"),
            ({"name": " a"}, "space at its start"),
            ({"version": "v1.0.0"}, "semantic version"),
            ({"version": "1.0"}, "semantic version"),
            ({"released": "2026-02-30"}, "date"),
            ({"released": "20260102"}, "date"),
            ({"homepage": "http://example.org/"}, "https"),
            ({"homepage": "https://me:pw@example.org/"}, "https"),
            ({"source": "https://example.org/#x"}, "https"),
            ({"license": "free for all"}, "SPDX"),
            ({"license": "MIT OR"}, "SPDX"),
            ({"categories": []}, "categories"),
            ({"categories": ["tools"]}, "categories"),
            ({"extra": 1}, "unknown field"),
            ({"packages": []}, "1 to 8"),
            ({"packages": [{**package, "targets": ["amiga"]}]}, "unknown target"),
            ({"packages": [package, package]}, "listed twice"),
            ({"packages": [{**package, "url": "https://example.org/a.zip"}]}, ".ewz"),
            ({"packages": [{**package, "size": 0}]}, "size"),
            ({"packages": [{**package, "size": 4 * 1024**3 + 1}]}, "size"),
            ({"packages": [{**package, "size": True}]}, "size"),
            ({"packages": [{**package, "sha256": "A" * 64}]}, "sha256"),
            ({"packages": [{"url": package["url"]}]}, "missing the field"),
        ]
        for changes, expected in cases:
            with self.subTest(changes=changes):
                self.write(entry(**changes))
                self.assertIn(expected, self.problems())

    def test_missing_field_twice_field_and_broken_file(self):
        value = entry()
        del value["license"]
        self.write(value)
        self.assertIn("missing the field 'license'", self.problems())
        self.write('{"id": "a", "id": "b"}')
        self.assertIn("appears twice", self.problems())
        self.write("[" * 50000)
        self.assertIn("cannot be read", self.problems())
        self.write("[]")
        self.assertIn("has to be an object", self.problems())

    def test_ids(self):
        for bad in ("Org.a", "org..a", "-a", "con.app", "org.a_b", "x" * 101):
            self.assertFalse(library.valid_id(bad), bad)
        self.assertTrue(library.valid_id("com.batchrouter.startwiz.setup"))
        self.write(entry(id="org.example.b"))
        self.assertIn("same as the file name", self.problems())

    def test_addresses(self):
        for good in ("https://example.org:8443/x?y=1", "https://xn--gthub-n4a.com/x",
                     "https://[2001:db8::1]:8443/x", "https://192.0.2.1/x"):
            self.assertTrue(library.https(good), good)
        for bad in ("https://g\u0456thub.com/x", "https://github.com%40evil.org/x",
                    "https://github.com;evil.org/x", "https://example.org:/x",
                    "https://example.org:99999/x", "https://-o/x", "https:///x",
                    "https://[::1/x", "https://[github.com]/x", "https://[::1]evil.org/x"):
            self.assertFalse(library.https(bad), bad)

    def test_licenses(self):
        for good in ("MIT", "GPL-2.0+", "(MIT OR Apache-2.0) AND Zlib",
                     "Apache-2.0 WITH LLVM-exception", "LicenseRef-Own"):
            self.assertTrue(library.spdx(good), good)
        for bad in ("", "(MIT", "MIT)", "MIT Apache-2.0", "AND", "MIT, Zlib"):
            self.assertFalse(library.spdx(bad), bad)

    def test_icons(self):
        self.write(entry(), icon=None)
        self.assertIn("is missing", self.problems())
        self.write(entry(), icon=PNG.replace(struct.pack(">I", 128), struct.pack(">I", 64)))
        self.assertIn("128 x 128", self.problems())
        self.write(entry(), icon=PNG + bytes(64 * 1024))
        self.assertIn("64 KiB", self.problems())
        self.write(entry())
        (self.root / "library/icons/other.png").write_bytes(PNG)
        self.assertIn("no app uses", self.problems())

    def test_build_is_repeatable_and_escapes(self):
        self.write(entry())
        self.write(entry(id="org.example.b", name="0 first", released="2026-03-04"),
                   name="org.example.b")
        out = self.root / "out"
        out.mkdir()
        page = "<main>\n<!-- library -->\n<!-- /library -->\n</main>\n"
        (out / "index.html").write_text(page, encoding="utf-8")
        library.build(out, self.root)
        first = {p: p.read_bytes() for p in out.rglob("*") if p.is_file()}
        library.build(out, self.root)
        self.assertEqual(first, {p: p.read_bytes() for p in out.rglob("*") if p.is_file()})
        index = json.loads((out / "library/index.json").read_bytes())
        self.assertEqual((index["format"], index["updated"]), (1, "2026-03-04"))
        self.assertEqual([app["name"] for app in index["apps"]], ["0 first", "A <b>"])
        icon = index["apps"][0]["icon"]
        self.assertEqual(icon["sha256"], hashlib.sha256(PNG).hexdigest())
        self.assertEqual(icon["path"], f"icons/org.example.b.{icon['sha256'][:12]}.png")
        self.assertTrue((out / "library" / icon["path"]).is_file())
        text = (out / "index.html").read_text(encoding="utf-8")
        self.assertIn("A &lt;b&gt;", text)
        self.assertNotIn("A <b>", text)
        self.assertIn("Linux, on x64<", text)

    def test_build_without_a_page_and_with_a_wrong_one(self):
        self.write(entry())
        library.build(self.root / "out", self.root)
        self.assertFalse((self.root / "out/index.html").exists())
        (self.root / "out/index.html").write_text("<main></main>", encoding="utf-8")
        with self.assertRaises(library.Invalid):
            library.build(self.root / "out", self.root)

    def test_downloads_use_the_listed_packages_and_release(self):
        app = entry(id="com.batchrouter.filewiz")
        url = "https://github.com/BatchRouter/FileWiz/releases/download/v1.0.0/FileWiz-Setup.ewz"
        app["packages"][0]["url"] = url
        links = library.downloads(app)
        self.assertIn(f'href="{url}"', links)
        self.assertIn("StartWiz/#product-filewiz", links)
        self.assertIn("FileWiz/releases/tag/v1.0.0", links)
        self.assertNotIn("/latest", links)

    def test_install_options_and_channel_for_mail_and_notes(self):
        for name, section, channel in [
                ("MailWiz", "mail", "Preview"),
                ("NoteWiz", "note", "Version")]:
            with self.subTest(name=name):
                source = f"https://github.com/BatchRouter/{name}"
                app = entry(id="com.batchrouter." + name.lower(), source=source)
                app["packages"][0]["url"] = f"{source}/releases/download/v1.0.0/{name}-Setup.ewz"
                self.assertIn(f'href="{library.STARTWIZ}#product-{section}"', library.downloads(app))
                self.assertIn(f'href="{source}/releases/tag/v1.0.0">{channel} 1.0.0</a>',
                              library.version_link(app))

    def test_downloads_name_separate_targets_and_escape_links(self):
        packages = [
            {"targets": ["windows-x64"], "url": "https://example.org/a.ewz?x=3&y=4"},
            {"targets": ["linux-arm64"], "url": "https://example.org/b.ewz"},
        ]
        links = library.downloads(entry(packages=packages))
        self.assertIn("Windows, on x64", links)
        self.assertIn("Linux, on ARM64", links)
        self.assertIn("?x=3&amp;y=4", links)
        self.assertEqual(links.count("<a "), 2)

    def test_computers_in_words(self):
        for targets, words in (
                (library.TARGETS[:-1], "Windows, macOS and Linux, on x64 and ARM64"),
                (["windows-x64", "windows-arm64"], "Windows, on x64 and ARM64"),
                (["windows-x64", "linux-x64", "linux-arm64"],
                 "Windows, on x64; Linux, on x64 and ARM64"),
                (["any"], "Every computer")):
            self.assertEqual(library.computers({"packages": [{"targets": targets}]}), words)

    def test_build_keeps_a_folder_it_did_not_make(self):
        self.write(entry())
        (self.root / "out/library").mkdir(parents=True)
        with self.assertRaises(library.Invalid):
            library.build(self.root / "out", self.root)

    def test_verify(self):
        self.write(entry())
        info = {"id": "org.example.a", "version": "1.0.0", "targets": ["linux-x64"]}

        def get(url, path, size):
            path.write_bytes(b"hello")
            return 5, hashlib.sha256(b"hello").hexdigest()

        def run(look=info, fetch=get, ids=()):
            with contextlib.redirect_stdout(io.StringIO()):
                library.verify(list(ids), "ewiz", self.root, fetch, lambda *_: look)

        run()
        for key, value in (("id", "org.example.z"), ("version", "2.0.0"), ("targets", ["web"])):
            with self.assertRaisesRegex(library.Invalid, key):
                run(look={**info, key: value})
        with self.assertRaisesRegex(library.Invalid, "differs"):
            run(fetch=lambda url, path, size: (4, "0" * 64))
        with self.assertRaisesRegex(library.Invalid, "no entry"):
            run(ids=["org.example.z"])

    def test_describing_built_packages(self):
        (self.root / "A-Setup.ewz").write_bytes(b"hello")
        info = {"id": "org.example.a", "name": "A", "version": "1.0.0", "targets": ["web"]}
        found = library.describe(self.root, "ewiz", "https://example.org/r/", lambda *_: info)
        package = found[0]["packages"][0]
        self.assertEqual(package["targets"], ["any"])
        self.assertEqual(package["url"], "https://example.org/r/A-Setup.ewz")
        self.assertEqual(package["sha256"], hashlib.sha256(b"hello").hexdigest())
        with self.assertRaises(library.Invalid):
            library.describe(self.root, "ewiz", "http://example.org/", lambda *_: info)

    def test_redirects_stay_on_https(self):
        with self.assertRaisesRegex(OSError, "https"):
            library.OnlyHttps().redirect_request(None, None, 302, "", {}, "http://example.org/")


if __name__ == "__main__":
    unittest.main()
