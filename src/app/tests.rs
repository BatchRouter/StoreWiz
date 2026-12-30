use super::*;
use crate::library::tests::{entry, index};
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime};

use eframe::egui::{Event, Key, Modifiers, RawInput, pos2, vec2};

fn no_ewiz() -> Option<Ewiz> {
    None
}

/// A store with a made-up library and without any thread having answered.
fn store(folder: &std::path::Path) -> (egui::Context, Store) {
    let context = egui::Context::default();
    wiz_ui::configure_product_local(&context, crate::PRODUCT);
    crate::settings::save(folder, &[]).unwrap();
    let folders = Folders {
        config: folder.to_owned(),
        cache: folder.to_owned(),
    };
    let mut store = Store::start(context.clone(), folders, false, no_ewiz);
    store.target = "linux-x64".into();
    let mut zed = entry("org.example.z", "Zed", "2.0.0");
    zed["categories"] = serde_json::json!(["games"]);
    let mut other = entry("org.example.other", "Elsewhere", "1.0.0");
    other["packages"][0]["targets"] = serde_json::json!(["windows-x64"]);
    let apps = vec![entry("org.example.a", "Alpha", "1.0.0"), zed, other];
    let library = library::parse(&index(apps), "https://example.org/index.json", false).unwrap();
    store.addresses = vec!["https://example.org/index.json".into()];
    store.fetched.insert(
        store.addresses[0].clone(),
        Fetched {
            library: Some(library),
            note: None,
            read: Some(SystemTime::now()),
        },
    );
    // Wait for the answer about ExeWiz, then pretend it is there.
    let first = store.events.recv().unwrap();
    assert!(matches!(
        first,
        Message::Installed {
            list: None,
            ewiz: None,
            refresh: true
        }
    ));
    assert!(store.inventory_pending());
    store.scanning = false;
    store.engine = Engine::Here;
    // No test downloads the real ExeWiz or an icon.
    store.set_up = true;
    store.reading_icons = true;
    store.join();
    (context, store)
}

/// Puts a library that was just read at the end of the list.
fn add(store: &mut Store, from: &str, apps: Vec<serde_json::Value>) {
    let fetched = Fetched {
        library: Some(library::parse(&index(apps), from, false).unwrap()),
        note: None,
        read: Some(SystemTime::now()),
    };
    store.addresses.push(from.to_owned());
    store.fetched.insert(from.to_owned(), fetched);
    store.join();
}

/// Notes that these apps came from the made-up library.
fn came_from_it(store: &mut Store, apps: &[(&str, &str)]) {
    for (id, version) in apps {
        let origin = Origin {
            library: store.addresses[0].clone(),
            version: (*version).to_owned(),
        };
        store.origins.insert((*id).to_owned(), origin);
    }
}

fn installed(id: &str, version: &str, signer: Option<&str>) -> (String, Installed) {
    let app = serde_json::json!({
        "info": {"id": id, "name": id, "version": version, "signer": signer, "digest": "0".repeat(64)},
        "path": "/nowhere", "installed": true
    });
    (id.to_owned(), serde_json::from_value(app).unwrap())
}

fn change(job: Job) -> Task {
    let Job::Change(task) = job else {
        panic!("expected a change, received a refresh")
    };
    *task
}

fn inventory(result: Result<Vec<Installed>, String>, refresh: bool) -> Message {
    Message::Installed {
        list: Some(result),
        ewiz: Some(Ewiz {
            program: "/nowhere/ewiz".into(),
            env: Vec::new(),
        }),
        refresh,
    }
}

