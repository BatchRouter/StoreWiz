//! The frame of the window: header, pages on the left, and the keyboard.

use eframe::egui::{self, Event, Frame, Id, Key, Margin, Modifiers, Ui, vec2};
use wiz_ui::{Button, Empty, Header, Icon, Notice, motion};

use super::{Engine, Page, Store, parts};
use crate::jobs::Stage;
use crate::library::CATEGORIES;
use crate::setup;

const NARROW: f32 = 660.0;

pub fn search_id() -> Id {
    Id::new("storewiz-search")
}

fn category_icon(key: &str) -> Icon {
    match key {
        "files" => Icon::Folder,
        "system" => Icon::Drive,
        "developer" => Icon::Code,
        "work" => Icon::Document,
        "internet" => Icon::Network,
        "media" => Icon::Video,
        "games" => Icon::Play,
        _ => Icon::File,
    }
}

impl Store {
    pub fn render(&mut self, ui: &mut Ui) {
        self.keyboard(ui.ctx());
        let palette = wiz_ui::palette(ui.ctx());
        Header::new(crate::PRODUCT)
            .window()
            .title(crate::NAME)
            .show_inside(ui, |bar| {
                bar.trailing(|ui| {
                    if ui
                        .add(Button::icon(Icon::Refresh, "Refresh (F5)"))
                        .clicked()
                    {
                        self.refresh();
                    }
                });
            });
        let frame = |fill, margin| Frame::new().fill(fill).inner_margin(Margin::same(margin));
        if self.closing {
            egui::Panel::bottom("storewiz-closing")
                .frame(frame(palette.bg, 10))
                .show_inside(ui, |ui| {
                    Notice::info("StoreWiz closes by itself when this step is done.").show(ui);
                });
        }
        if self.engine == Engine::Missing {
            egui::CentralPanel::default()
                .frame(frame(palette.panel, 24))
                .show_inside(ui, |ui| self.missing(ui));
            return;
        }
        if !self.picks.is_empty() {
            egui::Panel::bottom("storewiz-selection")
                .frame(frame(palette.surface, 10))
                .show_inside(ui, |ui| self.selection_bar(ui));
        }
        let narrow = ui.available_width() < NARROW;
        egui::Panel::left("storewiz-pages")
            .exact_size(if narrow { 144.0 } else { 188.0 })
            .resizable(false)
            .frame(frame(palette.bg, 10))
            .show_inside(ui, |ui| self.pages(ui));
        egui::CentralPanel::default()
            .frame(frame(palette.panel, if narrow { 12 } else { 20 }))
            .show_inside(ui, |ui| {
                let key = (format!("{:?}", self.page), self.shown.clone());
                let progress = motion::enter(ui.ctx(), "storewiz-page", key);
                motion::show(ui, progress, vec2(0.0, 6.0), |ui| {
                    match self.shown.clone() {
                        Some(id) => self.details(ui, &id),
                        None if self.page == Page::Libraries && self.query.is_empty() => {
                            self.libraries(ui)
                        }
                        None => self.listing(ui),
                    }
                });
            });
        self.dialogs(ui.ctx());
        self.load_icons();
    }

    /// ExeWiz is on its way, or did not arrive.
    fn missing(&mut self, ui: &mut Ui) {
        let running = self
            .tasks
            .get(setup::ID)
            .map(|(_, control)| (parts::progress(control, None).0, control.stage()));
        let problem = self.errors.get(setup::ID).cloned();
        let text = "StoreWiz installs and opens apps with ExeWiz.";
        if let Some((words, stage)) = running {
            let text = format!("{text}\n{words}");
            let mut empty = Empty::new(Icon::Extract, "Setting up ExeWiz", &text).loading();
            if stage == Stage::Downloading {
                empty = empty.button("Cancel");
            }
            if empty.show(ui).is_some_and(|button| button.clicked()) {
                self.cancel(setup::ID);
            }
            // With animations off nothing else draws again, and the words would stand still.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        if let Some(problem) = problem {
            Notice::warning(&problem).show(ui);
        }
        let empty = Empty::new(Icon::Extract, "ExeWiz is needed", text)
            .button("Download page")
            .main_button("Set up ExeWiz");
        let (set_up, page) = empty.show_buttons(ui);
        if set_up.is_some_and(|button| button.clicked()) {
            self.get_engine();
        }
        if page.is_some_and(|button| button.clicked()) {
            ui.ctx().open_url(egui::OpenUrl::new_tab(setup::PAGE));
        }
    }

