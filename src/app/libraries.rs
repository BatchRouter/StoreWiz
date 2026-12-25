//! The page where libraries are added and removed.

use eframe::egui::{self, Frame, Key, Margin, Ui, WidgetInfo, WidgetType};
use wiz_ui::{Button, Icon};

use super::{Store, parts};
use crate::settings::STANDARD_LIBRARY;

impl Store {
    pub(super) fn libraries(&mut self, ui: &mut Ui) {
        self.search_field(ui);
        ui.add_space(8.0);
        parts::heading(ui, "Libraries");
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("storewiz-libraries")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(parts::muted(
                        ui,
                        "A library is a list of apps. Its keeper chooses what is in it, so add only libraries you trust. When two list the same app, the upper one counts. An installed app gets its updates only from the library it came from.",
                    ))
                    .wrap(),
                );
                ui.add_space(8.0);
                let mut remove = None;
                for url in &self.addresses {
                    if self.library_card(ui, url) {
                        remove = Some(url.clone());
                    }
                    ui.add_space(4.0);
                }
                if let Some(url) = remove {
                    self.remove_library(&url);
                }
                ui.add_space(12.0);
                ui.label("Add a library");
                let field = wiz_ui::text_edit(ui, &mut self.typed_address)
                    .hint_text("https://example.org/library/index.json")
                    .desired_width(f32::INFINITY);
                let response = ui.add(field);
                response.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "Address of a library")
                });
                let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.add(Button::secondary(Icon::Plus, "Add library")).clicked() || enter {
                        self.add_library();
                    }
                    if !self.addresses.iter().any(|url| url == STANDARD_LIBRARY)
                        && ui
                            .add(Button::quiet(Icon::Recovery, "Add the standard library"))
                            .clicked()
                    {
                        self.restore_library();
                    }
                });
                if let Some(problem) = &self.address_problem {
                    parts::warning(ui, problem);
                }
            });
    }

    /// Returns whether Remove was pressed.
    fn library_card(&self, ui: &mut Ui, url: &str) -> bool {
        let palette = wiz_ui::palette(ui.ctx());
        let fetched = self.fetched.get(url);
        let library = fetched.and_then(|f| f.library.as_ref());
        let name = library.map_or("Library", |l| l.name.as_str());
        let status = if self.loading.contains(url) {
            "Reading.".to_owned()
        } else if let Some(library) = library {
            let count = library.apps.len();
            let mut text = format!("{count} app{}.", if count == 1 { "" } else { "s" });
            if library.skipped > 0 {
                text += &format!(" {} left out because of mistakes.", library.skipped);
            }
            if library.reserved > 0 {
                text += &format!(
                    " {} left out because only the standard library may list BatchRouter's apps.",
                    library.reserved
                );
            }
            text
        } else {
            "Nothing read yet.".to_owned()
        };
        Frame::new()
            .fill(palette.surface)
            .corner_radius(8)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut remove = false;
                ui.horizontal(|ui| {
                    ui.label(parts::strong(ui, name));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let response = ui.add(Button::quiet(Icon::Trash, "Remove"));
                        let spoken = format!("Remove the library {url}");
                        response
                            .widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &spoken));
                        remove = response.clicked();
                    });
                });
                ui.add(egui::Label::new(parts::muted(ui, url)).wrap());
                ui.add(egui::Label::new(parts::muted(ui, &status)).wrap());
                if let Some(note) = fetched.and_then(|f| f.note.as_ref()) {
                    parts::warning(ui, note);
                }
                remove
            })
            .inner
    }
}
