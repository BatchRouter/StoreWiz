use super::*;
use crate::exewiz::tests::fake;
use std::io::{Read, Write};
use std::net::TcpListener;

/// Serves the files of `folder`.
pub(crate) fn serve(folder: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 2048];
            let read = stream.read(&mut request).unwrap_or(0);
            let text = String::from_utf8_lossy(&request[..read]);
            let name = text
                .split(' ')
                .nth(1)
                .unwrap_or("/")
                .trim_start_matches('/');
            let reply = match std::fs::read(folder.join(name)) {
                Ok(body) => {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    [head.into_bytes(), body].concat()
                }
                Err(_) => {
                    b"HTTP/1.1 404 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                }
            };
            let _ = stream.write_all(&reply);
        }
    });
    base
}

struct Setup {
    folder: tempfile::TempDir,
    base: String,
    ewiz: Ewiz,
}

impl Setup {
    fn kept(&self, cache: &Path) -> Vec<Kept> {
        kept_versions(&self.ewiz, cache, &self.ewiz.list().unwrap())
    }

    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let web = folder.path().join("web");
        std::fs::create_dir_all(&web).unwrap();
        Self {
            base: serve(web),
            ewiz: fake(folder.path()),
            folder,
        }
    }

    fn package(&self, name: &str, content: &str) -> Package {
        std::fs::write(self.folder.path().join("web").join(name), content).unwrap();
        Package {
            targets: vec!["any".into()],
            url: format!("{}/{name}", self.base),
            size: content.len() as u64,
            sha256: net::sha256(content.as_bytes()),
        }
    }

    fn run(
        &self,
        package: Package,
        version: &str,
        replace: Option<Installed>,
    ) -> Result<(), Failure> {
        self.run_with(Arc::default(), package, version, replace)
    }

    fn run_with(
        &self,
        control: Arc<Control>,
        package: Package,
        version: &str,
        replace: Option<Installed>,
    ) -> Result<(), Failure> {
        let task = Task {
            id: "org.example.a".into(),
            action: Action::Install {
                package,
                version: version.parse().unwrap(),
                from: String::new(),
                replace,
            },
            control,
        };
        let cache = self.folder.path().join("cache");
        let result = perform(&task, Some(&self.ewiz), &cache, true);
        // Nothing downloaded is left behind, apart from a kept old version.
        let left = self.downloads();
        assert!(
            left.iter().all(|path| path.extension().unwrap() == "ewiz"),
            "left behind: {left:?}"
        );
        result
    }

    fn downloads(&self) -> Vec<PathBuf> {
        std::fs::read_dir(self.folder.path().join("cache/downloads"))
            .unwrap()
            .map(|file| file.unwrap().path())
            .collect()
    }

    fn version(&self) -> Option<String> {
        self.ewiz
            .list()
            .unwrap()
            .first()
            .map(|a| a.info.version.clone())
    }
}

fn said(result: Result<(), Failure>) -> String {
    match result {
        Err(Failure::Message(message)) => message,
        other => panic!("{other:?}"),
    }
}

#[test]
fn installs_after_checking() {
    let setup = Setup::new();
    let package = setup.package("a.ewz", "org.example.a 1.0.0\n");
    setup.run(package, "1.0.0", None).unwrap();
    assert_eq!(setup.version().as_deref(), Some("1.0.0"));
}

#[test]
fn a_wrong_download_is_never_installed() {
    let setup = Setup::new();
    let mut package = setup.package("a.ewz", "org.example.a 1.0.0\n");
    package.sha256 = "0".repeat(64);
    assert!(said(setup.run(package, "1.0.0", None)).contains("does not match"));
    let mut short = setup.package("a.ewz", "org.example.a 1.0.0\n");
    short.size += 1;
    assert!(said(setup.run(short, "1.0.0", None)).contains("does not match"));
    let other = setup.package("b.ewz", "org.example.other 1.0.0\n");
    assert!(said(setup.run(other, "1.0.0", None)).contains("not the app"));
    let older = setup.package("c.ewz", "org.example.a 0.9.0\n");
    assert!(said(setup.run(older, "1.0.0", None)).contains("not the app"));
    assert_eq!(setup.version(), None);
}