#[test]
fn inventory_must_succeed_before_showing_empty_or_offering_installs() {
    let folder = tempfile::tempdir().unwrap();
    let (context, mut store) = store(folder.path());
    let (queue, waiting) = mpsc::channel();
    store.queue = queue;
    store.engine = Engine::Looking;
    store.ask_installed();
    store.ask_installed();
    assert!(matches!(waiting.try_recv(), Ok(Job::Refresh)));
    assert!(waiting.try_recv().is_err());
    assert!(store.inventory_pending());
    assert!(!store.inventory_ready());
    let id = "org.example.a";
    assert_eq!(store.state(id), State::Checking);
    store.press(id);
    assert!(store.dialog.is_none());
    for page in [Page::Installed, Page::Updates] {
        store.go(page);
        let text = words(&context, &mut store);
        assert!(text.contains("Checking installed apps"), "{text}");
        assert!(!text.contains("No apps installed") && !text.contains("up to date"));
    }
    store
        .sender
        .post(inventory(Err("List failed.".into()), true));
    store.poll(&context);
    assert!(!store.inventory_pending() && !store.inventory_ready());
    assert_eq!(store.state(id), State::Checking);
    store.agree(Dialog::Install(id.into()));
    assert!(waiting.try_recv().is_err());
    let text = words(&context, &mut store);
    assert!(
        text.contains("List failed.") && text.contains("Retry"),
        "{text}"
    );
    assert!(!text.contains("up to date"));

    store.ask_installed();
    assert!(store.list_problem.is_none());
    assert!(matches!(waiting.try_recv(), Ok(Job::Refresh)));
    store.sender.post(inventory(Ok(Vec::new()), true));
    store.poll(&context);
    assert!(store.inventory_ready());
    assert_eq!(store.state(id), State::Install);
    store.go(Page::Installed);
    let text = words(&context, &mut store);
    assert!(text.contains("No apps installed through ExeWiz."), "{text}");
}

#[test]
fn refresh_preserves_rows_and_picks_but_blocks_changes_until_verified() {
    let folder = tempfile::tempdir().unwrap();
    let (context, mut store) = store(folder.path());
    let (queue, waiting) = mpsc::channel();
    store.queue = queue;
    let id = "org.example.z";
    let pick = "org.example.a";
    store.installed = [installed(id, "1.0.0", None)].into();
    store.picks.insert(pick.into());
    store.review();
    let batch = store.dialog.take().unwrap();
    store.ask_installed();
    assert!(matches!(waiting.try_recv(), Ok(Job::Refresh)));
    store.join();
    assert!(store.picks.contains(pick));
    store.go(Page::Installed);
    assert_eq!(store.rows(), [id]);
    assert_eq!(store.state(id), State::Open);
    assert_eq!(store.state(pick), State::Checking);
    assert!(store.updates().is_empty());
    store.update(vec![id.into()]);
    assert!(store.dialog.is_none());
    store.agree(batch);
    store.agree(Dialog::Remove(id.into()));
    store.start_task("org.example.gone", Action::Restore("saved.ewiz".into()));
    assert!(waiting.try_recv().is_err());
    store
        .sender
        .post(inventory(Err("Retry later.".into()), true));
    store.poll(&context);
    assert_eq!(store.rows(), [id]);
    assert_eq!(store.state(id), State::Checking);
    store.ask_installed();
    assert!(matches!(waiting.try_recv(), Ok(Job::Refresh)));
    let copy = installed(pick, "1.0.0", None).1;
    store.sender.post(inventory(Ok(vec![copy]), true));
    store.poll(&context);
    assert_eq!(store.rows(), [pick]);
    assert!(store.picks.is_empty());
    assert_eq!(store.state(pick), State::Open);
    assert_eq!(store.state(id), State::Install);
}

#[test]
fn a_cancelled_task_cannot_finish_a_later_inventory_check() {
    let folder = tempfile::tempdir().unwrap();
    let (context, mut store) = store(folder.path());
    let (queue, waiting) = mpsc::channel();
    store.queue = queue;
    let id = "org.example.a";
    store.install(id);
    let task = change(waiting.try_recv().unwrap());
    store.ask_installed();
    assert!(waiting.try_recv().is_err());
    assert_eq!(store.state(id), State::Busy);
    store.cancel(id);
    store.ask_installed();
    assert!(matches!(waiting.try_recv(), Ok(Job::Refresh)));
    store
        .sender
        .post(inventory(Err("Stale failure".into()), false));
    finished(&store, id, &task.control, Err(Failure::Cancelled));
    store.poll(&context);
    assert!(store.inventory_pending());
    assert!(store.list_problem.is_none());
    assert_eq!(store.state(id), State::Checking);
    let copy = installed(id, "1.0.0", None).1;
    store.sender.post(inventory(Ok(vec![copy]), true));
    store.poll(&context);
    assert!(store.inventory_ready());
    assert_eq!(store.state(id), State::Open);
}

