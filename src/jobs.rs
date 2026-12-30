//! Work that happens off the window's thread: reading libraries and icons, and
//! one queue that installs, updates and removes one app at a time.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime};

use crate::exewiz::{Ewiz, Info, Installed, busy, refused_replacement};
use crate::library::{self, Library, Package};
use crate::net::{self, Failure};
use crate::setup;

/// What reading one library gave. Both can be there: a saved copy and why it
/// is not a fresh one.
#[derive(Debug, Default)]
pub struct Fetched {
    pub library: Option<Library>,
    pub note: Option<String>,
    /// When the library itself sent this list.
    pub read: Option<SystemTime>,
}

impl Fetched {
    /// Whether the list is too old to install from. An app can have been taken
    /// out of the library since. A time in the future counts the same way.
    pub fn old(&self) -> bool {
        const WEEK: Duration = Duration::from_secs(7 * 86_400);
        self.read.is_none_or(|then| {
            let apart = then.elapsed().unwrap_or_else(|error| error.duration());
            apart > WEEK
        })
    }
}

/// An icon ready for the screen.
pub struct Picture {
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

pub fn age(seconds: u64) -> String {
    let (amount, unit) = match seconds {
        0..3600 => return "less than an hour ago".to_owned(),
        3600..86_400 => (seconds / 3600, "hour"),
        _ => (seconds / 86_400, "day"),
    };
    let plural = if amount == 1 { "" } else { "s" };
    format!("{amount} {unit}{plural} ago")
}

/// Fetches a library. A good copy is saved, and used when the next fetch fails.
pub fn read_library(cache: &Path, url: &str, local: bool) -> Fetched {
    let saved = cache
        .join("libraries")
        .join(format!("{}.json", net::sha256(url.as_bytes())));
    let fresh =
        net::fetch(url, local, library::MAX_INDEX, &AtomicBool::new(false)).map_err(|failure| {
            match failure {
                Failure::Cancelled => "Stopped.".to_owned(),
                Failure::Message(message) => message,
            }
        });
    let fresh = fresh.and_then(|bytes| {
        let library = library::parse(&bytes, url, local).map_err(|p| p.to_string())?;
        Ok((bytes, library))
    });
    match fresh {
        Ok((bytes, library)) => {
            // Without a saved copy StoreWiz still works, only not offline.
            let _ = store(&saved, &bytes);
            Fetched {
                library: Some(library),
                note: None,
                read: Some(SystemTime::now()),
            }
        }
        Err(problem) => {
            let copy = std::fs::read(&saved)
                .ok()
                .and_then(|bytes| library::parse(&bytes, url, local).ok());
            let Some(copy) = copy else {
                return Fetched {
                    library: None,
                    note: Some(problem),
                    read: None,
                };
            };
            let read = std::fs::metadata(&saved)
                .and_then(|meta| meta.modified())
                .ok();
            let passed = read
                .and_then(|then| then.elapsed().ok())
                .map_or(0, |passed| passed.as_secs());
            let mut fetched = Fetched {
                note: Some(format!("{problem} Showing the list saved {}.", age(passed))),
                library: Some(copy),
                read,
            };
            if let (true, Some(note)) = (fetched.old(), &mut fetched.note) {
                *note += " It is too old to install or update from.";
            }
            fetched
        }
    }
}

fn store(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let folder = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(folder)?;
    wiz_base::save::replace(path, bytes)
}

/// An icon from the cache, or else from its library.
pub fn read_icon(cache: &Path, icon: &library::Icon, local: bool) -> Option<Picture> {
    let saved = cache.join("icons").join(format!("{}.png", icon.sha256));
    let right = |bytes: &[u8]| bytes.len() as u64 == icon.size && net::sha256(bytes) == icon.sha256;
    let bytes = match std::fs::read(&saved) {
        Ok(bytes) if right(&bytes) => bytes,
        _ => {
            let bytes = net::fetch(&icon.url, local, icon.size, &AtomicBool::new(false)).ok()?;
            if !right(&bytes) {
                return None;
            }
            let _ = store(&saved, &bytes);
            bytes
        }
    };
    decode(&bytes)
}

/// Reads a PNG of at most 128 by 128 pixels. The size is checked in its header,
/// before anything is unpacked.
pub fn decode(bytes: &[u8]) -> Option<Picture> {
    const MAX_SIDE: u32 = 128;
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let header = decoder.read_header_info().ok()?;
    let (width, height) = (header.width, header.height);
    if width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    buffer.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buffer,
        png::ColorType::GrayscaleAlpha => buffer
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[gray, alpha]| [gray, gray, gray, alpha])
            .collect(),
        _ => return None,
    };
    Some(Picture {
        size: [width as usize, height as usize],
        rgba,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Waiting,
    Downloading,
    Checking,
    Installing,
    Removing,
    /// Another operation of ExeWiz has to end first.
    Paused,
}

/// What the window can see of a running task, and its Cancel switch.
#[derive(Default)]
pub struct Control {
    pub cancel: AtomicBool,
    stage: AtomicU8,
    pub done: AtomicU64,
    /// An app is removed and its new version is not there yet. Opening an app now
    /// would keep ExeWiz from installing it.
    pub gap: AtomicBool,
    started: Mutex<Option<Instant>>,
}

impl Control {
    pub fn stage(&self) -> Stage {
        match self.stage.load(Ordering::Relaxed) {
            1 => Stage::Downloading,
            2 => Stage::Checking,
            3 => Stage::Installing,
            4 => Stage::Removing,
            5 => Stage::Paused,
            _ => Stage::Waiting,
        }
    }

    pub fn set(&self, stage: Stage) {
        if stage == Stage::Downloading {
            *self.started.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        }
        self.stage.store(stage as u8, Ordering::Relaxed);
    }

    /// Seconds since the download started.
    pub fn seconds(&self) -> f64 {
        self.started
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .map_or(0.0, |then| then.elapsed().as_secs_f64())
    }
}

// There are only a few of these at a time, so their size does not matter.
#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum Action {
    Install {
        package: Package,
        version: semver::Version,
        /// The address of the library that lists it.
        from: String,
        /// The copy that is installed now, for an update. The person has agreed
        /// that it may be removed first.
        replace: Option<Installed>,
    },
    Remove,
    /// Puts back the old version that an update left in this file.
    Restore(PathBuf),
    /// Gets the newest ExeWiz itself.
    Engine,
}