#[test]
fn an_unsigned_copy_is_replaced_and_put_back_when_that_fails() {
    let setup = Setup::new();
    let first = setup.package("a.ewz", "org.example.a 1.0.0\n");
    setup.run(first, "1.0.0", None).unwrap();
    let old = setup.ewiz.list().unwrap().remove(0);
    let broken = setup.package("b.ewz", "org.example.a 2.0.0-broken\n");
    let message = said(setup.run(broken, "2.0.0-broken", Some(old.clone())));
    assert_eq!(message, "It broke. The old version was put back.");
    assert_eq!(setup.version().as_deref(), Some("1.0.0"));
    let next = setup.package("c.ewz", "org.example.a 1.1.0\n");
    // Without the person's agreement nothing is removed.
    assert!(said(setup.run(next.clone(), "1.1.0", None)).contains("cannot replace"));
    let mut signed = old.clone();
    signed.info.signer = Some("abc".into());
    assert!(said(setup.run(next.clone(), "1.1.0", Some(signed))).contains("cannot replace"));
    assert_eq!(setup.version().as_deref(), Some("1.0.0"));
    setup.run(next, "1.1.0", Some(old)).unwrap();
    assert_eq!(setup.version().as_deref(), Some("1.1.0"));
}

#[test]
fn a_stale_inventory_cannot_remove_a_different_copy() {
    let setup = Setup::new();
    let first = setup.package("a.ewz", "org.example.a 1.0.0\n");
    setup.run(first, "1.0.0", None).unwrap();
    let old = setup.ewiz.inventory().unwrap().remove(0);
    let next = setup.package("b.ewz", "org.example.a 1.1.0\n");
    let mut stale = old.clone();
    stale.info.digest = "a".repeat(64);
    assert!(said(setup.run(next.clone(), "1.1.0", Some(stale))).contains("copy changed"));

    // The real copy was replaced by a signed build after the window opened.
    let signed = format!("org.example.a 1.0.0 {}\n", "a".repeat(64));
    std::fs::write(&old.path, &signed).unwrap();
    assert!(said(setup.run(next, "1.1.0", Some(old.clone()))).contains("copy changed"));
    assert_eq!(std::fs::read_to_string(&old.path).unwrap(), signed);
    let calls = std::fs::read_to_string(setup.folder.path().join("calls")).unwrap();
    assert!(!calls.lines().any(|line| line.starts_with("remove ")));
    assert!(setup.downloads().is_empty());
}

#[test]
fn inventory_cannot_discard_the_only_recovery_copy() {
    let setup = Setup::new();
    let cache = setup.folder.path().join("cache");
    let first = setup.package("a.ewz", "org.example.a 1.1.0\n");
    setup.run(first, "1.1.0", None).unwrap();
    let snapshot = setup.ewiz.inventory().unwrap();
    let backup = cache.join("downloads/previous-0-1.ewiz");
    std::fs::write(&backup, "org.example.a 1.0.0\n").unwrap();
    std::fs::remove_file(&snapshot[0].path).unwrap();
    kept_versions(&setup.ewiz, &cache, &snapshot);
    assert!(backup.exists());
    std::fs::write(&snapshot[0].path, "org.example.a 1.0.0\n").unwrap();
    kept_versions(&setup.ewiz, &cache, &snapshot);
    assert!(backup.exists());
}

#[test]
fn an_earlier_recovery_copy_is_never_overwritten() {
    let setup = Setup::new();
    let first = setup.package("a.ewz", "org.example.a 1.0.0\n");
    setup.run(first, "1.0.0", None).unwrap();
    let old = setup.ewiz.inventory().unwrap().remove(0);
    let name = format!(
        "previous-{}-{}.ewiz",
        net::sha256(old.info.id.as_bytes()),
        std::process::id()
    );
    let backup = setup.folder.path().join("cache/downloads").join(name);
    std::fs::write(&backup, "earlier backup").unwrap();
    let next = setup.package("b.ewz", "org.example.a 1.1.0\n");
    assert!(said(setup.run(next, "1.1.0", Some(old))).contains("Could not keep"));
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), "earlier backup");
    assert_eq!(setup.version().as_deref(), Some("1.0.0"));
}

