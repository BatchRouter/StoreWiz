//! The window's state and what a click does.

mod batch;
mod details;
mod libraries;
mod list;
mod parts;
#[cfg(test)]
mod tests;
mod view;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, atomic::Ordering, mpsc};

use eframe::egui::{self, TextureHandle};

use crate::exewiz::{Ewiz, Installed};
use crate::jobs::{
    self, Action, Control, Fetched, Job, Kept, Message, Sender, Stage, Task, Versions,
};
use crate::library::{self, App, Package};
use crate::net::Failure;
use crate::settings::{self, Folders, Origin, Origins, STANDARD_LIBRARY};
use crate::setup;

/// StoreWiz's own id in the library, and where its releases are.
const OWN: &str = "com.batchrouter.storewiz";
const PAGE: &str = "https://github.com/BatchRouter/StoreWiz/releases/latest";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Discover,
    Category(&'static str),
    Queue,
    Installed,
    Updates,
    Libraries,
}

/// A question that is waiting for an answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    Install(String),
    /// Immutable snapshot of the apps and sources shown for approval.
    Batch(Arc<[App]>),
    /// Updates that remove the old copy first.
    Update(Vec<String>),
    /// An update from a library that the installed copy did not come from.
    Switch(String),
    Remove(String),
}

/// What the main button of an app does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Busy,
    /// There is no confirmed inventory to act on yet.
    Checking,
    Update,
    Open,
    Install,
    /// The list it is in was fetched too long ago.
    Old,
    /// There is no build for this computer.
    Elsewhere,
}

/// Whether ExeWiz is here.
#[derive(Debug, PartialEq)]
pub enum Engine {
    Looking,
    Missing,
    Here,
}

pub struct Store {
    folders: Folders,
    local: bool,
    target: String,
    find: fn() -> Option<Ewiz>,
    sender: Sender,
    events: mpsc::Receiver<Message>,
    queue: mpsc::Sender<Job>,

    pub addresses: Vec<String>,
    fetched: HashMap<String, Fetched>,
    /// Counts refreshes, so that a late answer to an old one is dropped.
    run: u64,
    loading: HashSet<String>,
    pub apps: Vec<App>,

    engine: Engine,
    ewiz: Option<Ewiz>,
    /// StoreWiz sets up a missing ExeWiz once by itself, then only when asked.
    set_up: bool,
    versions: Option<Versions>,
    pub installed: HashMap<String, Installed>,
    scanning: bool,
    /// Which library each app came from.
    origins: Origins,
    list_problem: Option<String>,
    /// Old versions of apps that are missing after an update.
    kept: Vec<Kept>,

    /// Picks survive a search or a change of category.
    picks: HashSet<String>,
    /// Apps confirmed together, in the order sent to the installer.
    batch: Vec<String>,
    tasks: HashMap<String, (Action, Arc<Control>)>,
    /// The person closed the window while ExeWiz was halfway.
    closing: bool,
    errors: HashMap<String, String>,
    /// The icons on the screen, by their SHA-256. `None` while loading, or when
    /// the icon could not be read.
    icons: HashMap<String, Option<TextureHandle>>,
    /// What this frame shows an icon of.
    wanted: HashMap<String, library::Icon>,
    /// One thread at a time reads icons.
    reading_icons: bool,

    pub page: Page,
    /// The app whose details are shown.
    pub shown: Option<String>,
    pub query: String,
    selected: usize,
    /// Give the selected row the keyboard in the next frame.
    focus_row: bool,
    focus_search: bool,
    pub dialog: Option<Dialog>,
    typed_address: String,
    address_problem: Option<String>,
}

