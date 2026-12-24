#![windows_subsystem = "windows"]

mod app;
mod exewiz;
mod jobs;
mod library;
mod net;
mod settings;

use eframe::egui;

/// Until StoreWiz has a colour and mark of its own.
const PRODUCT: wiz_ui::Product = wiz_ui::Product::StoreWiz;
const NAME: &str = "StoreWiz";

fn main() {
    let options = eframe::NativeOptions {
        viewport: wiz_ui::frameless(egui::ViewportBuilder::default())
            .with_app_id("storewiz")
            .with_title(NAME)
            .with_resizable(true)
            .with_inner_size([960.0, 660.0])
            .with_min_inner_size([520.0, 420.0]),
        centered: true,
        persist_window: false,
        ..Default::default()
    };
    let result = eframe::run_native(
        NAME,
        options,
        Box::new(|creation| {
            wiz_ui::configure_product(&creation.egui_ctx, PRODUCT);
            // Only tests use this: it also allows http://127.0.0.1.
            let local = std::env::var_os("STOREWIZ_TEST").is_some();
            Ok(Box::new(app::Store::start(
                creation.egui_ctx.clone(),
                settings::folders(),
                local,
                exewiz::find,
            )))
        }),
    );
    if let Err(error) = result {
        eprintln!("Could not start {NAME} ({error}).");
        std::process::exit(1);
    }
}