fn frame(context: &egui::Context, store: &mut Store, width: f32, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            pos2(0.0, 0.0),
            vec2(width, 420.0),
        )),
        events,
        ..Default::default()
    };
    let _ = context.run_ui(input, |ui| store.render(ui));
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

/// A key, and the frame a window draws after it.
fn press(context: &egui::Context, store: &mut Store, pressed: Key) {
    frame(context, store, 900.0, vec![key(pressed)]);
    frame(context, store, 900.0, Vec::new());
}

#[test]
fn what_each_button_does() {
    let folder = tempfile::tempdir().unwrap();
    let (_, mut store) = store(folder.path());
    assert_eq!(store.state("org.example.a"), State::Install);
    assert_eq!(store.state("org.example.other"), State::Elsewhere);
    store.installed = [
        installed("org.example.z", "1.0.0", None),
        installed("org.example.mine", "1.0.0", None),
    ]
    .into();
    came_from_it(&mut store, &[("org.example.z", "1.0.0")]);
    assert_eq!(store.state("org.example.z"), State::Update);
    assert_eq!(store.state("org.example.mine"), State::Open);
    assert_eq!(store.updates(), ["org.example.z"]);
    store.press("org.example.z");
    assert_eq!(
        store.dialog,
        Some(Dialog::Update(vec!["org.example.z".into()]))
    );
    store.press("org.example.a");
    assert_eq!(store.dialog, Some(Dialog::Install("org.example.a".into())));
    store.go(Page::Installed);
    assert_eq!(store.rows(), ["org.example.mine", "org.example.z"]);
    store.go(Page::Category("games"));
    assert_eq!(store.rows(), ["org.example.z"]);
    store.query = "alp".into();
    assert_eq!(store.rows(), ["org.example.a"]);
}

#[test]
fn a_signed_copy_updates_without_a_question() {
    let folder = tempfile::tempdir().unwrap();
    let (_, mut store) = store(folder.path());
    store.installed = [installed("org.example.z", "1.0.0", Some("key"))].into();
    came_from_it(&mut store, &[("org.example.z", "1.0.0")]);
    store.press("org.example.z");
    assert_eq!(store.dialog, None);
    assert_eq!(store.state("org.example.z"), State::Busy);
}

#[test]
fn every_page_draws_from_the_smallest_window_up() {
    let folder = tempfile::tempdir().unwrap();
    let (context, mut store) = store(folder.path());
    store.installed = [installed("org.example.z", "1.0.0", None)].into();
    store
        .errors
        .insert("org.example.a".into(), "It broke.".into());
    for width in [520.0, 1200.0] {
        for page in [
            Page::Discover,
            Page::Installed,
            Page::Updates,
            Page::Libraries,
        ] {
            store.go(page);
            frame(&context, &mut store, width, Vec::new());
        }
        for dialog in [
            Dialog::Install("org.example.a".into()),
            Dialog::Update(vec!["org.example.z".into(), "org.example.a".into()]),
            Dialog::Switch("org.example.z".into()),
            Dialog::Remove("org.example.z".into()),
        ] {
            store.dialog = Some(dialog);
            frame(&context, &mut store, width, Vec::new());
        }
        store.dialog = None;
        for id in ["org.example.a", "org.example.other", "org.example.z"] {
            store.shown = Some(id.into());
            frame(&context, &mut store, width, Vec::new());
        }
        store.engine = Engine::Missing;
        frame(&context, &mut store, width, Vec::new());
        store.engine = Engine::Here;
    }
}

