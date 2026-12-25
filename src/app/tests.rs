use super::*;
use crate::library::tests::{entry, index};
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
    assert!(matches!(first, Message::Installed(None, None)));
    store.engine = Engine::Here;
    // No test downloads the real ExeWiz or an icon.
    store.set_up = true;
    store.reading_icons = true;
    store.apps = library::join(store.fetched.values().filter_map(|f| f.library.as_ref()));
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

fn installed(id: &str, version: &str, signer: Option<&str>) -> (String, Installed) {
    let app = serde_json::json!({
        "info": {"id": id, "name": id, "version": version, "signer": signer},
        "path": "/nowhere", "installed": true
    });
    (id.to_owned(), serde_json::from_value(app).unwrap())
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
fn words_for_sizes_and_progress() {
    assert_eq!(parts::size(500), "1 KB");
    assert_eq!(parts::size(1_500_000), "1.5 MB");
    assert_eq!(parts::size(76_436_728), "76 MB");
    assert_eq!(parts::size(3_000_000_000), "3.0 GB");
    assert_eq!(parts::download(0, 0, 9.0).0, "Downloading.");
    assert_eq!(parts::download(25, 100_000_000, 0.1).0, "0% of 100 MB");
    let (text, part) = parts::download(40_000_000, 100_000_000, 10.0);
    assert_eq!(text, "40% · 4.0 MB/s · 15 s left");
    assert_eq!(part, Some(0.4));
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
    let first = waiting.recv().unwrap();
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
