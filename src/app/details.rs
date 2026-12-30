//! Everything about one app.

use eframe::egui::{self, Rect, RichText, Sense, Ui, vec2};
use wiz_base::size::size;
use wiz_ui::{Button, Icon, Notice};

use super::{Dialog, State, Store, parts};

impl Store {
    pub(super) fn details(&mut self, ui: &mut Ui, id: &str) {
        if ui.add(Button::quiet(Icon::Back, "Back")).clicked() {
            self.shown = None;
            self.focus_row = true;
            return;
        }
        if self.app(id).is_none() && !self.installed.contains_key(id) {
            // It was just removed, or its library is gone.
            self.shown = None;
            return;
        }
        ui.add_space(8.0);
        egui::ScrollArea::vertical()
            .id_salt(("storewiz-details", id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(640.0));
                self.about(ui, id);
            });
    }

    fn about(&mut self, ui: &mut Ui, id: &str) {
        let app = self.app(id).cloned();
        let name = self.name(id);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
            let texture = self.icon(id);
            parts::icon(
                ui,
                Rect::from_min_size(rect.min, rect.size()),
                texture.as_ref(),
            );
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.add_space(6.0);
                parts::one_line(ui, parts::heading_text(ui, &name));
                let summary = app
                    .as_ref()
                    .map_or("Not in your libraries.", |a| &a.summary);
                ui.add(egui::Label::new(parts::muted(ui, summary)).wrap());
            });
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            self.action(ui, id, true);
            let free = !matches!(self.state(id), State::Busy);
            if free
                && self.inventory_ready()
                && self.installed.contains_key(id)
                && ui.add(Button::secondary(Icon::Trash, "Remove")).clicked()
            {
                self.dialog = Some(Dialog::Remove(id.to_owned()));
            }
        });
        if let Some((_, control)) = self.tasks.get(id) {
            let (line, part) = parts::progress(control, self.package(id).map(|p| p.size));
            ui.label(parts::muted(ui, &line));
            if let Some(part) = part {
                let width = ui.available_width().min(360.0);
                let (bar, _) = ui.allocate_exact_size(vec2(width, 4.0), Sense::hover());
                parts::bar(ui, bar, part);
            }
        }
        if let Some(problem) = &self.list_problem {
            Notice::warning(problem).show(ui);
        }
        if let Some(error) = self.errors.get(id) {
            Notice::warning(error).show(ui);
        }
        let installed = self.installed.get(id).map(|a| a.info.version.clone());
        let Some(app) = app else {
            ui.add_space(12.0);
            facts(ui, |ui| {
                fact(ui, "Installed version", installed.as_deref().unwrap_or(""));
                fact(ui, "ID", id);
            });
            return;
        };
        let package = app.package(&self.target).cloned();
        if package.is_none() {
            let text = format!(
                "There is no build for this computer. It is for {}.",
                app.computers()
            );
            Notice::warning(&text).show(ui);
        }
        if self.old(&app) {
            let text = "This list is more than 7 days old, so nothing is installed from it. Press Refresh.";
            Notice::warning(text).show(ui);
        }
        ui.add_space(12.0);
        ui.add(egui::Label::new(&app.description).wrap());
        ui.add_space(16.0);
        facts(ui, |ui| {
            fact(ui, "Version", &app.version.to_string());
            if let Some(installed) = &installed {
                fact(ui, "Installed version", installed);
            }
            fact(ui, "Released", &app.released);
            if let Some(stars) = app.stars {
                fact(ui, "GitHub stars", &stars.to_string());
            }
            if let Some(package) = &package {
                fact(ui, "Download size", &size(package.size));
            }
            fact(ui, "Computers", &app.computers());
            fact(ui, "License", &app.license);
            fact(ui, "Publisher", &app.publisher);
            fact(ui, "Library", &format!("{} ({})", app.from, app.library));
            link(ui, "Web page", &app.homepage);
            link(ui, "Source code", &app.source);
            if let Some(package) = &package {
                fact(ui, "Downloaded from", &package.url);
                ui.label(parts::muted(ui, "SHA-256"));
                ui.add(egui::Label::new(RichText::new(&package.sha256).monospace()).wrap());
                ui.end_row();
            }
        });
    }
}

/// A table of names and values. Long values wrap.
fn facts(ui: &mut Ui, rows: impl FnOnce(&mut Ui)) {
    let names = 120.0;
    let width = (ui.available_width() - names - 16.0).max(160.0);
    egui::Grid::new("storewiz-facts")
        .num_columns(2)
        .min_col_width(names)
        .max_col_width(width)
        .spacing(vec2(16.0, 8.0))
        .show(ui, rows);
}

fn fact(ui: &mut Ui, name: &str, value: &str) {
    ui.label(parts::muted(ui, name));
    ui.add(egui::Label::new(value).wrap());
    ui.end_row();
}

fn link(ui: &mut Ui, name: &str, url: &str) {
    ui.label(parts::muted(ui, name));
    let shown = url.trim_start_matches("https://").trim_end_matches('/');
    ui.add(egui::Hyperlink::from_label_and_url(shown, url).open_in_new_tab(true))
        .on_hover_text(url);
    ui.end_row();
}