impl Store {
    pub fn start(
        context: egui::Context,
        folders: Folders,
        local: bool,
        find: fn() -> Option<Ewiz>,
    ) -> Self {
        let (send, events) = mpsc::channel();
        let sender = Sender { send, context };
        let queue = sender.queue(find, folders.cache.clone(), local);
        let addresses = settings::load(&folders.config, local);
        let origins = settings::origins(&folders.config);
        let mut store = Self {
            folders,
            local,
            target: library::current_target(),
            find,
            sender,
            events,
            queue,
            addresses,
            fetched: HashMap::new(),
            run: 0,
            loading: HashSet::new(),
            apps: Vec::new(),
            engine: Engine::Looking,
            ewiz: None,
            set_up: false,
            versions: None,
            installed: HashMap::new(),
            scanning: false,
            origins,
            list_problem: None,
            kept: Vec::new(),
            picks: HashSet::new(),
            batch: Vec::new(),
            tasks: HashMap::new(),
            closing: false,
            errors: HashMap::new(),
            icons: HashMap::new(),
            wanted: HashMap::new(),
            reading_icons: false,
            page: Page::Discover,
            shown: None,
            query: String::new(),
            selected: 0,
            focus_row: false,
            focus_search: false,
            dialog: None,
            typed_address: String::new(),
            address_problem: None,
        };
        store.refresh();
        store
    }

    /// StoreWiz goes to the network by itself when it opens and on Refresh, and
    /// once to get a missing ExeWiz.
    pub fn refresh(&mut self) {
        self.run += 1;
        self.loading = self.addresses.iter().cloned().collect();
        self.icons.retain(|_, texture| texture.is_some());
        let (run, local) = (self.run, self.local);
        for url in self.addresses.clone() {
            let cache = self.folders.cache.clone();
            self.sender.spawn(move |sender| {
                let fetched = jobs::read_library(&cache, &url, local);
                sender.post(Message::Library { run, url, fetched });
            });
        }
        self.ask_installed();
        self.ask_versions();
    }

    fn ask_versions(&self) {
        let (find, local) = (self.find, self.local);
        self.sender.spawn(move |sender| {
            if let Some(ewiz) = find() {
                sender.post(Message::Engine(jobs::versions(&ewiz, local)));
            }
        });
    }

    pub fn inventory_pending(&self) -> bool {
        self.scanning
    }

    pub fn inventory_ready(&self) -> bool {
        !self.scanning && self.engine == Engine::Here && self.list_problem.is_none()
    }

    fn ask_installed(&mut self) {
        // Every queued change already ends with a fresh inventory.
        if self.scanning || !self.tasks.is_empty() {
            return;
        }
        self.scanning = self.queue.send(Job::Refresh).is_ok();
        self.list_problem = (!self.scanning)
            .then(|| "Could not check installed apps. Restart StoreWiz and try again.".into());
    }

    fn poll(&mut self, context: &egui::Context) {
        while let Ok(message) = self.events.try_recv() {
            match message {
                Message::Library { run, url, fetched } => {
                    if run == self.run {
                        self.loading.remove(&url);
                        self.fetched.insert(url, fetched);
                        self.join();
                    }
                }
                Message::IconsRead => self.reading_icons = false,
                // It has left the screen.
                Message::Icon { sha256, .. } if !self.icons.contains_key(&sha256) => {}
                Message::Icon { sha256, picture } => {
                    let texture = picture.map(|picture| {
                        let image =
                            egui::ColorImage::from_rgba_unmultiplied(picture.size, &picture.rgba);
                        context.load_texture(&sha256, image, egui::TextureOptions::LINEAR)
                    });
                    self.icons.insert(sha256, texture);
                }
                Message::Installed {
                    list,
                    ewiz,
                    refresh,
                } => {
                    if self.scanning && !refresh {
                        // A cancelled task was still in the worker's queue.
                        // The refresh that follows it owns the next result.
                        continue;
                    }
                    if refresh {
                        self.scanning = false;
                    }
                    self.engine = if ewiz.is_some() {
                        Engine::Here
                    } else {
                        Engine::Missing
                    };
                    self.ewiz = ewiz;
                    match list {
                        Some(Ok(list)) => {
                            self.list_problem = None;
                            self.installed = list
                                .into_iter()
                                .map(|app| (app.info.id.clone(), app))
                                .collect();
                            self.join();
                        }
                        Some(Err(problem)) => self.list_problem = Some(problem),
                        None => {
                            self.list_problem = None;
                            self.installed.clear();
                            if !std::mem::replace(&mut self.set_up, true) {
                                self.get_engine();
                            }
                        }
                    }
                }
                Message::Kept(kept) => self.kept = kept,
                Message::Engine(versions) => self.versions = versions,
                Message::Finished {
                    id,
                    control,
                    result,
                } => {
                    let current = self.tasks.get(&id);
                    if current.is_some_and(|(_, known)| Arc::ptr_eq(known, &control))
                        && let Some((action, _)) = self.tasks.remove(&id)
                        && result.is_ok()
                    {
                        self.note_origin(&id, action);
                    }
                    if id == setup::ID {
                        self.versions = None;
                        self.ask_versions();
                    }
                    if let Err(Failure::Message(message)) = result {
                        // Stay open, so that the person reads why.
                        self.closing = false;
                        self.errors.insert(id, message);
                    }
                }
                Message::Opened { id, result } => {
                    if let Err(message) = result {
                        self.errors.insert(id, message);
                    }
                }
            }
        }
    }

