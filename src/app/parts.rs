//! Small pieces the pages share, and the questions.

use std::sync::atomic::Ordering;

use eframe::egui::{
    self, Align, Color32, Layout, Rect, RichText, Sense, TextureHandle, Ui, UiBuilder, pos2, vec2,
};
use wiz_ui::{Button, Icon, fonts, icons};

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

/// A sentence about something that went wrong.
pub fn warning(ui: &mut Ui, text: &str) {
    sentence(ui, egui::Label::new(text).wrap());
}

/// The same on one line, for a row of the list.
pub fn short_warning(ui: &mut Ui, text: &str) {
    sentence(ui, egui::Label::new(text).truncate());
}

fn sentence(ui: &mut Ui, label: egui::Label) {
    let palette = wiz_ui::palette(ui.ctx());
    ui.horizontal(|ui| {
        icons::show(ui, Icon::Warning, 14.0, palette.accent);
        ui.add(label);
    });
}

/// Puts `contents` in the middle of what is left.
pub fn centered(ui: &mut Ui, width: f32, contents: impl FnOnce(&mut Ui)) {
    let space = ui.available_rect_before_wrap();
    let width = width.min(space.width());
    let area = Rect::from_min_max(
        pos2(
            space.center().x - width / 2.0,
            space.top() + space.height() * 0.25,
        ),
        pos2(space.center().x + width / 2.0, space.bottom()),
    );
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(area)
            .layout(Layout::top_down(Align::Center)),
    );
    contents(&mut child);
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

pub fn size(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1e6;
    if megabytes >= 1000.0 {
        format!("{:.1} GB", megabytes / 1000.0)
    } else if megabytes >= 10.0 {
        format!("{megabytes:.0} MB")
    } else if megabytes >= 0.1 {
        format!("{megabytes:.1} MB")
    } else {
        format!("{} KB", bytes.div_ceil(1000))
    }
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
        let mut answer = None;
        let width = (context.content_rect().width() - 64.0).min(400.0);
        let frame = egui::Frame::popup(&context.global_style()).inner_margin(20);
        let question = egui::Modal::new(egui::Id::new("storewiz-question")).frame(frame);
        let modal = question.show(context, |ui| {
            ui.set_width(width);
            let (title, yes, icon) = match &dialog {
                Dialog::Install(id) => (
                    format!("Install {}?", self.name(id)),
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
                Dialog::Remove(id) => (
                    format!("Remove {}?", self.name(id)),
                    "Remove",
                    Icon::Trash,
                ),
            };
            ui.add(egui::Label::new(heading_text(ui, &title)).wrap());
            ui.add_space(4.0);
            let say = |ui: &mut Ui, text: &str| {
                ui.add(egui::Label::new(text).wrap());
                ui.add_space(4.0);
            };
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
                    // A long list scrolls, so the buttons stay in the window.
                    let room = (ui.ctx().content_rect().height() - 300.0).max(80.0);
                    egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
                        for line in self.sources(ids) {
                            say(ui, &line);
                        }
                    });
                }
                Dialog::Remove(_) => say(
                    ui,
                    "ExeWiz removes its copy and the menu entry. The app's own files stay.",
                ),
            }
            ui.add_space(8.0);
            let (row, _) = ui.allocate_exact_size(vec2(width, wiz_ui::CONTROL_HEIGHT), Sense::hover());
            let mut buttons = ui.new_child(
                UiBuilder::new()
                    .max_rect(row)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            if buttons.add(Button::primary(icon, yes)).clicked() {
                answer = Some(true);
            }
            if buttons.add(Button::secondary(Icon::Close, "Cancel")).clicked() {
                answer = Some(false);
            }
        });
        if answer.is_none() && modal.should_close() {
            answer = Some(false);
        }
        if let Some(yes) = answer {
            self.dialog = None;
            if yes {
                self.agree(dialog);
            }
        }
    }
}
