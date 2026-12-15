//! The message window shown instead of the dashboard when the app cannot start: one plain
//! sentence and, where the user can fix it, one button. Technical reasons stay in the log.

use eframe::egui::Ui;

use super::widgets::SECTION_GAP;
use crate::text::{Language, Text, tr};

/// What the message window says; the app decides, this module only draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProblemView {
    pub headline: Text,
    /// Whether the user can set the app up again.
    pub offers_setup: bool,
    /// A sentence under the button, for an attempt that failed.
    pub notice: Option<Text>,
}

/// Draws the message and returns whether the user asked to set up again.
pub fn show(ui: &mut Ui, language: Language, view: &ProblemView) -> bool {
    ui.heading(tr(language, view.headline));
    let mut set_up = false;
    if view.offers_setup {
        ui.add_space(SECTION_GAP);
        set_up = ui.button(tr(language, Text::SetUpAgain)).clicked();
    }
    if let Some(notice) = view.notice {
        ui.add_space(SECTION_GAP);
        ui.label(tr(language, notice));
    }
    set_up
}