    fn note_origin(&mut self, id: &str, action: Action) {
        let origin = match action {
            Action::Install { version, from, .. } => Some(Origin {
                library: from,
                version: version.to_string(),
            }),
            Action::Remove => None,
            // A put-back copy is the one the note is about.
            Action::Restore(_) | Action::Engine => return,
        };
        self.origins = settings::note_origin(&self.folders.config, id, origin);
        self.join();
    }

    /// The library that the installed copy of an app came from, if that is known.
    fn origin(&self, id: &str) -> Option<&str> {
        let installed = &self.installed.get(id)?.info.version;
        self.origins
            .get(id)
            .filter(|origin| origin.version == *installed)
            .map(|origin| origin.library.as_str())
    }

    /// Whether `app` is installed and nothing says that it came from this library.
    /// A copy without a note counts as one from the standard library.
    fn switches(&self, app: &App) -> bool {
        self.installed.contains_key(&app.id)
            && self.origin(&app.id).is_none()
            && app.from != STANDARD_LIBRARY
    }

    fn switches_library(&self, id: &str) -> bool {
        self.app(id).is_some_and(|app| self.switches(app))
    }

    /// Whether the standard library is in the list, but what it has is not known.
    fn standard_unread(&self) -> bool {
        let read = |url| self.fetched.get(url).is_some_and(|f| f.library.is_some());
        self.addresses
            .iter()
            .any(|url| url == STANDARD_LIBRARY && !read(url))
    }

    /// Puts the libraries together in the order of the list. An installed app is
    /// taken only from the library it came from.
    fn join(&mut self) {
        self.apps = library::join(
            self.addresses
                .iter()
                .filter_map(|url| self.fetched.get(url)?.library.as_ref()),
            |app| match self.origin(&app.id) {
                Some(from) => (app.from == from).then_some(true),
                None => Some(app.from == STANDARD_LIBRARY && self.installed.contains_key(&app.id)),
            },
        );
        if self.inventory_ready() && !self.picks.is_empty() {
            let picks = std::mem::take(&mut self.picks);
            self.picks = picks
                .into_iter()
                .filter(|id| self.state(id) == State::Install)
                .collect();
        }
        if let Page::Category(category) = self.page
            && !self.has_category(category)
        {
            self.page = Page::Discover;
        }
    }

    fn has_category(&self, category: &str) -> bool {
        self.apps
            .iter()
            .any(|app| self.offered(app) && app.categories.iter().any(|c| c == category))
    }

    pub fn app(&self, id: &str) -> Option<&App> {
        self.apps.iter().find(|app| app.id == id)
    }

    /// The app's name, also when no library lists it.
    fn name(&self, id: &str) -> String {
        if id == setup::ID {
            return "ExeWiz".to_owned();
        }
        self.app(id)
            .map(|app| app.name.clone())
            .or_else(|| {
                let info = &self.installed.get(id)?.info;
                (!info.name.is_empty()).then(|| info.name.clone())
            })
            .unwrap_or_else(|| id.to_owned())
    }