pub struct Task {
    pub id: String,
    pub action: Action,
    pub control: Arc<Control>,
}

/// Refreshes and changes share a worker. A slow list can never arrive after
/// the result of a later install, or see a partially replaced app.
pub enum Job {
    Refresh,
    Change(Box<Task>),
}

/// Runs one task to its end.
pub fn perform(task: &Task, ewiz: Option<&Ewiz>, cache: &Path, local: bool) -> Result<(), Failure> {
    let control = &task.control;
    if control.cancel.load(Ordering::Relaxed) {
        return Err(Failure::Cancelled);
    }
    let missing = || Failure::from("ExeWiz is missing. Install ExeWiz and try again.");
    let (package, version, replace) = match &task.action {
        Action::Engine => {
            return setup::run(setup::RELEASES, cache, local, control, ewiz).map(|_| ());
        }
        Action::Remove => {
            control.set(Stage::Removing);
            let ewiz = ewiz.ok_or_else(missing)?;
            return patiently(Some(control), WAIT, || ewiz.remove(&task.id));
        }
        Action::Restore(kept) => {
            control.set(Stage::Installing);
            let ewiz = ewiz.ok_or_else(missing)?;
            patiently(Some(control), LONG_WAIT, || ewiz.install(kept))?;
            let _ = std::fs::remove_file(kept);
            return Ok(());
        }
        Action::Install {
            package,
            version,
            replace,
            ..
        } => (package, version, replace),
    };
    let ewiz = ewiz.ok_or_else(missing)?;
    let kept = cache.join("downloads");
    // Another window can be fetching the same file, so each has its own folder.
    let folder = kept.join(std::process::id().to_string());
    std::fs::create_dir_all(&folder)
        .map_err(|_| "Could not save the download. Check the free space on this disk.")?;
    let part = folder.join(format!("{}.part", package.sha256));
    // ExeWiz only installs a file with a package's ending.
    let file = folder.join(format!("{}.ewz", package.sha256));
    let outcome = fetch_package(task, package, &part, &file, local).and_then(|()| {
        control.set(Stage::Checking);
        let found = ewiz.inspect(&file).map_err(Failure::Message)?;
        let same = semver::Version::parse(&found.version).is_ok_and(|v| v == *version);
        if found.id != task.id || !same {
            return Err(
                "This file is not the app the library lists, so it was deleted. Tell the library's keeper."
                    .into(),
            );
        }
        control.set(Stage::Installing);
        install(ewiz, task, &file, replace.as_ref(), &kept)
    });
    let _ = std::fs::remove_file(&part);
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir(&folder);
    outcome
}

