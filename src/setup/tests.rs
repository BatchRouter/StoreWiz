use super::*;
use crate::jobs::tests::serve;
use std::fs;

const SUMS: &str = "\
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  ExeWiz-0.5.1-linux-arm64.tar.gz
BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB *ExeWiz-0.5.1-linux-x64.tar.gz
cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc  ExeWiz-0.5.1-linux-x64.deb
dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd  ExeWiz-0.5.1-macos-arm64.dmg
eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee  ExeWiz-0.5.1-windows-x64.zip
ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff  ExeWiz-0.5.1-windows-x64-setup.exe
";

#[test]
fn each_computer_gets_its_own_file() {
    for (target, file, first) in [
        ("linux-x64", "ExeWiz-0.5.1-linux-x64.tar.gz", "b"),
        ("linux-arm64", "ExeWiz-0.5.1-linux-arm64.tar.gz", "a"),
        ("macos-arm64", "ExeWiz-0.5.1-macos-arm64.dmg", "d"),
        ("windows-x64", "ExeWiz-0.5.1-windows-x64-setup.exe", "f"),
    ] {
        let release = find(SUMS, target).unwrap();
        assert_eq!(release.file, file);
        assert_eq!(release.version, Version::new(0, 5, 1));
        assert_eq!(release.sha256, first.repeat(64));
    }
    assert_eq!(find(SUMS, "macos-x64"), None);
    // Neither a name with a folder nor half a checksum is used.
    let odd =
        "f".repeat(64) + "  ExeWiz-../1.0.0-linux-x64.tar.gz\nab  ExeWiz-1.0.0-linux-x64.tar.gz";
    assert_eq!(find(&odd, "linux-x64"), None);
}

#[test]
fn a_damaged_download_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let web = folder.path().join("web");
    fs::create_dir_all(web.join("latest/download")).unwrap();
    fs::create_dir_all(web.join("download/v0.5.1")).unwrap();
    fs::write(web.join("latest/download/SHA256SUMS"), SUMS).unwrap();
    fs::write(
        web.join("download/v0.5.1/ExeWiz-0.5.1-linux-x64.tar.gz"),
        "not what the list says",
    )
    .unwrap();
    let base = serve(web);
    let release = newest(&base, "linux-x64", true, &AtomicBool::new(false)).unwrap();
    let control = Control::default();
    let file = folder.path().join("kit");
    let problem = fetch(&base, &release, &file, true, &control).unwrap_err();
    assert!(matches!(problem, Failure::Message(text) if text.contains("in one piece")));
}

#[test]
fn cancel_works_while_the_list_is_read() {
    // This server answers and then says nothing.
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    let control = Control::default();
    let folder = tempfile::tempdir().unwrap();
    let started = std::time::Instant::now();
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            let connection = server.accept().unwrap();
            control.cancel.store(true, Ordering::Relaxed);
            std::thread::sleep(std::time::Duration::from_secs(3));
            drop(connection);
        });
        let result = run(&base, folder.path(), true, &control, None);
        (result, started.elapsed())
    });
    assert_eq!(result.0, Err(Failure::Cancelled));
    assert!(result.1 < std::time::Duration::from_secs(2));
}

#[test]
fn the_old_folder_comes_back_when_the_new_one_cannot_go_in() {
    let folder = tempfile::tempdir().unwrap();
    let (new, place) = (folder.path().join(".new"), folder.path().join("place"));
    fs::create_dir(&place).unwrap();
    fs::write(place.join("old"), "").unwrap();
    assert!(swap(&new, &place).is_err());
    assert!(place.join("old").exists());
    fs::create_dir(&new).unwrap();
    fs::write(new.join("new"), "").unwrap();
    swap(&new, &place).unwrap();
    assert!(place.join("new").exists() && !place.join("old").exists());
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}

#[cfg(target_os = "linux")]
mod linux {
    use super::super::os;
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// A kit like the ones in ExeWiz's releases, made of shell scripts. Newer ones hold little
    /// more than the two programs.
    fn kit(folder: &Path, version: &str) -> PathBuf {
        let inside = folder.join("inside");
        fs::create_dir_all(&inside).unwrap();
        for name in ["ewiz", "ExeWiz"] {
            let file = inside.join(name);
            fs::write(&file, format!("#!/bin/sh\necho {name} {version}\n")).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let file = folder.join("kit.tar.gz");
        let mut tar = Command::new("tar");
        tar.arg("-czf").arg(&file).arg("-C").arg(&inside);
        assert!(tar.args(["ewiz", "ExeWiz"]).status().unwrap().success());
        file
    }

    fn says(program: PathBuf) -> String {
        let out = Command::new(program).output().unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    #[test]
    fn install_and_update() {
        let folder = tempfile::tempdir().unwrap();
        // A space and signs that need care in a menu entry.
        let home = folder.path().join("my ho$me %f");
        let data = home.join(".local/share");
        for version in ["0.5.0", "0.5.1"] {
            let kit = kit(folder.path(), version);
            os::program(&kit, &home).unwrap();
            os::desktop(&data, &os::folder(&home)).unwrap();
            assert_eq!(
                says(home.join(".local/bin/ewiz")),
                format!("ewiz {version}")
            );
            let launcher = data.join("ExeWiz/launcher/ExeWiz");
            assert_eq!(says(launcher), format!("ExeWiz {version}"));
        }
        // ExeWiz keeps the installed apps in this folder.
        let mode = fs::metadata(data.join("ExeWiz"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
        let left = fs::read_dir(home.join(".local/lib")).unwrap().count();
        assert_eq!(left, 1);
        let applications = data.join("applications");
        let handler = applications.join("com.batchrouter.ExeWiz.desktop");
        let entry = fs::read_to_string(&handler).unwrap();
        assert!(
            entry.contains(r"/my ho\\$me %%f/.local/share/ExeWiz/launcher/ExeWiz"),
            "{entry}"
        );
        if let Ok(check) = Command::new("desktop-file-validate")
            .arg(handler)
            .arg(applications.join("com.batchrouter.ExeWiz.Launcher.desktop"))
            .output()
        {
            assert!(
                check.status.success(),
                "{}",
                String::from_utf8_lossy(&check.stdout)
            );
        }
    }

    #[test]
    fn a_kit_that_does_not_start_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().join("home");
        os::program(&kit(folder.path(), "1.0.0"), &home).unwrap();
        let broken = kit(folder.path(), "2.0.0; exit 1");
        assert!(os::program(&broken, &home).is_err());
        assert_eq!(says(home.join(".local/bin/ewiz")), "ewiz 1.0.0");
    }

    #[test]
    fn commands_that_are_not_ours_stay() {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().join("home");
        let bin = home.join(".local/bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("ewiz"), "mine").unwrap();
        // A link to a program that is gone is replaced.
        symlink("/nowhere/ExeWiz", bin.join("exewiz")).unwrap();
        os::program(&kit(folder.path(), "1.0.0"), &home).unwrap();
        assert_eq!(fs::read_to_string(bin.join("ewiz")).unwrap(), "mine");
        assert_eq!(says(bin.join("exewiz")), "ExeWiz 1.0.0");
    }
}