#[test]
fn typing_searches_and_the_keys_move_open_and_go_back() {
    let folder = tempfile::tempdir().unwrap();
    let (context, mut store) = store(folder.path());
    frame(&context, &mut store, 900.0, Vec::new());
    press(&context, &mut store, Key::ArrowDown);
    assert_eq!(store.selected, 1);
    press(&context, &mut store, Key::ArrowDown);
    assert_eq!(store.selected, 2);
    press(&context, &mut store, Key::ArrowUp);
    assert_eq!(store.selected, 1);
    press(&context, &mut store, Key::Enter);
    assert_eq!(store.shown.as_deref(), Some("org.example.other"));
    press(&context, &mut store, Key::Escape);
    assert_eq!(store.shown, None);
    // Leave the row, then type.
    press(&context, &mut store, Key::Escape);
    frame(&context, &mut store, 900.0, vec![Event::Text("z".into())]);
    frame(&context, &mut store, 900.0, vec![Event::Text("e".into())]);
    assert_eq!(store.query, "ze");
    press(&context, &mut store, Key::Enter);
    assert_eq!(store.shown.as_deref(), Some("org.example.z"));
}

#[test]
fn words_for_progress() {
    assert_eq!(parts::download(0, 0, 9.0).0, "Downloading.");
    assert_eq!(parts::download(25, 100_000_000, 0.1).0, "0% of 100 MB");
    let (text, part) = parts::download(40_000_000, 100_000_000, 10.0);
    assert_eq!(text, "40% · 4 MB/s · 15 s left");
    assert_eq!(part, Some(0.4));
}

#[test]
fn engine_updates_ignore_build_metadata() {
    let folder = tempfile::tempdir().unwrap();
    let (_, mut store) = store(folder.path());
    store.versions = Some(Versions {
        here: "1.0.0+build.1".parse().unwrap(),
        newest: "1.0.0+build.2".parse().unwrap(),
        replaceable: true,
    });
    assert!(store.newer_engine(true).is_none());
    store.versions.as_mut().unwrap().newest = "1.0.1".parse().unwrap();
    assert!(store.newer_engine(true).is_some());
    assert!(store.newer_engine(false).is_none());
}

#[test]
fn storewiz_does_not_offer_itself() {
    let folder = tempfile::tempdir().unwrap();
    let (context, mut store) = store(folder.path());
    let own = entry(OWN, "StoreWiz", "99.0.0");
    add(&mut store, settings::STANDARD_LIBRARY, vec![own]);
    assert!(!store.rows().contains(&OWN.to_owned()));
    store.query = "storewiz".into();
    assert!(store.rows().is_empty());
    store.go(Page::Updates);
    assert!(store.rows().is_empty());
    let (name, newest, here, _) = store.elsewhere().remove(0);
    assert_eq!((name, newest.as_str()), ("StoreWiz", "99.0.0"));
    assert_eq!(here, env!("CARGO_PKG_VERSION"));
    frame(&context, &mut store, 900.0, Vec::new());
    // A copy that ExeWiz keeps is an app like the others.
    store.installed.extend([installed(OWN, "0.1.0", None)]);
    assert!(store.elsewhere().is_empty());
    assert_eq!(store.rows(), [OWN]);
}

/// Draws nothing, and says what the window was told to do.
fn close(context: &egui::Context, store: &mut Store, asked: bool) -> Vec<egui::ViewportCommand> {
    let mut input = RawInput::default();
    if asked {
        let root = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        root.events.push(egui::ViewportEvent::Close);
    }
    let output = context.run_ui(input, |ui| {
        store.poll(ui.ctx());
        store.guard_close(ui.ctx());
    });
    output.viewport_output[&egui::ViewportId::ROOT]
        .commands
        .clone()
}

fn finished(store: &Store, id: &str, control: &Arc<Control>, result: Result<(), Failure>) {
    store.sender.post(Message::Finished {
        id: id.into(),
        control: control.clone(),
        result,
    });
}

