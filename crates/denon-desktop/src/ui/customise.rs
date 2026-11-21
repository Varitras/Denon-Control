//! Hiding parts of the dashboard: a context menu on every tab, section, row and chip, and the edit
//! mode's checkboxes.

use eframe::egui::{
    Align, Button, Checkbox, Layout, Response, Role, Sense, Ui, UiBuilder, WidgetInfo,
};

use crate::model::customisation::{Customisation, can_hide};
use crate::model::layout::{CustomKey, TabLayout};
use crate::text::{Language, Text, tr};

/// Hidden parts in edit mode are drawn this faint.
pub const HIDDEN_OPACITY: f32 = 0.4;

/// What the user asked for while the dashboard was drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomRequest {
    Hide(CustomKey),
    Show(CustomKey),
    StartEditing,
}

/// The customisation of the shown receiver and the requests of this frame.
pub struct Edit<'a> {
    /// `None` until the receiver reported its model: nothing can be hidden yet.
    pub customisation: Option<&'a Customisation>,
    pub available: bool,
    pub editing: bool,
    pub language: Language,
    pub requests: Vec<CustomRequest>,
    /// The shown receiver's full layout, so a hide that would leave nothing is refused.
    pub layout: Vec<TabLayout>,
}

impl Edit<'_> {
    pub fn can_hide(&self, key: &CustomKey) -> bool {
        can_hide(&self.layout, self.customisation, key)
    }

    pub fn is_hidden(&self, key: &CustomKey) -> bool {
        self.customisation
            .is_some_and(|customisation| customisation.is_hidden(key))
    }

    pub fn toggle(&mut self, key: &CustomKey, show: bool) {
        let request = if show {
            CustomRequest::Show(key.clone())
        } else {
            CustomRequest::Hide(key.clone())
        };
        self.requests.push(request);
    }

    /// The context menu of one part: hide or show it again, or enter the edit mode.
    pub fn context_menu(&mut self, response: &Response, key: &CustomKey, can_hide: bool) {
        if !self.available {
            return;
        }
        let hidden = self.is_hidden(key);
        response.context_menu(|ui| {
            if hidden {
                if ui.button(tr(self.language, Text::ShowAgain)).clicked() {
                    self.toggle(key, true);
                }
                return;
            }
            let hide = ui.add_enabled(can_hide, Button::new(tr(self.language, Text::Hide)));
            if hide.clicked() {
                self.toggle(key, false);
            }
            if self.editing {
                return;
            }
            if ui.button(tr(self.language, Text::CustomiseMenu)).clicked() {
                self.requests.push(CustomRequest::StartEditing);
            }
        });
    }

    /// The edit mode's checkbox for `key`: ticked while the part is shown.
    pub fn show_checkbox(&mut self, ui: &mut Ui, key: &CustomKey, can_hide: bool) {
        let hidden = self.is_hidden(key);
        let mut shown = !hidden;
        let enabled = can_hide || hidden;
        let label = tr(self.language, Text::ShowInDashboard);
        let checkbox = ui.add_enabled(enabled, Checkbox::without_text(&mut shown));
        checkbox.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, shown, label));
        if checkbox.changed() {
            self.toggle(key, shown);
        }
    }

    /// Draws one part with its context menu and, in edit mode, its checkbox; hidden parts appear
    /// only in edit mode, faint.
    pub fn part(
        &mut self,
        ui: &mut Ui,
        key: &CustomKey,
        add_contents: impl FnOnce(&mut Ui, &mut Self),
    ) {
        if !self.editing {
            let response = sensing_scope(ui, |ui| add_contents(ui, self));
            let can_hide = self.can_hide(key);
            self.context_menu(&response, key, can_hide);
            return;
        }
        let hidden = self.is_hidden(key);
        let can_hide = self.can_hide(key);
        let response = ui
            .horizontal_top(|ui| {
                self.show_checkbox(ui, key, can_hide);
                sensing_scope(ui, |ui| {
                    if hidden {
                        ui.multiply_opacity(HIDDEN_OPACITY);
                    }
                    add_contents(ui, self);
                })
            })
            .inner;
        self.context_menu(&response, key, can_hide);
    }
}

/// A top-down area that also takes clicks, behind the widgets drawn in it: a right click on a
/// row's label reaches the area, a click on its control the control. Selectable labels would
/// take the right click themselves, so text in a part is not selectable.
fn sensing_scope(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) -> Response {
    let builder = UiBuilder::new()
        .sense(Sense::click())
        .layout(Layout::top_down(Align::Min));
    ui.scope_builder(builder, |ui| {
        ui.style_mut().interaction.selectable_labels = false;
        add_contents(ui);
    })
    .response
}