    /// The icon to draw now, if it is there already.
    fn icon(&mut self, id: &str) -> Option<TextureHandle> {
        let icon = self.app(id)?.icon.clone()?;
        let texture = self.icons.get(&icon.sha256).cloned().flatten();
        self.wanted.insert(icon.sha256.clone(), icon);
        texture
    }

    /// Asks for the icons this frame missed, and lets go of those that have left
    /// the screen. A library can list thousands.
    fn load_icons(&mut self) {
        let mut wanted = std::mem::take(&mut self.wanted);
        self.icons.retain(|sha256, _| wanted.contains_key(sha256));
        wanted.retain(|sha256, _| !self.icons.contains_key(sha256));
        if self.reading_icons || wanted.is_empty() {
            return;
        }
        self.reading_icons = true;
        self.icons
            .extend(wanted.keys().map(|sha256| (sha256.clone(), None)));
        let (cache, local) = (self.folders.cache.clone(), self.local);
        self.sender.spawn(move |sender| {
            for (sha256, icon) in wanted {
                let picture = jobs::read_icon(&cache, &icon, local);
                sender.post(Message::Icon { sha256, picture });
            }
            sender.post(Message::IconsRead);
        });
    }

    fn package(&self, id: &str) -> Option<&Package> {
        self.app(id)?.package(&self.target)
    }

    pub fn state(&self, id: &str) -> State {
        if self.tasks.contains_key(id) {
            return State::Busy;
        }
        if !self.inventory_ready() {
            return if self.inventory_pending() && self.installed.contains_key(id) {
                State::Open
            } else {
                State::Checking
            };
        }
        if id == setup::ID {
            return State::Update;
        }
        let app = self.app(id);
        if self.installed.contains_key(id) {
            return if app.is_some_and(|app| self.updatable(app)) {
                State::Update
            } else {
                State::Open
            };
        }
        match app {
            Some(app) if app.package(&self.target).is_none() => State::Elsewhere,
            Some(app) if self.old(app) => State::Old,
            Some(_) => State::Install,
            None => State::Elsewhere,
        }
    }

    /// Whether the list with this app is too old to install from.
    fn old(&self, app: &App) -> bool {
        self.fetched.get(&app.from).is_none_or(Fetched::old)
    }

    /// Whether this entry is an update that can be installed now.
    fn updatable(&self, app: &App) -> bool {
        self.installed
            .get(&app.id)
            .is_some_and(|installed| app.newer_than(&installed.info.version))
            && app.package(&self.target).is_some()
            && !self.old(app)
            // It can be an app of the standard library.
            && !(self.switches(app) && self.standard_unread())
    }

    /// A newer ExeWiz that StoreWiz can or cannot put in place.
    fn newer_engine(&self, replaceable: bool) -> Option<&Versions> {
        self.versions.as_ref().filter(|versions| {
            versions.newest.cmp_precedence(&versions.here).is_gt()
                && versions.replaceable == replaceable
        })
    }

    /// StoreWiz is not offered to itself, unless ExeWiz keeps this copy.
    fn offered(&self, app: &App) -> bool {
        app.id != OWN || self.installed.contains_key(OWN)
    }

    /// Newer programs that StoreWiz cannot put in place: their name, the newest
    /// version, the one that is here, and where to get it.
    pub fn elsewhere(&self) -> Vec<(&'static str, String, String, &'static str)> {
        if !self.inventory_ready() {
            return Vec::new();
        }
        let engine = self.newer_engine(false).map(|versions| {
            let (newest, here) = (versions.newest.to_string(), versions.here.to_string());
            ("ExeWiz", newest, here, setup::PAGE)
        });
        let here = env!("CARGO_PKG_VERSION");
        let store = self
            .app(OWN)
            .filter(|app| !self.offered(app) && app.newer_than(here))
            .map(|app| (crate::NAME, app.version.to_string(), here.to_owned(), PAGE));
        store.into_iter().chain(engine).collect()
    }

