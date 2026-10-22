//! The message window shown instead of the dashboard when the app cannot start. It names the
//! file the app expects and shows an example, in both languages since no choice exists yet.

use eframe::egui::{Frame, Label, RichText, ScrollArea, Ui};

use crate::text::{Language, Text, tr};

const LANGUAGES: [Language; 2] = [Language::German, Language::English];
const HEADING_SEPARATOR: &str = " / ";
const SECTION_GAP: f32 = 12.0;

/// What the message window says; the app decides, this module only draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProblemMessage {
    pub headline: Text,
    /// The file or folder the problem is about.
    pub subject: Option<String>,
    /// The technical reason, as the program reports it.
    pub detail: Option<String>,
    /// A file content the user can copy.
    pub example: Option<&'static str>,
}

/// Draws the message. `add_actions` draws what the user can do about it, right below the
/// headline where it is not scrolled away, and returns what it collected.
pub fn show<R>(ui: &mut Ui, message: &ProblemMessage, add_actions: impl FnOnce(&mut Ui) -> R) -> R {
    ScrollArea::vertical()
        .show(ui, |ui| {
            for language in LANGUAGES {
                ui.heading(tr(language, message.headline));
            }
            let actions = add_actions(ui);
            if let Some(subject) = &message.subject {
                ui.add_space(SECTION_GAP);
                ui.add(Label::new(RichText::new(subject).monospace()).selectable(true));
            }
            if let Some(detail) = &message.detail {
                ui.add_space(SECTION_GAP);
                ui.add(Label::new(detail).selectable(true));
            }
            if let Some(example) = message.example {
                ui.add_space(SECTION_GAP);
                ui.label(example_heading());
                Frame::group(ui.style()).show(ui, |ui| {
                    ui.add(Label::new(RichText::new(example).monospace()).selectable(true));
                });
            }
            actions
        })
        .inner
}

fn example_heading() -> String {
    LANGUAGES
        .map(|language| tr(language, Text::ConfigurationExample))
        .join(HEADING_SEPARATOR)
}