    fn pages(&mut self, ui: &mut Ui) {
        let mut pages = vec![(Page::Discover, Icon::Grid, "Discover".to_owned())];
        for (key, name) in CATEGORIES {
            if self.has_category(key) {
                pages.push((Page::Category(key), category_icon(key), name.to_owned()));
            }
        }
        let updates = self.updates().len() + self.elsewhere().len();
        let updates = if updates > 0 {
            format!("Updates ({updates})")
        } else {
            "Updates".to_owned()
        };
        if !self.batch.is_empty() {
            pages.push((Page::Queue, Icon::Extract, "Install queue".to_owned()));
        }
        let installed = if self.inventory_pending() && self.installed.is_empty() {
            "Installed…".to_owned()
        } else if self.inventory_ready() || !self.installed.is_empty() {
            format!("Installed ({})", self.installed.len())
        } else {
            "Installed".to_owned()
        };
        pages.push((Page::Installed, Icon::Check, installed));
        pages.push((Page::Updates, Icon::Extract, updates));
        pages.push((Page::Libraries, Icon::List, "Libraries".to_owned()));
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for (page, icon, name) in pages {
                if page == Page::Installed {
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);
                }
                let selected = self.page == page && self.query.is_empty();
                if ui.add(Button::tab(selected, icon, &name)).clicked() {
                    self.go(page);
                }
            }
        });
    }

    fn keyboard(&mut self, context: &egui::Context) {
        if self.dialog.is_some() {
            return;
        }
        let pressed = |modifiers, key| context.input_mut(|i| i.consume_key(modifiers, key));
        if pressed(Modifiers::COMMAND, Key::F) {
            self.shown = None;
            self.focus_search = true;
        }
        if pressed(Modifiers::NONE, Key::F5) {
            self.refresh();
        }
        if pressed(Modifiers::NONE, Key::Escape) {
            if self.shown.take().is_some() {
                self.focus_row = true;
            } else {
                self.query.clear();
                context.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                });
            }
        }
        let in_text = context.text_edit_focused();
        let in_search = context.memory(|m| m.has_focus(search_id()));
        if self.shown.is_none() && (!in_text || in_search) {
            let rows = self.rows().len();
            let step = if pressed(Modifiers::NONE, Key::ArrowDown) {
                // The first step out of the search field lands on the first row.
                Some(if in_search { 0 } else { 1 })
            } else if pressed(Modifiers::NONE, Key::ArrowUp) {
                Some(-1)
            } else {
                None
            };
            if let Some(step) = step
                && rows > 0
            {
                self.selected = self.selected.saturating_add_signed(step).min(rows - 1);
                self.focus_row = true;
                // egui would move on from that row to the next widget.
                context.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            }
        }
        // Typing anywhere starts a search.
        if !in_text {
            let mut typed = String::new();
            context.input_mut(|input| {
                if input.modifiers.command || input.modifiers.alt {
                    return;
                }
                input.events.retain(|event| match event {
                    Event::Text(text) if !(self.query.is_empty() && text.trim().is_empty()) => {
                        typed.push_str(text);
                        false
                    }
                    _ => true,
                });
            });
            if !typed.is_empty() {
                self.query.push_str(&typed);
                self.shown = None;
                self.selected = 0;
                self.focus_search = true;
            }
        }
    }
}