#[test]
fn closing_waits_while_an_app_is_installed_or_removed() {
    let folder = tempfile::tempdir().unwrap();
    let (context, mut store) = store(folder.path());
    let control = Arc::new(Control::default());
    control.set(Stage::Removing);
    store
        .tasks
        .insert("org.example.z".into(), (Action::Remove, control.clone()));
    let waiting = Arc::new(Control::default());
    store
        .tasks
        .insert("org.example.a".into(), (Action::Remove, waiting.clone()));
    assert_eq!(
        close(&context, &mut store, true),
        [egui::ViewportCommand::CancelClose]
    );
    assert!(waiting.cancel.load(Ordering::Relaxed));
    assert!(close(&context, &mut store, false).is_empty());
    finished(&store, "org.example.z", &control, Ok(()));
    assert_eq!(
        close(&context, &mut store, false),
        [egui::ViewportCommand::Close]
    );
}

#[test]
fn a_cancelled_task_does_not_end_the_next_one() {
    let folder = tempfile::tempdir().unwrap();
    let (context, mut store) = store(folder.path());
    // Nothing takes these from the queue.
    let (queue, waiting) = mpsc::channel();
    store.queue = queue;
    store.install("org.example.a");
    store.cancel("org.example.a");
    store.install("org.example.a");
    let first = change(waiting.recv().unwrap());
    finished(&store, &first.id, &first.control, Err(Failure::Cancelled));
    store.poll(&context);
    assert_eq!(store.state("org.example.a"), State::Busy);
}

#[test]
fn an_update_says_who_publishes_it_and_where_it_comes_from() {
    let folder = tempfile::tempdir().unwrap();
    let (_, mut store) = store(folder.path());
    store.installed = [installed("org.example.z", "1.0.0", None)].into();
    let lines = store.sources(&["org.example.z".into()]);
    let url = &store.package("org.example.z").unwrap().url;
    assert!(lines.contains(&format!("Downloaded from: {url}")));
    assert!(lines.contains(&"Library: https://example.org/index.json (Test)".to_owned()));
    assert!(lines.iter().any(|line| line.starts_with("Publisher: ")));
    store.installed = [installed("org.example.z", "1.0.0", Some("key"))].into();
    assert!(store.sources(&["org.example.z".into()]).is_empty());
}

#[test]
fn only_visible_rows_are_drawn_and_keep_their_icons() {
    let folder = tempfile::tempdir().unwrap();
    let (context, mut store) = store(folder.path());
    let apps = (0..1000)
        .map(|n| {
            let mut app = entry(&format!("org.example.a{n:04}"), &format!("{n:04}"), "1.0.0");
            app["icon"]["sha256"] = serde_json::json!(format!("{n:064}"));
            app
        })
        .collect();
    // Nothing answers at this address.
    store.local = true;
    let library = library::parse(&index(apps), "http://127.0.0.1:1/index.json", true).unwrap();
    let from = &store.addresses[0];
    store.fetched.get_mut(from).unwrap().library = Some(library);
    store.join();
    store.reading_icons = false;
    frame(&context, &mut store, 900.0, Vec::new());
    let first = format!("{:064}", 0);
    assert!(store.icons.contains_key(&first));
    assert!(store.icons.len() < 10, "{}", store.icons.len());
    // The keys reach a row that was not drawn before.
    store.selected = 500;
    store.focus_row = true;
    for _ in 0..100 {
        store.reading_icons = false;
        frame(&context, &mut store, 900.0, Vec::new());
    }
    assert!(!store.focus_row);
    let row = egui::Id::new(("storewiz-row", "org.example.a0500"));
    assert!(context.memory(|memory| memory.has_focus(row)));
    assert!(store.icons.contains_key(&format!("{:064}", 500)));
    assert!(!store.icons.contains_key(&first));
    assert!(store.icons.len() < 10, "{}", store.icons.len());
}

