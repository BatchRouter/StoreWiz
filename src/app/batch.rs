//! Choose across categories and search results, then review the exact sources
//! before putting any new installs on the existing serial worker.

use eframe::egui::{Align, Layout, Ui};
use wiz_base::size::size;
use wiz_ui::{Button, Icon};

use super::{App, Dialog, Page, State, Store, parts};

impl Store {
    fn available(&self, app: &App) -> bool {
        self.offered(app) && self.state(&app.id) == State::Install
    }

    /// The catalog order also makes the review and the queue deterministic.
    pub(super) fn review(&mut self) {
        let apps: Vec<_> = self
            .apps
            .iter()
            .filter(|app| self.picks.contains(&app.id) && self.available(app))
            .cloned()
            .collect();
        if !apps.is_empty() {
            self.dialog = Some(Dialog::Batch(apps.into()));
        }
    }

    /// Never change source, package, or version under an open approval dialog,
    /// or let a new install turn into an update that could remove a copy.
    pub(super) fn can_enqueue(&self, apps: &[App]) -> bool {
        !apps.is_empty()
            && self.inventory_ready()
            && apps.iter().all(|app| {
                self.picks.contains(&app.id)
                    && self.app(&app.id) == Some(app)
                    && self.available(app)
            })
    }

    pub(super) fn enqueue(&mut self, apps: &[App]) {
        if !self.can_enqueue(apps) {
            return;
        }
        for app in apps {
            self.install(&app.id);
            if self.tasks.contains_key(&app.id) {
                if !self.batch.contains(&app.id) {
                    self.batch.push(app.id.clone());
                }
            } else {
                self.errors.insert(
                    app.id.clone(),
                    "Could not queue the installation. Restart StoreWiz and try again.".into(),
                );
                break;
            }
        }
        if !self.batch.is_empty() {
            self.go(Page::Queue);
        }
    }

    pub(super) fn selection_bar(&mut self, ui: &mut Ui) {
        let total: u64 = self
            .picks
            .iter()
            .filter_map(|id| self.package(id))
            .map(|p| p.size)
            .sum();
        let count = self.picks.len();
        ui.horizontal(|ui| {
            ui.label(parts::strong(
                ui,
                &format!("{count} selected  ·  {}", size(total)),
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        self.inventory_ready(),
                        Button::primary(Icon::Extract, "Review installs"),
                    )
                    .clicked()
                {
                    self.review();
                }
                if ui.add(Button::quiet(Icon::Close, "Clear")).clicked() {
                    self.picks.clear();
                }
            });
        });
    }
}
