#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use denon_core::files::executable_folder;
use denon_desktop::DenonApp;
use denon_desktop::logging::{self, LOG_FILE};
use denon_desktop::settings::load_state;
use denon_desktop::ui::theme::install_fonts;
use denon_desktop::window::{
    WINDOW_TITLE, native_options, opening_work_area, primary_work_area, screens,
};

fn main() -> eframe::Result {
    let folder = executable_folder();
    if let Ok(folder) = &folder {
        // The release build has no console, so a log that cannot be opened has nowhere to
        // report to; the app runs without one.
        let _ = logging::init(&folder.join(LOG_FILE));
    }
    let saved_window = folder
        .as_ref()
        .ok()
        .and_then(|folder| load_state(folder).window);
    let work_area = opening_work_area(saved_window, &screens(), primary_work_area());
    eframe::run_native(
        WINDOW_TITLE,
        native_options(work_area, saved_window),
        Box::new(move |creation_context| {
            install_fonts(&creation_context.egui_ctx);
            let context = creation_context.egui_ctx.clone();
            let app = DenonApp::start(folder, move || context.request_repaint());
            Ok(Box::new(app))
        }),
    )
}
