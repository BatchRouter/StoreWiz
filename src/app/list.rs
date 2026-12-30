//! The list of apps.

use eframe::egui::{
    self, Align, CornerRadius, Key, Layout, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    WidgetInfo, WidgetType, pos2, text::CCursor, text::CCursorRange, vec2,
};
use wiz_ui::{Button, Empty, Icon, Notice, NoticeAnswer, SearchField};

use super::view::search_id;
use super::{Page, State, Store, parts};
use crate::jobs::Action;
use crate::library::CATEGORIES;
use crate::setup;

const ROW: f32 = 64.0;
const GAP: f32 = 4.0;
const ACTION: f32 = 100.0;

impl Store {
    fn title(&self) -> &'static str {
        if !self.query.trim().is_empty() {
            return "Search results";
        }
        match self.page {
            Page::Discover => "Discover",
            Page::Category(key) => CATEGORIES
                .iter()
                .find(|(k, _)| *k == key)
                .map_or("Apps", |(_, name)| name),
            Page::Queue => "Install queue",
            Page::Installed => "Installed",
            Page::Updates => "Updates",
            Page::Libraries => "Libraries",
        }
    }

    pub(super) fn search_field(&mut self, ui: &mut Ui) {
        let field = SearchField::new(&mut self.query, "Search apps").id(search_id());
        let response = ui.add(field);
        if std::mem::take(&mut self.focus_search) {
            response.request_focus();
            let end = CCursorRange::one(CCursor::new(self.query.chars().count()));
            let mut state =
                egui::text_edit::TextEditState::load(ui.ctx(), search_id()).unwrap_or_default();
            state.cursor.set_char_range(Some(end));
            state.store(ui.ctx(), search_id());
        }
        if response.changed() {
            self.selected = 0;
        }
        if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.shown = self.rows().get(self.selected).cloned();
        }
    }

    pub(super) fn listing(&mut self, ui: &mut Ui) {
        self.search_field(ui);
        ui.add_space(8.0);
        let rows = self.rows();
        ui.horizontal(|ui| {
            ui.set_min_height(wiz_ui::CONTROL_HEIGHT);
            parts::heading(ui, self.title());
            let mut all = Vec::new();
            if self.page == Page::Updates && self.query.is_empty() {
                all.clone_from(&rows);
                // An update from another library has a question of its own.
                all.retain(|id| !self.switches_library(id));
            }
            if self.page == Page::Queue && self.query.is_empty() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let done = self.batch.iter().all(|id| !self.tasks.contains_key(id));
                    if ui
                        .add_enabled(done, Button::quiet(Icon::Close, "Clear finished"))
                        .clicked()
                    {
                        self.batch.clear();
                        self.go(Page::Discover);
                    }
                });
            } else if all.len() > 1 && self.inventory_ready() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(Button::primary(Icon::Extract, "Update all"))
                        .clicked()
                    {
                        self.update(all);
                    }
                });
            }
        });
        // They scroll, so that a low window keeps the list below them.
        let room = ui.available_height() * 0.4;
        egui::ScrollArea::vertical()
            .id_salt("storewiz-notes")
            .auto_shrink([false, true])
            .max_height(room)
            .min_scrolled_height(room)
            .show(ui, |ui| self.notes(ui, rows.is_empty()));
        ui.add_space(4.0);
        if rows.is_empty() {
            self.empty(ui);
            return;
        }
        self.selected = self.selected.min(rows.len() - 1);
        ui.spacing_mut().item_spacing.y = GAP;
        egui::ScrollArea::vertical()
            .id_salt((self.title(), "rows"))
            .auto_shrink([false, false])
            .show_rows(ui, ROW, rows.len(), |ui, visible| {
                if self.focus_row && !visible.contains(&self.selected) {
                    // It gets the keyboard once it has scrolled into view.
                    let first = ui.max_rect().min;
                    let below = self.selected as f32 - visible.start as f32;
                    let row = first + vec2(0.0, below * (ROW + GAP));
                    ui.scroll_to_rect(Rect::from_min_size(row, vec2(1.0, ROW)), None);
                    ui.ctx().request_repaint();
                }
                for at in visible {
                    self.row(ui, at, &rows[at]);
                }
            });
    }

    /// What is wrong or still coming.
    fn notes(&mut self, ui: &mut Ui, empty: bool) {
        if self.inventory_pending() {
            if !(empty
                && self.query.trim().is_empty()
                && matches!(self.page, Page::Installed | Page::Updates))
            {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.label(parts::muted(ui, "Checking installed apps…"));
                });
            }
        } else if !self.loading.is_empty() && !self.apps.is_empty() {
            ui.label(parts::muted(ui, "Refreshing the list."));
        }
        let mut seen = Vec::new();
        for url in &self.addresses {
            if let Some(note) = self.fetched.get(url).and_then(|f| f.note.as_ref())
                && !seen.contains(&note)
            {
                seen.push(note);
                Notice::warning(note).show(ui);
            }
        }
        if let Some(problem) = &self.list_problem
            && Notice::warning(problem).action("Retry").show(ui) == Some(NoticeAnswer::Action)
        {
            self.ask_installed();
        }
        if self.inventory_ready() {
            self.put_back(ui);
        }
        if self.page == Page::Queue {
            let total = self.batch.len();
            let pending = self
                .batch
                .iter()
                .filter(|id| self.tasks.contains_key(*id))
                .count();
            let failed = self
                .batch
                .iter()
                .filter(|id| self.errors.contains_key(*id))
                .count();
            let ready = self
                .batch
                .iter()
                .filter(|id| self.installed.contains_key(*id) && !self.tasks.contains_key(*id))
                .count();
            let status =
                format!("{ready} of {total} installed  ·  {pending} pending  ·  {failed} failed");
            ui.label(parts::muted(ui, &status));
        }
        if self.page == Page::Updates {
            for (name, newest, here, page) in self.elsewhere() {
                let text = format!("{name} {newest} is out. You have {here}.");
                let notice = Notice::info(&text).action("Download page");
                if notice.show(ui).is_some() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(page));
                }
            }
        }
    }

    /// Offers the old version of each app that an update left missing.
    fn put_back(&mut self, ui: &mut Ui) {
        for kept in self.kept.clone() {
            let id = kept.info.id;
            if self.tasks.contains_key(&id) || self.installed.contains_key(&id) {
                continue;
            }
            let name = if kept.info.name.is_empty() {
                &id
            } else {
                &kept.info.name
            };
            let text = format!(
                "{name} is missing because an update did not finish. StoreWiz kept version {}.",
                kept.info.version
            );
            let notice = Notice::warning(&text)
                .action("Put it back")
                .second_action("Delete the old version");
            match notice.show(ui) {
                Some(NoticeAnswer::Action) => {
                    self.start_task(&id, Action::Restore(kept.path.clone()));
                }
                Some(NoticeAnswer::Second) => {
                    let _ = std::fs::remove_file(&kept.path);
                    self.kept.retain(|other| other.path != kept.path);
                }
                _ => {}
            }
            if let Some(error) = self.errors.get(&id) {
                Notice::warning(error).compact().show(ui);
            }
        }
    }

    fn empty(&self, ui: &mut Ui) {
        let inventory_page =
            self.query.trim().is_empty() && matches!(self.page, Page::Installed | Page::Updates);
        let waiting = inventory_page && self.inventory_pending();
        let loading = !self.loading.is_empty() && self.page != Page::Installed;
        let (icon, title, text) = if waiting {
            (
                Icon::Check,
                "Checking installed apps…",
                "ExeWiz is verifying your packages. You can browse while it works.",
            )
        } else if inventory_page && !self.inventory_ready() {
            (
                Icon::Refresh,
                "Couldn’t check installed apps",
                "Retry the check to see your apps and updates.",
            )
        } else if loading && self.query.trim().is_empty() && self.page == Page::Updates {
            (Icon::Refresh, "Checking for updates…", "")
        } else if !self.query.trim().is_empty() {
            (
                Icon::Search,
                "Nothing matches.",
                "Try fewer or other words.",
            )
        } else {
            let title = match self.page {
                Page::Installed => "No apps installed through ExeWiz.",
                Page::Updates if !self.elsewhere().is_empty() => "No updates for your apps.",
                Page::Updates => "Everything is up to date.",
                _ if loading => "Getting the list of apps.",
                _ if self.addresses.is_empty() => "Add a library to see apps.",
                _ => "No apps yet.",
            };
            let text = match title {
                "No apps yet." => "Check your connection, then press Refresh.",
                _ => "",
            };
            (Icon::Grid, title, text)
        };
        let mut empty = Empty::new(icon, title, text);
        if loading || waiting {
            empty = empty.loading();
        }
        empty.show(ui);
    }

    fn row(&mut self, ui: &mut Ui, at: usize, id: &str) {
        let palette = wiz_ui::palette(ui.ctx());
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let row_id = egui::Id::new(("storewiz-row", id));
        let response = ui.interact(rect, row_id, Sense::click());
        let name = self.name(id);
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &name));
        if at == self.selected && std::mem::take(&mut self.focus_row) {
            response.request_focus();
            response.scroll_to_me(None);
            // The next frame is when egui lets the row keep the arrow keys.
            ui.ctx().request_repaint();
        }
        if response.gained_focus() {
            // Rows out of view are not drawn, so Tab needs the next one to come up.
            response.scroll_to_me(None);
        }
        if response.has_focus() {
            // While the keyboard is on its way to another row, that one counts.
            if !self.focus_row {
                self.selected = at;
            }
            // Up and down move through the list here, not from widget to widget.
            ui.memory_mut(|m| {
                let filter = egui::EventFilter {
                    vertical_arrows: true,
                    escape: true,
                    ..Default::default()
                };
                m.set_focus_lock_filter(row_id, filter);
            });
        }
        if ui.is_rect_visible(rect) {
            let fill = if self.picks.contains(id) {
                palette.active
            } else if ui.rect_contains_pointer(rect) {
                palette.hover
            } else {
                palette.surface
            };
            let stroke = if response.has_focus() {
                Stroke::new(1.5_f32, palette.accent)
            } else {
                Stroke::NONE
            };
            ui.painter().rect(
                rect,
                CornerRadius::same(8),
                fill,
                stroke,
                StrokeKind::Inside,
            );
        }
        let mut left = rect.left() + 12.0;
        if self.state(id) == State::Install
            && (self.page != Page::Queue || !self.query.trim().is_empty())
        {
            let mark = Rect::from_center_size(pos2(left + 12.0, rect.center().y), vec2(32.0, 32.0));
            let mut cell = ui.new_child(UiBuilder::new().id_salt(("pick", id)).max_rect(mark));
            let mut checked = self.picks.contains(id);
            let pick = wiz_ui::checkbox(&mut cell, &mut checked, "")
                .on_hover_text(format!("Select {name} for installation"));
            pick.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Checkbox,
                    true,
                    checked,
                    format!("Select {name}"),
                )
            });
            if pick.changed() {
                if checked {
                    self.picks.insert(id.to_owned());
                } else {
                    self.picks.remove(id);
                }
            }
            left += 32.0;
        }
        let icon = Rect::from_min_size(pos2(left, rect.top() + 12.0), vec2(40.0, 40.0));
        parts::icon(ui, icon, self.icon(id).as_ref());
        let text = Rect::from_min_max(
            pos2(icon.right() + 12.0, rect.top() + 12.0),
            pos2(rect.right() - ACTION - 20.0, rect.bottom() - 8.0),
        );
        let mut words = ui.new_child(UiBuilder::new().max_rect(text));
        words.spacing_mut().item_spacing.y = 2.0;
        words.style_mut().interaction.selectable_labels = false;
        let mut title = text;
        if let Some(app) = self.app(id) {
            let installed = self.installed.get(id);
            let mut meta = if let Some(copy) = installed {
                format!("Installed v{}", copy.info.version)
            } else {
                format!("v{}", app.version)
            };
            if let Some(stars) = app.stars
                && installed.is_none()
            {
                let stars = format!("{stars} {}", if stars == 1 { "star" } else { "stars" });
                meta = if text.width() < 210.0 {
                    stars
                } else {
                    format!("{stars}    {meta}")
                };
            }
            // Keep the summary full width and reserve the title for the name on narrow screens.
            let line =
                ui.painter()
                    .layout_no_wrap(meta, egui::FontId::proportional(12.0), palette.muted);
            if text.width() >= line.size().x + 80.0 {
                let top = pos2(text.right() - line.size().x, text.top() + 1.0);
                title.max.x = top.x - 8.0;
                let color = if installed.is_some() && self.inventory_ready() {
                    palette.accent
                } else {
                    palette.muted
                };
                ui.painter().galley(top, line, color);
            }
        }
        let mut heading = words.new_child(UiBuilder::new().max_rect(title));
        parts::one_line(&mut heading, parts::strong(ui, &name));
        words.advance_cursor_after_rect(heading.min_rect());
        if let Some((_, control)) = self.tasks.get(id) {
            let (line, part) = parts::progress(control, self.package(id).map(|p| p.size));
            parts::one_line(&mut words, parts::muted(ui, &line));
            if let Some(part) = part {
                let bar = Rect::from_min_size(
                    pos2(text.left(), rect.bottom() - 7.0),
                    vec2(text.width(), 3.0),
                );
                parts::bar(ui, bar, part);
            }
        } else if let Some(error) = self.errors.get(id) {
            Notice::warning(error).compact().one_line().show(&mut words);
        } else {
            let line = self.line(id);
            parts::one_line(&mut words, parts::muted(ui, &line));
        }
        let action = Rect::from_min_size(
            pos2(rect.right() - ACTION - 10.0, rect.center().y - 16.0),
            vec2(ACTION, wiz_ui::CONTROL_HEIGHT),
        );
        let mut side = ui.new_child(
            UiBuilder::new()
                .max_rect(action)
                .layout(Layout::right_to_left(Align::Center)),
        );
        self.action(&mut side, id, false);
        if response.clicked()
            && id != setup::ID
            && (self.app(id).is_some() || self.installed.contains_key(id))
        {
            self.selected = at;
            self.shown = Some(id.to_owned());
        }
    }

    /// The second line of a row.
    fn line(&self, id: &str) -> String {
        if id == setup::ID {
            return self
                .versions
                .as_ref()
                .map_or(String::new(), |v| format!("{} to {}", v.here, v.newest));
        }
        let Some(app) = self.app(id) else {
            let Some(copy) = self.installed.get(id) else {
                return "No longer in your libraries.".to_owned();
            };
            let version = &copy.info.version;
            return format!("Version {version}. Not in your libraries.");
        };
        match (self.state(id), self.page, self.installed.get(id)) {
            (State::Open, Page::Queue, Some(copy)) => format!("Installed v{}", copy.info.version),
            (State::Install, Page::Queue, _) => "Installation stopped.".to_owned(),
            (State::Update, Page::Updates, Some(old)) => {
                format!("{} to {}", old.info.version, app.version)
            }
            (State::Elsewhere, ..) => format!("Only for {}.", app.computers()),
            _ => app.summary.clone(),
        }
    }

    /// The main button of an app: Install, Update, Open or Cancel.
    pub(super) fn action(&mut self, ui: &mut Ui, id: &str, large: bool) {
        let name = self.name(id);
        let (button, label) = match self.state(id) {
            State::Checking => {
                let text = if self.inventory_pending() {
                    "Checking…"
                } else {
                    "Check failed"
                };
                ui.label(parts::muted(ui, text));
                return;
            }
            State::Busy => {
                let cancellable = self.tasks.get(id).is_some_and(|(_, control)| {
                    use crate::jobs::Stage;
                    matches!(
                        control.stage(),
                        Stage::Waiting | Stage::Downloading | Stage::Paused
                    )
                });
                if !cancellable {
                    ui.add(egui::Spinner::new().size(18.0));
                    return;
                }
                (Button::secondary(Icon::Close, "Cancel"), "Cancel")
            }
            State::Install => (Button::primary(Icon::Extract, "Install"), "Install"),
            State::Update => (Button::primary(Icon::Refresh, "Update"), "Update"),
            State::Open => (Button::secondary(Icon::Open, "Open"), "Open"),
            State::Old | State::Elsewhere => {
                if !large {
                    ui.label(parts::muted(ui, "Unavailable"));
                }
                return;
            }
        };
        // This lasts a moment. An app that starts now would hold up the update.
        let ready = label != "Open" || !self.gap();
        let response = ui.add_enabled(ready, button);
        let spoken = format!("{label} {name}");
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ready, &spoken));
        if response.clicked() {
            match label {
                "Cancel" => self.cancel(id),
                _ => self.press(id),
            }
        }
    }
}