#[test]
fn the_old_version_is_kept_when_it_cannot_be_put_back() {
    let setup = Setup::new();
    let first = setup.package("a.ewz", "org.example.a 1.0.0\n");
    setup.run(first.clone(), "1.0.0", None).unwrap();
    let old = setup.ewiz.list().unwrap().remove(0);
    let cache = setup.folder.path().join("cache");
    let full = setup.folder.path().join("full");
    std::fs::write(&full, "").unwrap();
    let next = setup.package("c.ewz", "org.example.a 1.1.0\n");
    let message = said(setup.run(next.clone(), "1.1.0", Some(old)));
    let kept = setup.downloads().remove(0);
    assert!(message.contains(kept.to_str().unwrap()), "{message}");
    assert_eq!(
        std::fs::read_to_string(&kept).unwrap(),
        "org.example.a 1.0.0\n"
    );
    // While the app is gone or still at that version, the file stays.
    let offered = setup.kept(&cache);
    assert_eq!((offered.len(), &offered[0].path), (1, &kept));
    assert!(kept.exists());
    std::fs::remove_file(full).unwrap();
    setup.run(first, "1.0.0", None).unwrap();
    assert!(setup.kept(&cache).is_empty());
    assert!(kept.exists());
    setup.ewiz.remove("org.example.a").unwrap();
    setup.run(next, "1.1.0", None).unwrap();
    assert!(setup.kept(&cache).is_empty());
    assert!(!kept.exists());
}

#[test]
fn another_window_keeps_its_download() {
    let setup = Setup::new();
    let package = setup.package("a.ewz", "org.example.a 1.0.0\n");
    let cache = setup.folder.path().join("cache");
    std::fs::create_dir_all(cache.join("downloads")).unwrap();
    let other = cache.join(format!("downloads/{}.part", package.sha256));
    std::fs::write(&other, "half").unwrap();
    let task = Task {
        id: "org.example.a".into(),
        action: Action::Install {
            package,
            version: "1.0.0".parse().unwrap(),
            from: String::new(),
            replace: None,
        },
        control: Arc::default(),
    };
    perform(&task, Some(&setup.ewiz), &cache, true).unwrap();
    assert_eq!(std::fs::read_to_string(other).unwrap(), "half");
}

#[test]
fn removing_and_cancelling() {
    let setup = Setup::new();
    let package = setup.package("a.ewz", "org.example.a 1.0.0\n");
    setup.run(package.clone(), "1.0.0", None).unwrap();
    let remove = Task {
        id: "org.example.a".into(),
        action: Action::Remove,
        control: Arc::default(),
    };
    perform(&remove, Some(&setup.ewiz), setup.folder.path(), true).unwrap();
    assert_eq!(setup.version(), None);
    remove.control.cancel.store(true, Ordering::Relaxed);
    assert_eq!(
        perform(&remove, Some(&setup.ewiz), setup.folder.path(), true),
        Err(Failure::Cancelled)
    );
}

