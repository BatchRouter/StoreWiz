//! Small pieces the pages share, and the questions.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Color32, Rect, RichText, TextureHandle, Ui, pos2};
use wiz_base::size::size;
use wiz_ui::{Icon, fonts, icons};

use super::{Dialog, Store};
use crate::jobs::{Control, Stage};
use crate::library::{App, Package};
use crate::settings::STANDARD_LIBRARY;

pub fn muted(ui: &Ui, text: &str) -> RichText {
    RichText::new(text).color(wiz_ui::palette(ui.ctx()).muted)
}

pub fn strong(ui: &Ui, text: &str) -> RichText {
    fonts::weight(ui.ctx(), text, fonts::LABEL)
}

pub fn heading_text(ui: &Ui, text: &str) -> RichText {
    fonts::heading(ui.ctx(), text).size(20.0)
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(heading_text(ui, text));
}

/// One line, cut with an ellipsis when there is not room for it.
pub fn one_line(ui: &mut Ui, text: RichText) {
    ui.add(egui::Label::new(text).truncate());
}

/// The app's icon, or a plain sign while there is none.
pub fn icon(ui: &Ui, rect: Rect, texture: Option<&TextureHandle>) {
    if let Some(texture) = texture {
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter()
            .image(texture.id(), rect, whole, Color32::WHITE);
    } else {
        let color = wiz_ui::palette(ui.ctx()).muted;
        icons::paint(
            ui.painter(),
            rect.shrink(8.0),
            Icon::Application,
            color,
            color,
        );
    }
}

pub fn bar(ui: &Ui, rect: Rect, part: f32) {
    let palette = wiz_ui::palette(ui.ctx());
    ui.painter().rect_filled(rect, 2, palette.line);
    let mut done = rect;
    done.set_width(rect.width() * part.clamp(0.0, 1.0));
    ui.painter().rect_filled(done, 2, palette.accent);
}

fn time(seconds: f64) -> String {
    let seconds = seconds.ceil() as u64;
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds.div_ceil(60)),
        _ => format!("{} h", seconds.div_ceil(3600)),
    }
}

/// Where a package comes from. The address of the library goes first, because its
/// keeper chooses the name.
pub fn source(app: &App, package: &Package) -> [String; 3] {
    [
        format!("Library: {} ({})", app.from, app.library),
        format!("Publisher: {}", app.publisher),
        format!("Downloaded from: {}", package.url),
    ]
}

/// What a task is doing, in words, and how far a download is.
pub fn progress(control: &Control, total: Option<u64>) -> (String, Option<f32>) {
    let words = match control.stage() {
        Stage::Waiting => "Waiting.",
        Stage::Checking => "Checking the file.",
        Stage::Installing => "Installing.",
        Stage::Removing => "Removing.",
        Stage::Paused => "Waiting for ExeWiz to finish something else.",
        Stage::Downloading => {
            let done = control.done.load(Ordering::Relaxed);
            return download(done, total.unwrap_or(0), control.seconds());
        }
    };
    (words.to_owned(), None)
}

pub fn download(done: u64, total: u64, seconds: f64) -> (String, Option<f32>) {
    if total == 0 {
        let text = match (done, seconds >= 1.0) {
            (0, _) => "Downloading.".to_owned(),
            (_, false) => size(done),
            (_, true) => format!(
                "{} · {}/s",
                size(done),
                size((done as f64 / seconds) as u64)
            ),
        };
        return (text, None);
    }
    let part = (done as f32 / total as f32).min(1.0);
    let mut text = format!("{}%", (part * 100.0) as u32);
    if seconds >= 1.0 && done > 0 {
        let speed = done as f64 / seconds;
        let left = total.saturating_sub(done) as f64 / speed;
        text += &format!(" · {}/s · {} left", size(speed as u64), time(left));
    } else {
        text += &format!(" of {}", size(total));
    }
    (text, Some(part))
}

