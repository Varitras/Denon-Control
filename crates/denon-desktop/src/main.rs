#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;

const WINDOW_TITLE: &str = "Denon Control";

struct Placeholder;

impl eframe::App for Placeholder {
    fn ui(&mut self, _ui: &mut egui::Ui, _frame: &mut eframe::Frame) {}
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(WINDOW_TITLE),
        ..Default::default()
    };
    eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(|_creation_context| Ok(Box::new(Placeholder))),
    )
}