#[test]
fn the_saved_library_is_used_without_a_connection() {
    let setup = Setup::new();
    let cache = setup.folder.path().join("cache");
    let url = format!("{}/index.json", setup.base);
    let index = setup.folder.path().join("web/index.json");
    let nothing = read_library(&cache, &url, true);
    assert!(nothing.library.is_none() && nothing.note.is_some());
    std::fs::write(&index, br#"{"format":1,"name":"T","apps":[]}"#).unwrap();
    assert!(read_library(&cache, &url, true).note.is_none());
    std::fs::write(&index, br#"{"format":2}"#).unwrap();
    let newer = read_library(&cache, &url, true);
    assert_eq!(newer.library.unwrap().name, "T");
    assert_eq!(
        newer.note.unwrap(),
        "This library needs a newer StoreWiz. Showing the list saved less than an hour ago."
    );
    std::fs::remove_file(&index).unwrap();
    let saved = read_library(&cache, &url, true);
    assert!(saved.library.is_some() && !saved.old());
    let file = std::fs::read_dir(cache.join("libraries")).unwrap().next();
    let file = std::fs::File::options()
        .write(true)
        .open(file.unwrap().unwrap().path())
        .unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(8 * 86_400))
        .unwrap();
    let saved = read_library(&cache, &url, true);
    assert!(saved.library.is_some() && saved.old());
    assert!(
        saved.note.unwrap().ends_with(
            "Showing the list saved 8 days ago. It is too old to install or update from."
        )
    );
}

#[test]
fn ages_and_icons() {
    assert_eq!(age(5), "less than an hour ago");
    assert_eq!(age(3600), "1 hour ago");
    assert_eq!(age(200_000), "2 days ago");
    assert!(decode(b"not a picture").is_none());
    let picture = decode(include_bytes!(
        "../../library/icons/com.batchrouter.zipwiz.png"
    ))
    .unwrap();
    assert_eq!(picture.size, [128, 128]);
    assert_eq!(picture.rgba.len(), 128 * 128 * 4);
    let square = |side: u32| {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, side, side);
        encoder.set_color(png::ColorType::Grayscale);
        let pixels = vec![0; (side * side) as usize];
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&pixels).unwrap();
        writer.finish().unwrap();
        bytes
    };
    assert_eq!(decode(&square(1)).unwrap().size, [1, 1]);
    assert_eq!(decode(&square(128)).unwrap().size, [128, 128]);
    assert!(decode(&square(129)).is_none());
}

/// Installs version 1.0.0 and starts an update. As soon as the old copy is
/// removed ExeWiz is busy, for as long as `busy` says.
fn busy_update(busy: impl FnOnce(&Control) + Send) -> (Setup, Result<(), Failure>) {
    let setup = Setup::new();
    let first = setup.package("a.ewz", "org.example.a 1.0.0\n");
    setup.run(first, "1.0.0", None).unwrap();
    let old = setup.ewiz.list().unwrap().remove(0);
    let file = setup.folder.path().join("busy");
    std::fs::write(setup.folder.path().join("busy-next"), "").unwrap();
    let next = setup.package("b.ewz", "org.example.a 1.1.0\n");
    let control = Arc::new(Control::default());
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            let started = Instant::now();
            while !file.exists() || control.stage() != Stage::Paused {
                assert!(started.elapsed() < Duration::from_secs(10), "no wait");
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(control.gap.load(Ordering::Relaxed));
            busy(&control);
            let _ = std::fs::remove_file(&file);
        });
        setup.run_with(control.clone(), next, "1.1.0", Some(old))
    });
    assert!(!control.gap.load(Ordering::Relaxed));
    assert_ne!(control.stage(), Stage::Paused);
    (setup, result)
}

#[test]
fn an_update_waits_for_another_operation_of_exewiz() {
    let (setup, result) = busy_update(|_| std::thread::sleep(Duration::from_millis(300)));
    assert_eq!(result, Ok(()));
    assert_eq!(setup.version().as_deref(), Some("1.1.0"));
    assert!(setup.downloads().is_empty());
}

#[test]
fn the_old_version_comes_back_after_a_long_wait_or_cancel() {
    let (setup, result) = busy_update(|_| std::thread::sleep(Duration::from_secs(3)));
    assert!(said(result).ends_with("The old version was put back."));
    assert_eq!(setup.version().as_deref(), Some("1.0.0"));
    assert!(setup.downloads().is_empty());
    let (setup, result) = busy_update(|control| {
        control.cancel.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_secs(1));
    });
    assert_eq!(result, Err(Failure::Cancelled));
    assert_eq!(setup.version().as_deref(), Some("1.0.0"));
    assert!(setup.downloads().is_empty());
}

#[test]
fn a_kept_version_is_put_back() {
    let setup = Setup::new();
    let cache = setup.folder.path().join("cache");
    let kept = cache.join("downloads/previous-0-1.ewiz");
    std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
    std::fs::write(&kept, "org.example.a 1.0.0\n").unwrap();
    let offered = setup.kept(&cache).remove(0);
    assert_eq!(offered.info.version, "1.0.0");
    let task = Task {
        id: offered.info.id,
        action: Action::Restore(offered.path),
        control: Arc::default(),
    };
    perform(&task, Some(&setup.ewiz), &cache, true).unwrap();
    assert_eq!(setup.version().as_deref(), Some("1.0.0"));
    assert!(!kept.exists());
}