#[test]
fn an_old_list_is_shown_but_nothing_is_installed_from_it() {
    let folder = tempfile::tempdir().unwrap();
    let (_, mut store) = store(folder.path());
    store.installed = [installed("org.example.z", "1.0.0", None)].into();
    came_from_it(&mut store, &[("org.example.z", "1.0.0")]);
    let read = |store: &mut Store, days: u64| {
        let then = SystemTime::now() - Duration::from_secs(days * 86_400);
        store.fetched.values_mut().next().unwrap().read = Some(then);
    };
    read(&mut store, 6);
    assert_eq!(store.state("org.example.a"), State::Install);
    assert_eq!(store.updates(), ["org.example.z"]);
    // The question was open while the list grew too old.
    read(&mut store, 8);
    store.agree(Dialog::Install("org.example.a".into()));
    store.agree(Dialog::Update(vec!["org.example.z".into()]));
    assert!(store.tasks.is_empty());
    assert_eq!(store.state("org.example.a"), State::Old);
    assert_eq!(store.state("org.example.z"), State::Open);
    assert!(store.updates().is_empty());
    assert_eq!(store.rows().len(), 3);
}

const OTHER: &str = "https://other.example/index.json";

/// The standard library has `a`, `both` and nothing else. Another one has newer
/// versions of `both` and `other`.
fn two_libraries(folder: &std::path::Path) -> (egui::Context, Store) {
    let (context, mut store) = store(folder);
    store.addresses.clear();
    let version = |id: &str, version: &str| entry(&format!("org.example.{id}"), id, version);
    let theirs = vec![version("both", "9.0.0"), version("other", "9.0.0")];
    add(&mut store, OTHER, theirs);
    let ours = vec![version("a", "2.0.0"), version("both", "2.0.0")];
    add(&mut store, STANDARD_LIBRARY, ours);
    (context, store)
}

/// All words on the screen.
fn words(context: &egui::Context, store: &mut Store) -> String {
    fn read(shape: &egui::Shape, all: &mut String) {
        match shape {
            egui::Shape::Text(text) => *all += &format!("{}\n", text.galley.text()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| read(shape, all)),
            _ => {}
        }
    }
    let mut all = String::new();
    // A question is measured in its first frame and drawn in the second.
    for _ in 0..2 {
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(900.0, 700.0),
            )),
            ..Default::default()
        };
        let output = context.run_ui(input, |ui| store.render(ui));
        all.clear();
        for shape in &output.shapes {
            read(&shape.shape, &mut all);
        }
    }
    all
}

#[test]
fn updates_come_from_the_library_an_app_came_from() {
    let folder = tempfile::tempdir().unwrap();
    let (_, mut store) = two_libraries(folder.path());
    // The other library is higher in the list, so a new install takes its entry.
    assert_eq!(store.app("org.example.both").unwrap().from, OTHER);
    let from = |library: &str| Origin {
        library: library.into(),
        version: "1.0.0".into(),
    };
    store.installed = [installed("org.example.both", "1.0.0", None)].into();
    // Without a note the standard library counts, because it lists the app.
    store.join();
    let app = store.app("org.example.both").unwrap();
    assert_eq!(
        (app.from.as_str(), app.version.major),
        (STANDARD_LIBRARY, 2)
    );
    assert_eq!(store.updates(), ["org.example.both"]);
    assert!(!store.switches_library("org.example.both"));
    store.origins = [("org.example.both".into(), from(OTHER))].into();
    store.join();
    assert_eq!(store.app("org.example.both").unwrap().from, OTHER);
    assert_eq!(store.updates(), ["org.example.both"]);
    // Nobody else steps in when the app has left its library.
    store.origins = [("org.example.both".into(), from("https://gone.example/"))].into();
    store.join();
    assert!(store.app("org.example.both").is_none() && store.updates().is_empty());
    assert_eq!(store.state("org.example.both"), State::Open);
}

