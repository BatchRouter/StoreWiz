#![windows_subsystem = "windows"]

mod app;
mod exewiz;
mod jobs;
mod library;
mod net;
mod settings;
mod setup;

use eframe::egui;

const PRODUCT: wiz_ui::Product = wiz_ui::Product::StoreWiz;
const NAME: &str = "StoreWiz";

fn main() {
    match std::env::args().nth(1).as_deref() {
        None => window(),
        Some("--version") => println!("storewiz {}", env!("CARGO_PKG_VERSION")),
        // The installers call this, so that apps can be installed at once.
        Some("--get-exewiz") => match setup::from_command_line(&folders().cache) {
            Ok(message) => println!("{message}"),
            Err(message) => fail(&message),
        },
        Some(_) => fail("Usage: storewiz [--version | --get-exewiz]"),
    }
}

fn folders() -> settings::Folders {
    settings::folders().unwrap_or_else(|message| fail(&message))
}

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1);
}

fn window() {
    let folders = folders();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/storewiz.png"))
        .unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: wiz_ui::frameless(egui::ViewportBuilder::default())
            .with_app_id("com.batchrouter.StoreWiz")
            .with_title(NAME)
            .with_icon(icon)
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
                folders,
                local,
                exewiz::find,
            )))
        }),
    );
    if let Err(error) = result {
        fail(&format!("Could not start {NAME} ({error})."));
    }
}