    pub fn updates(&self) -> Vec<String> {
        if !self.inventory_ready() {
            return Vec::new();
        }
        let engine = self.newer_engine(true).map(|_| setup::ID.to_owned());
        let apps = self
            .apps
            .iter()
            .filter(|app| self.updatable(app))
            .map(|app| app.id.clone());
        engine.into_iter().chain(apps).collect()
    }

    /// The ids on the page, in the order they are listed.
    pub fn rows(&self) -> Vec<String> {
        let ids = |wanted: &dyn Fn(&App) -> bool| {
            self.apps
                .iter()
                .filter(|app| self.offered(app) && wanted(app))
                .map(|app| app.id.clone())
                .collect::<Vec<_>>()
        };
        if !self.query.trim().is_empty() {
            let mut found: Vec<(u8, usize)> = self
                .apps
                .iter()
                .enumerate()
                .filter(|(_, app)| self.offered(app))
                .filter_map(|(at, app)| Some((library::rank(app, &self.query)?, at)))
                .collect();
            found.sort();
            return found
                .into_iter()
                .map(|(_, at)| self.apps[at].id.clone())
                .collect();
        }
        match self.page {
            Page::Discover => ids(&|_| true),
            Page::Queue => self.batch.clone(),
            Page::Category(category) => ids(&|app| app.categories.iter().any(|c| c == category)),
            Page::Installed => {
                let mut list: Vec<String> = self.installed.keys().cloned().collect();
                list.sort_by_cached_key(|id| (self.name(id).to_lowercase(), id.clone()));
                list
            }
            Page::Updates => self.updates(),
            Page::Libraries => Vec::new(),
        }
    }

    pub fn go(&mut self, page: Page) {
        self.page = page;
        self.shown = None;
        self.query.clear();
        self.selected = 0;
    }

    /// The main button.
    pub fn press(&mut self, id: &str) {
        match self.state(id) {
            State::Install => self.dialog = Some(Dialog::Install(id.to_owned())),
            State::Update => self.update(vec![id.to_owned()]),
            State::Open => self.open(id),
            State::Busy | State::Checking | State::Old | State::Elsewhere => {}
        }
    }

    fn unsigned(&self, id: &str) -> bool {
        self.installed
            .get(id)
            .is_some_and(|app| app.info.signer.is_none())
    }

    /// Who publishes each unsigned app of an update and where it comes from.
    fn sources(&self, ids: &[String]) -> Vec<String> {
        let mut lines = Vec::new();
        for id in ids.iter().filter(|id| self.unsigned(id)) {
            let (Some(app), Some(package)) = (self.app(id), self.package(id)) else {
                continue;
            };
            if ids.len() > 1 {
                lines.push(app.name.clone());
            }
            lines.extend(parts::source(app, package));
        }
        lines
    }

    /// Updates that have to remove the old copy are asked about first.
    pub fn update(&mut self, ids: Vec<String>) {
        if !self.inventory_ready() {
            return;
        }
        if let [id] = ids.as_slice()
            && self.switches_library(id)
        {
            self.dialog = Some(Dialog::Switch(id.clone()));
        } else if ids.iter().any(|id| self.unsigned(id)) {
            self.dialog = Some(Dialog::Update(ids));
        } else {
            for id in ids {
                self.install(&id);
            }
        }
    }

    /// Carries out what the person agreed to.
    pub fn agree(&mut self, dialog: Dialog) {
        if !self.inventory_ready() {
            return;
        }
        match dialog {
            Dialog::Install(id) if self.state(&id) == State::Install => self.install(&id),
            Dialog::Switch(id)
                if self.state(&id) == State::Update && self.switches_library(&id) =>
            {
                self.install(&id);
            }
            Dialog::Batch(apps) => self.enqueue(&apps),
            Dialog::Update(ids) => {
                for id in ids {
                    // This needs a question of its own.
                    if self.state(&id) == State::Update && !self.switches_library(&id) {
                        self.install(&id);
                    }
                }
            }
            Dialog::Remove(id) if self.installed.contains_key(&id) => {
                self.start_task(&id, Action::Remove);
            }
            Dialog::Install(_) | Dialog::Switch(_) | Dialog::Remove(_) => {}
        }
    }