#[test]
fn another_library_takes_over_only_after_a_question() {
    let folder = tempfile::tempdir().unwrap();
    let (context, mut store) = two_libraries(folder.path());
    let (queue, waiting) = mpsc::channel();
    store.queue = queue;
    store.installed = [
        installed("org.example.a", "1.0.0", None),
        installed("org.example.both", "1.0.0", None),
        installed("org.example.other", "1.0.0", None),
    ]
    .into();
    store.join();
    assert_eq!(store.updates().len(), 3);
    // Update all leaves it out.
    store.agree(Dialog::Update(store.updates()));
    let all: Vec<String> = waiting.try_iter().map(|job| change(job).id).collect();
    assert_eq!(all, ["org.example.a", "org.example.both"]);
    store.go(Page::Updates);
    store.press("org.example.other");
    assert_eq!(
        store.dialog,
        Some(Dialog::Switch("org.example.other".into()))
    );
    let shown = words(&context, &mut store);
    assert!(
        shown.contains(&format!("Library: {OTHER} (Test)")),
        "{shown}"
    );
    store.agree(Dialog::Switch("org.example.other".into()));
    let task = change(waiting.try_recv().unwrap());
    // From now on it belongs to the other library, also after a restart.
    finished(&store, &task.id, &task.control, Ok(()));
    store.poll(&context);
    store.installed = [installed("org.example.other", "9.0.0", None)].into();
    assert_eq!(store.origin("org.example.other"), Some(OTHER));
    assert_eq!(settings::origins(folder.path()), store.origins);
}

#[test]
fn nobody_takes_over_while_the_standard_library_is_unread() {
    let folder = tempfile::tempdir().unwrap();
    let (context, mut store) = two_libraries(folder.path());
    store
        .fetched
        .insert(STANDARD_LIBRARY.into(), Fetched::default());
    store.installed = [installed("org.example.both", "1.0.0", None)].into();
    store.join();
    assert!(store.updates().is_empty());
    store.press("org.example.both");
    store.agree(Dialog::Switch("org.example.both".into()));
    assert!(store.dialog.is_none() && store.tasks.is_empty());
    // A new app can be installed. The question says what is not known.
    store.press("org.example.other");
    let shown = words(&context, &mut store);
    assert!(
        shown.contains(&format!("Library: {OTHER} (Test)")),
        "{shown}"
    );
    assert!(shown.contains("The standard library could not be read"));
}

#[test]
fn nothing_opens_while_an_app_is_being_replaced() {
    let folder = tempfile::tempdir().unwrap();
    let (_, mut store) = store(folder.path());
    store.installed = [installed("org.example.a", "1.0.0", None)].into();
    store.ewiz = Some(Ewiz {
        program: "/nowhere/ewiz".into(),
        env: Vec::new(),
    });
    let control = Arc::new(Control::default());
    let task = (Action::Remove, control.clone());
    store.tasks.insert("org.example.z".into(), task);
    control.gap.store(true, Ordering::Relaxed);
    let wait = Duration::from_millis(300);
    // The icons and libraries are quiet here, so only Open can answer.
    while store.events.recv_timeout(wait).is_ok() {}
    store.press("org.example.a");
    assert!(store.events.recv_timeout(wait).is_err());
    control.gap.store(false, Ordering::Relaxed);
    store.press("org.example.a");
    let answer = store.events.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(matches!(answer, Message::Opened { .. }));
}

#[test]
fn a_kept_version_is_offered_while_its_app_is_missing() {
    let folder = tempfile::tempdir().unwrap();
    let (context, mut store) = store(folder.path());
    let info = serde_json::json!({
        "id": "org.example.gone", "name": "Gone", "version": "1.0.0",
        "signer": null, "digest": "0".repeat(64)
    });
    let kept = Kept {
        info: serde_json::from_value(info).unwrap(),
        path: folder.path().join("previous-0-1.ewiz"),
    };
    store.sender.post(Message::Kept(vec![kept]));
    store.poll(&context);
    let shown = words(&context, &mut store);
    assert!(shown.contains("Gone is missing"), "{shown}");
    assert!(shown.contains("Put it back"), "{shown}");
    store.installed = [installed("org.example.gone", "1.0.0", None)].into();
    assert!(!words(&context, &mut store).contains("Gone is missing"));
}