impl Store {
    pub(super) fn dialogs(&mut self, context: &egui::Context) {
        let Some(dialog) = self.dialog.clone() else {
            return;
        };
        let (title, yes, icon) = match &dialog {
            Dialog::Install(id) => (
                format!("Install {}?", self.name(id)),
                "Install",
                Icon::Extract,
            ),
            Dialog::Batch(apps) => (
                format!(
                    "Install {} {}?",
                    apps.len(),
                    if apps.len() == 1 { "app" } else { "apps" }
                ),
                "Install",
                Icon::Extract,
            ),
            Dialog::Update(ids) if ids.len() == 1 => (
                format!("Update {}?", self.name(&ids[0])),
                "Update",
                Icon::Refresh,
            ),
            Dialog::Switch(id) => (
                format!("Take {} from another library?", self.name(id)),
                "Update",
                Icon::Refresh,
            ),
            Dialog::Update(ids) => (
                format!("Update {} apps?", ids.len()),
                "Update",
                Icon::Refresh,
            ),
            Dialog::Remove(id) => (format!("Remove {}?", self.name(id)), "Remove", Icon::Trash),
        };
        let mut question = wiz_ui::Dialog::new(&title, "")
            .ready(self.inventory_ready())
            .yes(yes)
            .icon(icon)
            .width(400.0);
        if matches!(dialog, Dialog::Remove(_)) {
            question = question.danger();
        }
        if let Dialog::Batch(apps) = &dialog {
            question = question.ready(self.can_enqueue(apps));
        }
        let answer = question.show_with(context, |ui| {
            let say = |ui: &mut Ui, text: &str| {
                ui.add(egui::Label::new(text).wrap());
                ui.add_space(4.0);
            };
            if !self.inventory_ready() {
                if let Some(problem) = &self.list_problem {
                    wiz_ui::Notice::warning(problem).show(ui);
                } else {
                    say(ui, "Checking installed apps…");
                }
                return;
            }
            match &dialog {
                Dialog::Install(id) => {
                    if let (Some(app), Some(package)) = (self.app(id), self.package(id)) {
                        for line in source(app, package) {
                            say(ui, &line);
                        }
                        if app.from != STANDARD_LIBRARY && self.standard_unread() {
                            say(
                                ui,
                                "The standard library could not be read, so StoreWiz cannot tell whether it lists this app too.",
                            );
                        }
                        say(
                            ui,
                            "The program runs with your own rights, so it can do what you can do. Install it only if you trust the publisher.",
                        );
                    }
                }
                Dialog::Batch(apps) => {
                    if !self.can_enqueue(apps) {
                        wiz_ui::Notice::warning(
                            "The list changed. Cancel and review your selection again.",
                        )
                        .show(ui);
                    }
                    say(ui, "Each app runs with your own rights. Install only apps from publishers and libraries you trust.");
                    if self.standard_unread() && apps.iter().any(|app| app.from != STANDARD_LIBRARY) {
                        say(ui, "The standard library could not be read, so StoreWiz cannot tell whether it lists these apps too.");
                    }
                    for app in apps.iter() {
                        let Some(package) = app.package(&self.target) else { continue };
                        ui.separator();
                        ui.label(strong(ui, &format!("{}  ·  v{}  ·  {}", app.name, app.version, size(package.size))));
                        for line in source(app, package) {
                            say(ui, &line);
                        }
                    }
                }
                Dialog::Switch(id) => {
                    if let (Some(app), Some(package)) = (self.app(id), self.package(id)) {
                        say(
                            ui,
                            "StoreWiz does not know where the installed copy came from. If you go on, this update and all later ones come from this library.",
                        );
                        for line in source(app, package) {
                            say(ui, &line);
                        }
                        if self.unsigned(id) {
                            say(
                                ui,
                                "The old copy is removed and the new one installed. Your own files stay.",
                            );
                        }
                        say(ui, "Go on only if you trust the library and the publisher.");
                    }
                }
                Dialog::Update(ids) => {
                    say(
                        ui,
                        if ids.len() == 1 {
                            "This package is not signed, so ExeWiz cannot replace the copy in place. The old copy is removed and the new one installed. Your own files stay."
                        } else {
                            "Unsigned packages cannot be replaced in place by ExeWiz. Each old copy is removed and the new one installed. Your own files stay."
                        },
                    );
                    if ids.len() > 1 {
                        let names: Vec<_> = ids.iter().map(|id| self.name(id)).collect();
                        say(ui, &names.join(", "));
                    }
                    for line in self.sources(ids) {
                        say(ui, &line);
                    }
                }
                Dialog::Remove(_) => say(
                    ui,
                    "ExeWiz removes its copy and the menu entry. The app's own files stay.",
                ),
            }
        });
        if let Some(yes) = answer {
            self.dialog = None;
            if yes {
                self.agree(dialog);
            }
        }
    }
}
