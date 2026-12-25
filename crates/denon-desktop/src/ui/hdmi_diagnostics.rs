//! The window of the HDMI diagnostics and the row that opens it.

use denon_core::HdmiTest;
use eframe::egui::{Context, Ui};

use crate::model::action::Action;
use crate::model::device::DeviceModel;
use crate::text::Language;

/// What the window reports for one frame.
pub struct DiagnosticsResponse {
    pub closed: bool,
    pub test: Option<HdmiTest>,
}

/// The last row of the TV and HDMI card.
pub fn card_row(_ui: &mut Ui, _language: Language, _actions: &mut Vec<Action>) {}

/// Draws the window over the dashboard.
pub fn show(_ctx: &Context, _language: Language, _model: &DeviceModel) -> DiagnosticsResponse {
    DiagnosticsResponse {
        closed: false,
        test: None,
    }
}
