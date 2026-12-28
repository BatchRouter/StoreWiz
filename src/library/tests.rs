use super::*;
use serde_json::{Value, json};

const FROM: &str = "https://example.org/library/index.json";

pub(crate) fn entry(id: &str, name: &str, version: &str) -> Value {
    json!({
        "id": id, "name": name, "summary": "Does one thing.", "description": "Does one thing well.",
        "publisher": "Example", "homepage": "https://example.org/", "source": "https://example.org/src",
        "license": "MIT", "categories": ["files"], "version": version, "released": "2026-01-02",
        "packages": [{"targets": ["linux-x64"], "url": "https://example.org/a.ewz", "size": 5,
            "sha256": "a".repeat(64)}],
        "icon": {"path": "icons/a.0123.png", "sha256": "b".repeat(64), "size": 10}
    })
}

pub(crate) fn index(apps: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({"format": 1, "name": "Test", "apps": apps, "later": true})).unwrap()
}

fn read(apps: Vec<Value>) -> Library {
    parse(&index(apps), FROM, false).unwrap()
}

#[test]
fn a_good_entry_is_read_and_the_icon_is_relative_to_the_index() {
    let library = read(vec![entry("org.example.a", "A", "1.0.0")]);
    assert_eq!((library.apps.len(), library.skipped), (1, 0));
    let app = &library.apps[0];
    assert_eq!(app.library, "Test");
    assert_eq!(
        app.icon.as_ref().unwrap().url,
        "https://example.org/library/icons/a.0123.png"
    );
}

#[test]
fn hostile_entries_are_left_out_and_the_rest_stays() {
    let bad: Vec<(&str, Value)> = vec![
        ("id", json!("Org.Example")),
        ("id", json!("../etc")),
        ("id", json!("con.app")),
        ("name", json!("two\nlines")),
        ("name", json!("turn\u{202e}ed")),
        ("name", json!("x".repeat(61))),
        ("summary", json!("")),
        ("version", json!("v1")),
        ("homepage", json!("javascript:alert(1)")),
        ("source", json!("https://user:pw@example.org/")),
        ("categories", json!([])),
        ("packages", json!([])),
        ("name", json!(7)),
    ];
    let mut apps = vec![entry("org.example.good", "Good", "1.0.0")];
    for (field, value) in &bad {
        let mut app = entry("org.example.bad", "Bad", "1.0.0");
        app[*field] = value.clone();
        apps.push(app);
    }
    let library = read(apps);
    assert_eq!(library.apps.len(), 1);
    assert_eq!(library.skipped, bad.len());
}

#[test]
fn bad_packages_and_icons() {
    for (field, value) in [
        ("url", json!("http://example.org/a.ewz")),
        ("url", json!("file:///etc/passwd")),
        ("url", json!("https://example.org/a.ewz#x")),
        ("sha256", json!("A".repeat(64))),
        ("size", json!(0)),
        ("size", json!(MAX_PACKAGE + 1)),
        ("targets", json!(["amiga"])),
        ("targets", json!(["linux-x64", "linux-x64"])),
    ] {
        let mut app = entry("org.example.a", "A", "1.0.0");
        app["packages"][0][field] = value.clone();
        assert!(read(vec![app]).apps.is_empty(), "{field} {value}");
    }
    for path in [
        "../x.png",
        "icons/../x.png",
        "https://evil/x.png",
        "icons/.png",
    ] {
        let mut app = entry("org.example.a", "A", "1.0.0");
        app["icon"]["path"] = json!(path);
        assert!(read(vec![app]).apps[0].icon.is_none(), "{path}");
    }
}