#[test]
fn picks_cross_categories_and_wait_for_approval_before_reaching_the_worker() {
    let folder = tempfile::tempdir().unwrap();
    let (context, mut store) = store(folder.path());
    let (queue, waiting) = mpsc::channel();
    store.queue = queue;
    store.picks.insert("org.example.a".into());
    store.go(Page::Category("games"));
    store.picks.insert("org.example.z".into());
    store.query = "alp".into();
    for width in [520.0, 900.0] {
        frame(&context, &mut store, width, Vec::new());
    }
    store.review();
    let text = words(&context, &mut store);
    assert!(
        text.contains("Install 2 apps?") && text.contains("Alpha") && text.contains("Zed"),
        "{text}"
    );
    assert!(
        text.contains("Publisher: Example") && text.contains("https://example.org/a.ewz"),
        "{text}"
    );
    assert!(waiting.try_recv().is_err());
    let review = store.dialog.take().unwrap();
    store.agree(review);
    assert_eq!(store.page, Page::Queue);
    assert_eq!(store.rows(), ["org.example.a", "org.example.z"]);
    assert!(store.picks.is_empty());
    let first = change(waiting.try_recv().unwrap());
    let second = change(waiting.try_recv().unwrap());
    assert_eq!(first.id, "org.example.a");
    assert_eq!(second.id, "org.example.z");
    assert!(waiting.try_recv().is_err());
    for task in [&first, &second] {
        assert!(matches!(task.action, Action::Install { replace: None, .. }));
    }
    finished(
        &store,
        &first.id,
        &first.control,
        Err(Failure::Message("Download failed.".into())),
    );
    store.poll(&context);
    assert_eq!(store.state(&second.id), State::Busy);
    assert_eq!(store.errors[&first.id], "Download failed.");
    assert!(words(&context, &mut store).contains("1 failed"));
    store.cancel(&second.id);
    assert!(second.control.cancel.load(Ordering::Relaxed));
}

#[test]
fn batch_approval_never_switches_a_package_or_turns_into_an_update() {
    let folder = tempfile::tempdir().unwrap();
    let (_, mut store) = store(folder.path());
    store.picks = ["org.example.a", "org.example.z", "org.example.other"]
        .map(str::to_owned)
        .into();
    store.review();
    let Some(Dialog::Batch(apps)) = store.dialog.take() else {
        panic!("no review")
    };
    assert_eq!(apps.len(), 2);
    assert!(store.can_enqueue(&apps));
    let previous = store.apps.clone();
    store.apps[0].packages[0].sha256 = "e".repeat(64);
    store.agree(Dialog::Batch(apps.clone()));
    assert!(store.tasks.is_empty());
    store.apps = previous;
    store.installed = [installed("org.example.z", "1.0.0", None)].into();
    assert_eq!(store.state("org.example.z"), State::Update);
    store.agree(Dialog::Batch(apps));
    assert!(store.tasks.is_empty());
}

#[test]
fn clicking_the_check_box_keeps_the_list_open_and_toggles_the_selection() {
    let folder = tempfile::tempdir().unwrap();
    let (context, mut store) = store(folder.path());
    let id = "org.example.a";
    let row = egui::Id::new(("storewiz-row", id));
    for chosen in [true, false] {
        for _ in 0..3 {
            frame(&context, &mut store, 520.0, Vec::new());
        }
        let rect = context.read_response(row).unwrap().rect;
        let pos = pos2(rect.left() + 24.0, rect.center().y);
        for pressed in [true, false] {
            let click = Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(
                &context,
                &mut store,
                520.0,
                vec![Event::PointerMoved(pos), click],
            );
        }
        assert_eq!(store.picks.contains(id), chosen);
        assert!(store.shown.is_none());
        assert!(store.dialog.is_none());
        assert!(store.tasks.is_empty());
    }
}