fn fetch_package(
    task: &Task,
    package: &Package,
    part: &Path,
    file: &Path,
    local: bool,
) -> Result<(), Failure> {
    let control = &task.control;
    control.done.store(0, Ordering::Relaxed);
    control.set(Stage::Downloading);
    let mut out = std::fs::File::create(part)
        .map_err(|_| "Could not save the download. Check the free space on this disk.")?;
    let (size, sha256) = net::download(
        &package.url,
        local,
        package.size,
        None,
        &mut out,
        &control.cancel,
        &|done| control.done.store(done, Ordering::Relaxed),
    )?;
    drop(out);
    if size != package.size || sha256 != package.sha256 {
        return Err(
            "The download does not match the library, so it was deleted. Try again.".into(),
        );
    }
    std::fs::rename(part, file)
        .map_err(|_| "Could not save the download. Check the free space on this disk.".into())
}

/// How long to wait for another operation of ExeWiz. An old version that has to
/// be put back is worth a longer wait.
const WAIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });
const LONG_WAIT: Duration = Duration::from_secs(if cfg!(test) { 8 } else { 60 });

/// Asks ExeWiz again while another of its operations is running, at most for
/// `limit`. With a `control` the window shows the wait, and Cancel ends it.
fn patiently(
    control: Option<&Control>,
    limit: Duration,
    ask: impl Fn() -> Result<(), String>,
) -> Result<(), Failure> {
    let started = Instant::now();
    let stage = control.map(Control::stage);
    let outcome = loop {
        match ask() {
            Err(message) if busy(&message) && started.elapsed() < limit => {}
            answer => break answer.map_err(Failure::Message),
        }
        if let Some(control) = control {
            control.set(Stage::Paused);
            if control.cancel.load(Ordering::Relaxed) {
                break Err(Failure::Cancelled);
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    if let (Some(control), Some(stage)) = (control, stage) {
        control.set(stage);
    }
    outcome
}

/// ExeWiz does not put a package over an unsigned copy. Then the old copy is
/// removed first, and put back when the new one does not install.
fn install(
    ewiz: &Ewiz,
    task: &Task,
    file: &Path,
    replace: Option<&Installed>,
    folder: &Path,
) -> Result<(), Failure> {
    let control = Some(&*task.control);
    let refusal = match patiently(control, WAIT, || ewiz.install(file)) {
        Err(Failure::Message(refusal)) => refusal,
        outcome => return outcome,
    };
    // A signed copy has a publisher to protect. ExeWiz's answer stands.
    let Some(old) =
        replace.filter(|old| old.info.signer.is_none() && refused_replacement(&refusal))
    else {
        return Err(Failure::Message(refusal));
    };
    // The window's inventory is only a display snapshot. Require a fully
    // verified, still-managed unsigned copy identical to the one approved.
    let unchanged = ewiz
        .list()
        .map_err(Failure::Message)?
        .into_iter()
        .any(|app| app.info.id == task.id && app.path == old.path && app.info == old.info);
    if !unchanged {
        return Err("The installed copy changed. Refresh and review the update again.".into());
    }
    let name = format!(
        "previous-{}-{}.ewiz",
        net::sha256(task.id.as_bytes()),
        std::process::id()
    );
    let kept: PathBuf = folder.join(name);
    let failed = "Could not keep a copy of the old version, so nothing was changed.";
    // Never overwrite an earlier recovery file, even if a process ID is reused.
    let mut source = std::fs::File::open(&old.path).map_err(|_| failed)?;
    let mut backup = std::fs::File::create_new(&kept).map_err(|_| failed)?;
    let copied = std::io::copy(&mut source, &mut backup).and_then(|_| backup.sync_all());
    drop(backup);
    drop(source);
    if copied.is_err() || !ewiz.inspect(&kept).is_ok_and(|info| info == old.info) {
        let _ = std::fs::remove_file(&kept);
        return Err(failed.into());
    }
    task.control.gap.store(true, Ordering::Relaxed);
    let outcome = match patiently(control, WAIT, || ewiz.remove(&task.id)) {
        Err(failure) => Err(failure),
        Ok(()) => patiently(control, WAIT, || ewiz.install(file)).map_err(|failure| {
            let back = patiently(None, LONG_WAIT, || ewiz.install(&kept)).is_ok();
            let error = match failure {
                Failure::Cancelled if back => return Failure::Cancelled,
                Failure::Cancelled => "The update was stopped.".to_owned(),
                Failure::Message(error) => error,
            };
            Failure::Message(if back {
                format!("{error} The old version was put back.")
            } else {
                format!(
                    "{error} The old version could not be put back. Open {} with ExeWiz to install it.",
                    kept.display()
                )
            })
        }),
    };
    task.control.gap.store(false, Ordering::Relaxed);
    // Without an installed copy this is the only one of the old version.
    if ewiz
        .list()
        .is_ok_and(|all| all.iter().any(|app| app.info.id == task.id))
    {
        let _ = std::fs::remove_file(&kept);
    }
    outcome
}

/// An old version whose app is missing, because an update did not finish.
#[derive(Clone, Debug)]
pub struct Kept {
    pub info: Info,
    pub path: PathBuf,
}

/// The old versions that can be put back. One whose app is installed in another
/// version is deleted.
fn kept_versions(ewiz: &Ewiz, cache: &Path, installed: &[Installed]) -> Vec<Kept> {
    let Ok(files) = std::fs::read_dir(cache.join("downloads")) else {
        return Vec::new();
    };
    let mut kept: Vec<Kept> = files
        .flatten()
        .map(|file| file.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("previous-") && name.ends_with(".ewiz"))
        })
        .filter_map(|path| {
            let info = ewiz.inspect(&path).ok()?;
            Some(Kept { info, path })
        })
        .collect();
    kept.retain(|old| {
        let app = installed.iter().find(|app| app.info.id == old.info.id);
        // Inventory alone must never authorize deleting a recovery file.
        if let Some(app) = app
            && app.info.version != old.info.version
            && ewiz.inspect(&app.path).is_ok_and(|info| info == app.info)
        {
            let _ = std::fs::remove_file(&old.path);
        }
        app.is_none()
    });
    kept
}

pub enum Message {
    Library {
        run: u64,
        url: String,
        fetched: Fetched,
    },
    Icon {
        sha256: String,
        picture: Option<Picture>,
    },
    /// All icons that were asked for have been sent.
    IconsRead,
    /// `None`: ExeWiz is not on this computer.
    Installed {
        list: Option<Result<Vec<Installed>, String>>,
        ewiz: Option<Ewiz>,
        /// A task may have been cancelled while a refresh waited behind it.
        refresh: bool,
    },
    /// Old versions that can be put back.
    Kept(Vec<Kept>),
    /// The ExeWiz that is here and the newest one there is.
    Engine(Option<Versions>),
    Finished {
        id: String,
        /// Tells this task from a later one for the same app.
        control: Arc<Control>,
        result: Result<(), Failure>,
    },
    Opened {
        id: String,
        result: Result<(), String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Versions {
    pub here: semver::Version,
    pub newest: semver::Version,
    /// StoreWiz can put the newest one in place.
    pub replaceable: bool,
}

pub fn versions(ewiz: &Ewiz, local: bool) -> Option<Versions> {
    let newest = setup::newest(
        setup::RELEASES,
        &library::current_target(),
        local,
        &AtomicBool::new(false),
    )
    .ok()?;
    Some(Versions {
        here: ewiz.version()?,
        newest: newest.version,
        replaceable: setup::replaceable(ewiz),
    })
}

/// Starts threads and collects what they send.
#[derive(Clone)]
pub struct Sender {
    pub send: mpsc::Sender<Message>,
    pub context: eframe::egui::Context,
}

impl Sender {
    pub fn post(&self, message: Message) {
        if self.send.send(message).is_ok() {
            self.context.request_repaint();
        }
    }

    pub fn spawn(&self, work: impl FnOnce(Sender) + Send + 'static) {
        let sender = self.clone();
        std::thread::spawn(move || work(sender));
    }

    /// The thread that runs tasks in the order they arrive.
    pub fn queue(
        &self,
        find: impl Fn() -> Option<Ewiz> + Send + 'static,
        cache: PathBuf,
        local: bool,
    ) -> mpsc::Sender<Job> {
        let (tasks, waiting) = mpsc::channel::<Job>();
        self.spawn(move |sender| {
            while let Ok(job) = waiting.recv() {
                let finished = match job {
                    Job::Refresh => None,
                    Job::Change(task) => {
                        let result = perform(&task, find().as_ref(), &cache, local);
                        Some(Message::Finished {
                            id: task.id,
                            control: task.control,
                            result,
                        })
                    }
                };
                let ewiz = find();
                let list = ewiz.as_ref().map(Ewiz::inventory);
                // Recovery separately verifies both copies before cleanup.
                let kept = match (&ewiz, &list) {
                    (Some(ewiz), Some(Ok(apps))) => Some(kept_versions(ewiz, &cache, apps)),
                    _ => None,
                };
                // The new list goes first, so the window never shows old state.
                sender.post(Message::Installed {
                    list,
                    ewiz,
                    refresh: finished.is_none(),
                });
                if let Some(kept) = kept {
                    sender.post(Message::Kept(kept));
                }
                if let Some(finished) = finished {
                    sender.post(finished);
                }
            }
        });
        tasks
    }
}

#[cfg(all(test, unix))]
pub(crate) mod tests;