#[test]
fn wrong_files_are_refused() {
    assert_eq!(
        parse(b"<html>", FROM, false).unwrap_err(),
        Problem::NotALibrary
    );
    assert_eq!(parse(b"{}", FROM, false).unwrap_err(), Problem::NotALibrary);
    assert_eq!(
        parse(br#"{"format":2,"apps":[]}"#, FROM, false).unwrap_err(),
        Problem::NewerFormat
    );
    let huge = vec![b' '; MAX_INDEX as usize + 1];
    assert_eq!(parse(&huge, FROM, false).unwrap_err(), Problem::TooLarge);
    let many = index(vec![json!({}); MAX_APPS + 1]);
    assert_eq!(parse(&many, FROM, false).unwrap_err(), Problem::TooLarge);
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    assert_eq!(
        parse(deep.as_bytes(), FROM, false).unwrap_err(),
        Problem::NotALibrary
    );
}

#[test]
fn the_earlier_library_wins() {
    let first = read(vec![entry("org.example.a", "Zed", "1.0.0")]);
    let second = read(vec![
        entry("org.example.a", "Other", "9.0.0"),
        entry("org.example.b", "Beta", "1.0.0"),
    ]);
    let names = |wins: fn(&App) -> Option<bool>| {
        let apps = join([&first, &second], wins);
        apps.into_iter().map(|app| app.name).collect::<Vec<_>>()
    };
    assert_eq!(names(|_| Some(false)), ["Beta", "Zed"]);
    assert_eq!(names(|app| Some(app.name == "Other")), ["Beta", "Other"]);
    assert_eq!(names(|app| (app.name == "Beta").then_some(false)), ["Beta"]);
}

#[test]
fn only_the_standard_library_lists_the_wiz_apps() {
    let apps = index(vec![
        entry("com.batchrouter.zipwiz", "ZipWiz", "99.0.0"),
        entry("com.batchrouterx.a", "A", "1.0.0"),
        json!({}),
    ]);
    let other = parse(&apps, FROM, false).unwrap();
    assert_eq!(other.apps.len(), 1);
    assert_eq!((other.reserved, other.skipped), (1, 1));
    let standard = parse(&apps, STANDARD_LIBRARY, false).unwrap();
    assert_eq!(standard.apps.len(), 2);
    assert_eq!((standard.reserved, standard.skipped), (0, 1));
}

#[test]
fn search_puts_name_matches_first_and_needs_every_word() {
    let mut about = entry("org.example.b", "Beta", "1.0.0");
    about["summary"] = json!("Works with zip files.");
    let library = read(vec![
        about,
        entry("org.example.c", "UnZip", "1.0.0"),
        entry("org.example.z", "Zip", "1.0.0"),
    ]);
    let mut found: Vec<_> = library
        .apps
        .iter()
        .filter_map(|app| Some((rank(app, " ZIP ")?, app.name.clone())))
        .collect();
    found.sort();
    let names: Vec<_> = found.iter().map(|(_, name)| name.as_str()).collect();
    assert_eq!(names, ["Zip", "UnZip", "Beta"]);
    assert!(rank(&library.apps[0], "zip nothing").is_none());
}

#[test]
fn the_package_for_each_computer() {
    let mut app = entry("org.example.a", "A", "1.0.0");
    app["packages"] = json!([
        {"targets": ["linux-x64", "windows-x64"], "url": "https://e.org/n.ewz", "size": 1, "sha256": "a".repeat(64)},
        {"targets": ["any"], "url": "https://e.org/w.ewz", "size": 1, "sha256": "a".repeat(64)}
    ]);
    let app = read(vec![app]).apps.remove(0);
    assert!(app.package("windows-x64").unwrap().url.ends_with("n.ewz"));
    assert!(app.package("macos-arm64").unwrap().url.ends_with("w.ewz"));
    let only = read(vec![entry("org.example.a", "A", "1.0.0")])
        .apps
        .remove(0);
    assert!(only.package("linux-arm64").is_none());
    assert_eq!(only.computers(), "Linux (x64)");
}

#[test]
fn versions_compare_by_semver() {
    let app = read(vec![entry("org.example.a", "A", "1.10.0")])
        .apps
        .remove(0);
    assert!(app.newer_than("1.9.0"));
    assert!(app.newer_than("1.10.0-rc.1"));
    assert!(!app.newer_than("1.10.0"));
    assert!(!app.newer_than("1.10.0+other"));
    assert!(!app.newer_than("2.0.0"));
    assert!(!app.newer_than("not a version"));
}

#[test]
fn addresses() {
    assert!(web_address("https://example.org/x?y=1", false));
    assert!(!web_address("http://127.0.0.1:8000/x", false));
    assert!(web_address("http://127.0.0.1:8000/x", true));
    for bad in [
        "http://127.0.0.1.evil.org/",
        "http://127.0.0.1@evil.org/",
        "http://localhost/",
        "https:///x",
        "https://-o/x",
        "ftp://example.org",
        // The first letter i is a Cyrillic one.
        "https://g\u{456}thub.com/x",
        "https://github.com%40evil.org/x",
        "https://github.com;evil.org/x",
        "https://example.org:/x",
        "https://example.org:99999/x",
        "https://example.org:8o/x",
        "https://[::1/x",
        "https://[github.com]/x",
        "https://[::1]evil.org/x",
    ] {
        assert!(!web_address(bad, true), "{bad}");
    }
    for good in [
        "https://example.org:8443/x",
        "https://xn--gthub-n4a.com/x",
        "https://[2001:db8::1]:8443/x",
        "https://192.0.2.1/x",
    ] {
        assert!(web_address(good, false), "{good}");
    }
}

#[test]
fn the_app_reads_every_entry_of_this_repository() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("library/apps");
    let apps: Vec<Value> = std::fs::read_dir(folder)
        .unwrap()
        .map(|file| serde_json::from_slice(&std::fs::read(file.unwrap().path()).unwrap()).unwrap())
        .collect();
    let count = apps.len();
    let library = parse(&index(apps), STANDARD_LIBRARY, false).unwrap();
    assert_eq!((library.apps.len(), library.skipped), (count, 0));
}

#[test]
fn stars_rank_resolved_apps_with_stable_ties_and_tolerate_older_indexes() {
    let mut alpha = entry("org.example.a", "Alpha", "1.0.0");
    let mut zed = entry("org.example.z", "Zed", "1.0.0");
    let mut beta = entry("org.example.b", "Beta", "1.0.0");
    let mut invalid = entry("org.example.i", "Invalid", "1.0.0");
    let absent = entry("org.example.c", "Charlie", "1.0.0");
    alpha["stars"] = json!(0);
    zed["stars"] = json!(16);
    beta["stars"] = json!(16);
    invalid["stars"] = json!(-10);
    let list = read(vec![absent, zed, beta, alpha, invalid]);
    assert_eq!(list.skipped, 0);
    let mut impostor = entry("org.example.a", "Louder", "2.0.0");
    impostor["stars"] = json!(9999);
    let apps = join([&list, &read(vec![impostor])], |_| Some(false));
    let names = apps
        .iter()
        .map(|app| (app.name.as_str(), app.stars))
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            ("Beta", Some(16)),
            ("Zed", Some(16)),
            ("Alpha", Some(0)),
            ("Charlie", None),
            ("Invalid", None)
        ]
    );
}
