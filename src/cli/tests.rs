use super::*;
use crate::library::tests::{entry, index};

fn apps() -> Vec<App> {
    let data = index(vec![
        entry("org.example.a", "A", "1.0.0"),
        entry("org.example.b", "B", "2.0.0"),
        entry("org.example.c", "C", "3.0.0"),
    ]);
    let mut apps = library::parse(&data, STANDARD_LIBRARY, false).unwrap().apps;
    apps[1].packages[0].targets = vec!["any".to_owned()];
    apps
}

#[test]
fn picks_in_the_order_entered_and_skips_duplicate_numbers() {
    let apps = apps();
    let selected = pick(&apps, "linux-x64", "3,  1  3\t2").unwrap();
    let ids: Vec<_> = selected.iter().map(|(app, _)| app.name.as_str()).collect();
    assert_eq!(ids, ["C", "A", "B"]);
    for bad in ["0", "4", "1 x", "1.2", "", ",", "1 -2"] {
        assert!(pick(&apps, "linux-x64", bad).is_err());
    }
}

#[test]
fn an_incompatible_number_stops_the_whole_selection() {
    let apps = apps();
    assert!(pick(&apps, "macos-arm64", "2 1").is_err());
    assert!(pick(&apps, "macos-arm64", "2").is_ok());
    assert!(preview(&apps, "macos-arm64", &["A".into()]).is_err());
    assert_eq!(preview(&apps, "macos-arm64", &[]).unwrap().len(), 1);
}

#[test]
fn a_preview_uses_the_same_packages_and_shows_their_source() {
    let apps = apps();
    let names = ["b".to_owned(), "org.example.c".to_owned(), "B".to_owned()];
    let selected = preview(&apps, "linux-x64", &names).unwrap();
    assert_eq!(selected.len(), 2);
    let mut bytes = vec![];
    review(&mut bytes, &selected).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    for value in [
        STANDARD_LIBRARY,
        "B 2.0.0",
        "C 3.0.0",
        "Example",
        "https://example.org/a.ewz",
    ] {
        assert!(text.contains(value), "{text}");
    }
    assert!(preview(&apps, "linux-x64", &["unknown".to_owned()]).is_err());
}

#[test]
fn confirmation_requires_an_explicit_yes() {
    for answer in ["", " ", "y", "no", "q", "yes no", "1 2", "yes\n1"] {
        assert!(!approved(answer));
    }
    assert!(approved("  Yes "));
}

#[test]
fn extra_arguments_cannot_select_or_confirm_installs() {
    for option in ["--terminal", "--plain", "--list", "--yes", "--get-exewiz"] {
        assert!(run(option, vec!["yes".to_owned()]).is_err());
    }
}

#[cfg(unix)]
#[test]
fn origin_is_saved_only_for_verified_downloads() {
    use crate::{jobs::tests::serve, net};
    use std::fs;

    let root = tempfile::tempdir().unwrap();
    let engine = exewiz::tests::fake(root.path());
    let folders = Folders {
        config: root.path().join("config"),
        cache: root.path().join("cache"),
    };
    let body = b"org.example.a 1.0.0\n";
    fs::write(root.path().join("test.ewz"), body).unwrap();
    let apps = apps();
    let app = &apps[0];
    let mut package = app.packages[0].clone();
    package.url = format!("{}/test.ewz", serve(root.path().to_owned()));
    package.size = body.len() as u64;
    assert!(install_one(&folders, &engine, app, &package, true).is_err());
    assert!(settings::origins(&folders.config).is_empty());
    assert!(engine.list().unwrap().is_empty());
    package.sha256 = net::sha256(body);
    install_one(&folders, &engine, app, &package, true).unwrap();
    assert_eq!(engine.list().unwrap()[0].info.id, app.id);
    assert_eq!(
        settings::origins(&folders.config)[&app.id].library,
        STANDARD_LIBRARY
    );
}
