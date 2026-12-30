use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;

/// An `ewiz` made of a shell script. It keeps what is installed as files in
/// `state`, and reads the id and version from the package's first line.
pub(crate) fn fake(folder: &Path) -> Ewiz {
    let program = folder.join("ewiz");
    let state = folder.join("state");
    fs::create_dir_all(&state).unwrap();
    let script = r#"#!/bin/sh
state="${0%/*}/state"
echo "$*" >>"$state/../calls"
describe() {
  read -r id version signer <"$1" || exit 1
  [ -n "$signer" ] && signer="\"$signer\"" || signer=null
  printf '{"id":"%s","name":"%s","version":"%s","signer":%s,"digest":"%064d","extra":1}' "$id" "$id" "$version" "$signer" 0
}
case $1 in install|remove)
  if [ -f "$state/../busy" ]; then
    echo 'Error: Another ExeWiz operation is in progress. Try again shortly.' >&2; exit 1
  fi ;;
esac
case $1 in
list)
  if [ "$2" = "--inventory" ]; then
    case "$INVENTORY_TEST" in
      legacy|partial) echo "error: unexpected argument '--inventory' found" >&2; exit 2 ;;
      error) echo "Error: Read failed" >&2; exit 2 ;;
      broken) echo '[{}]'; exit 0 ;;
    esac
  elif [ "$INVENTORY_TEST" = partial ]; then
    echo "Move this damaged file out of the library, then install a new copy." >&2
    echo '[]'; exit 0
  fi
  printf '['; comma=
  for f in "$state"/*.ewiz; do
    [ -f "$f" ] || continue
    printf '%s{"info":' "$comma"
    describe "$f"
    printf ',"path":"%s","installed":true}' "$f"
    comma=,
  done
  echo ']' ;;
inspect) describe "$2" ;;
install)
  case $2 in *.ewz|*.ewiz) ;; *) echo 'Error: Choose an .ewz or .ewiz file' >&2; exit 1 ;; esac
  read -r id version signer <"$2"
  if [ -f "$state/../full" ] && ! [ -f "$state/$id.ewiz" ]; then
    echo 'Error: The disk is full' >&2; exit 1
  fi
  if [ -f "$state/$id.ewiz" ]; then
    echo 'Error: This package cannot replace the installed copy. Remove it first.' >&2; exit 1
  fi
  case $version in *broken*) echo 'Error: It broke' >&2; exit 1 ;; esac
  cp "$2" "$state/$id.ewiz" ;;
remove)
  rm "$state/$2.ewiz"
  if [ -f "$state/../busy-next" ]; then mv "$state/../busy-next" "$state/../busy"; fi ;;
run) echo started ;;
esac
"#;
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    Ewiz {
        program,
        env: Vec::new(),
    }
}

#[test]
fn inventory_only_retries_an_unknown_option() {
    for (mode, fallback, success) in [
        ("supported", false, true),
        ("legacy", true, true),
        ("partial", true, false),
        ("error", false, false),
        ("broken", false, false),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let mut ewiz = fake(folder.path());
        ewiz.env.push(("INVENTORY_TEST".into(), mode.into()));
        fs::write(folder.path().join("state/a.ewiz"), "org.example.a 1.0.0\n").unwrap();
        let result = ewiz.inventory();
        assert_eq!(result.is_ok(), success, "{mode}: {result:?}");
        if let Ok(apps) = result {
            assert_eq!(apps[0].info.id, "org.example.a");
        }
        let calls = fs::read_to_string(folder.path().join("calls")).unwrap();
        let expected = if fallback {
            "list --inventory\nlist\n"
        } else {
            "list --inventory\n"
        };
        assert_eq!(calls, expected, "{mode}");
    }
}

#[test]
fn inspect_install_list_open_and_remove() {
    let folder = tempfile::tempdir().unwrap();
    let ewiz = fake(folder.path());
    let package = folder.path().join("a.ewz");
    fs::write(&package, "org.example.a 1.0.0\n").unwrap();
    assert!(ewiz.list().unwrap().is_empty());
    let info = ewiz.inspect(&package).unwrap();
    assert_eq!(
        (info.id.as_str(), info.version.as_str()),
        ("org.example.a", "1.0.0")
    );
    ewiz.install(&package).unwrap();
    let list = ewiz.list().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].info.signer, None);
    ewiz.open(&list[0].path).unwrap();
    let again = ewiz.install(&package).unwrap_err();
    assert!(refused_replacement(&again), "{again}");
    ewiz.remove("org.example.a").unwrap();
    assert!(ewiz.list().unwrap().is_empty());
    let calls = fs::read_to_string(folder.path().join("calls")).unwrap();
    assert!(calls.contains(&format!("install {} --yes", package.display())));
    assert!(calls.contains("remove org.example.a --yes"));
}

#[test]
fn found_on_the_path_first_then_in_the_home_folder() {
    let home = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let local = home.path().join(".local/bin");
    fs::create_dir_all(&local).unwrap();
    fs::write(local.join("ewiz"), "").unwrap();
    let path = Some(elsewhere.path().as_os_str().to_owned());
    let found = find_in(path.clone(), Some(home.path()), None).unwrap();
    assert_eq!(found.program, local.join("ewiz"));
    fs::write(elsewhere.path().join("ewiz"), "").unwrap();
    let found = find_in(path, Some(home.path()), None).unwrap();
    assert_eq!(found.program, elsewhere.path().join("ewiz"));
    // A relative folder on the path is never used.
    let relative = find_in(Some(".".into()), None, None);
    assert!(relative.is_none_or(|found| found.program.is_absolute()));
}

#[test]
fn errors_are_one_clean_sentence() {
    assert_eq!(
        explain(b"Error: Not enough space\n\nCaused by:\n  x"),
        "Not enough space."
    );
    assert_eq!(explain("Error: a\u{202e}\u{1b}b.".as_bytes()), "ab.");
    assert_eq!(explain(b""), "ExeWiz stopped without saying why.");
}

/// Runs only when `STOREWIZ_REAL_EWIZ` names an `ewiz` program. Everything it
/// installs goes into a temporary folder.
#[test]
fn the_real_ewiz_answers_as_expected() {
    let Some(program) = std::env::var_os("STOREWIZ_REAL_EWIZ") else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let ewiz = Ewiz {
        program: program.into(),
        env: [
            "HOME",
            "XDG_DATA_HOME",
            "XDG_CONFIG_HOME",
            "XDG_CACHE_HOME",
            "EXEWIZ_HOME",
        ]
        .map(|key| (key.to_owned(), folder.path().join(key).into()))
        .to_vec(),
    };
    fs::create_dir_all(folder.path().join("web")).unwrap();
    fs::write(
        folder.path().join("web/index.html"),
        "<!doctype html><p>x</p>",
    )
    .unwrap();
    let pack = |version: &str| {
        let out = folder.path().join(format!("p-{version}.ewz"));
        let web = folder.path().join("web");
        ewiz.ok(&[
            "quick".as_ref(),
            web.as_ref(),
            "--name".as_ref(),
            "Probe".as_ref(),
            "--id".as_ref(),
            "org.example.probe".as_ref(),
            "--version".as_ref(),
            version.as_ref(),
            "-o".as_ref(),
            out.as_ref(),
        ])
        .unwrap();
        out
    };
    let (old, new) = (pack("1.0.0"), pack("1.1.0"));
    assert!(ewiz.list().unwrap().is_empty());
    assert_eq!(ewiz.inspect(&new).unwrap().version, "1.1.0");
    ewiz.install(&old).unwrap();
    assert_eq!(ewiz.list().unwrap()[0].info.version, "1.0.0");
    assert_eq!(
        ewiz.inventory().unwrap()[0].info,
        ewiz.list().unwrap()[0].info
    );
    let refused = ewiz.install(&new).unwrap_err();
    assert!(refused_replacement(&refused), "{refused}");
    ewiz.remove("org.example.probe").unwrap();
    ewiz.install(&new).unwrap();
    assert_eq!(ewiz.list().unwrap()[0].info.version, "1.1.0");
    ewiz.remove("org.example.probe").unwrap();
    assert!(ewiz.list().unwrap().is_empty());
}