    /// Sets up ExeWiz, or updates it.
    fn get_engine(&mut self) {
        self.start_task(setup::ID, Action::Engine);
    }

    fn install(&mut self, id: &str) {
        if id == setup::ID {
            return self.get_engine();
        }
        // Things can have changed since the question came up.
        if !matches!(self.state(id), State::Install | State::Update) {
            return;
        }
        let Some(app) = self.app(id) else { return };
        let Some(package) = app.package(&self.target) else {
            return;
        };
        let action = Action::Install {
            package: package.clone(),
            version: app.version.clone(),
            from: app.from.clone(),
            replace: self.installed.get(id).cloned(),
        };
        self.start_task(id, action);
    }

    fn start_task(&mut self, id: &str, action: Action) {
        let setup = matches!(action, Action::Engine) && self.engine == Engine::Missing;
        if self.tasks.contains_key(id) || !(setup || self.inventory_ready()) {
            return;
        }
        self.errors.remove(id);
        let control = Arc::new(Control::default());
        let task = Task {
            id: id.to_owned(),
            action: action.clone(),
            control: control.clone(),
        };
        if self.queue.send(Job::Change(Box::new(task))).is_ok() {
            self.picks.remove(id);
            self.tasks.insert(id.to_owned(), (action, control));
        }
    }

    pub fn cancel(&mut self, id: &str) {
        if let Some((_, control)) = self.tasks.get(id) {
            control.cancel.store(true, Ordering::Relaxed);
            // A task that has not started yet leaves the list at once.
            if control.stage() == Stage::Waiting {
                self.tasks.remove(id);
            }
        }
    }

    /// Whether ExeWiz is installing or removing. Ending StoreWiz then could
    /// leave an app removed and nothing put in its place.
    fn halfway(&self) -> bool {
        self.tasks.values().any(|(_, control)| {
            matches!(
                control.stage(),
                Stage::Installing | Stage::Removing | Stage::Paused
            )
        })
    }

    /// Holds a close request back until the running step ends.
    fn guard_close(&mut self, context: &egui::Context) {
        let asked = context.input(|input| input.viewport().close_requested());
        if asked && self.halfway() {
            context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing = true;
            let waiting: Vec<String> = self
                .tasks
                .iter()
                .filter(|(_, (_, control))| control.stage() == Stage::Waiting)
                .map(|(id, _)| id.clone())
                .collect();
            for id in waiting {
                self.cancel(&id);
            }
        } else if self.closing && !self.halfway() {
            context.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Whether an update has removed an app and not installed it again yet.
    fn gap(&self) -> bool {
        self.tasks
            .values()
            .any(|(_, control)| control.gap.load(Ordering::Relaxed))
    }

    fn open(&mut self, id: &str) {
        if self.gap() {
            return;
        }
        let (Some(ewiz), Some(app)) = (self.ewiz.clone(), self.installed.get(id)) else {
            return;
        };
        self.errors.remove(id);
        let (id, path) = (id.to_owned(), app.path.clone());
        self.sender.spawn(move |sender| {
            let result = ewiz.open(&path);
            sender.post(Message::Opened { id, result });
        });
    }

    pub fn add_library(&mut self) {
        match settings::add(&mut self.addresses, &self.typed_address, self.local) {
            Ok(()) => {
                self.typed_address.clear();
                self.address_problem = settings::save(&self.folders.config, &self.addresses).err();
                self.refresh();
            }
            Err(problem) => self.address_problem = Some(problem),
        }
    }

    pub fn remove_library(&mut self, url: &str) {
        self.addresses.retain(|known| known != url);
        self.address_problem = settings::save(&self.folders.config, &self.addresses).err();
        self.fetched.remove(url);
        self.loading.remove(url);
        self.join();
    }

    pub fn restore_library(&mut self) {
        self.addresses.insert(0, STANDARD_LIBRARY.to_owned());
        self.address_problem = settings::save(&self.folders.config, &self.addresses).err();
        self.refresh();
    }
}

impl eframe::App for Store {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll(ui.ctx());
        self.guard_close(ui.ctx());
        self.render(ui);
    }
}
