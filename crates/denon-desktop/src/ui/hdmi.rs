//! The "TV and HDMI" card: the TVs on the HDMI outputs, the HDMI signal and the playing
//! source's HDCP and 4K/8K format. The rows come from `model::hdmi`; this module only draws.

use std::time::SystemTime;

use eframe::egui::accesskit::Role;
use eframe::egui::{
    Align2, FontId, Pos2, Rect, RichText, Sense, Stroke, TextStyle, Ui, Vec2, WidgetInfo, vec2,
};

use super::icons;
use super::theme::{Tokens, labels};
use super::widgets::{
    RowLabel, UNKNOWN_VALUE, combo_row, notice_line, row_label, section_label, value_chips,
    value_row,
};
use crate::model::action::{Action, ControlId};
use crate::model::device::DeviceModel;
use crate::model::hdmi::{
    HdmiSettingKind, HdmiSignalRow, RasterRow, TelevisionBlock, raster, setting_rows,
    signal_value_text, television_block, value_text,
};
use crate::text::{Language, Text, hdmi_last_read, television_on_output, tr};
use denon_core::{HdmiOutput, HdmiTelevision};

/// Values the last read could not renew are drawn this faint.
const STALE_OPACITY: f32 = 0.5;
const RASTER_FAMILY_WIDTH: f32 = 60.0;
const RASTER_COLUMN_WIDTH: f32 = 36.0;
const RASTER_MARK_RADIUS: f32 = 4.5;
const RASTER_RING_RADIUS: f32 = 3.0;
const RASTER_RING_STROKE: f32 = 1.0;
/// Two TV blocks stand this many item gaps apart.
const TELEVISION_GAP_LINES: f32 = 2.0;
/// The dot sits left in its column, so a suffix (`AB`) fits beside it.
const RASTER_MARK_INSET: f32 = 10.0;
const RASTER_SUFFIX_GAP: f32 = 4.0;
const RASTER_SUFFIX_SIZE: f32 = 9.0;
const RATE_UNIT: &str = "Hz";
const SIGNAL_ARROW: &str = "→";
const LOCAL_TIME_FORMAT: &str = "%H:%M";

/// Every TV that reports a device, a dash while nothing was read, or "No TV connected". Values
/// the last read could not renew are dimmed under a line naming when they were read.
pub fn television(ui: &mut Ui, model: &DeviceModel, language: Language) {
    let stale_since = model.hdmi_stale_since();
    if let Some(read_at) = stale_since {
        notice_line(ui, &hdmi_last_read(language, &local_time(read_at)));
    }
    ui.scope(|ui| {
        if stale_since.is_some() {
            ui.multiply_opacity(STALE_OPACITY);
        }
        match television_block(&model.state.hdmi) {
            TelevisionBlock::Unread => {
                value_row(ui, RowLabel::of(language, Text::Television), UNKNOWN_VALUE);
            }
            TelevisionBlock::NoneConnected => {
                ui.label(tr(language, Text::NoTelevision));
            }
            TelevisionBlock::Shown(televisions) => {
                for (index, (output, television)) in televisions.into_iter().enumerate() {
                    if index > 0 {
                        ui.add_space(ui.spacing().item_spacing.y * TELEVISION_GAP_LINES);
                    }
                    one_television(ui, language, output, television);
                }
            }
        }
    });
}

fn one_television(
    ui: &mut Ui,
    language: Language,
    output: HdmiOutput,
    television: &HdmiTelevision,
) {
    section_label(ui, &television_on_output(language, output.number()));
    chip_groups(ui, language, television);
    ui.add_space(ui.spacing().item_spacing.y);
    resolution_raster(ui, television);
    for text in &television.unread {
        ui.label(RichText::new(text).monospace());
    }
}

/// HDR formats, features and the data rate as chips. With symbols each chip carries its
/// group's symbol; with words only a group word heads each group, since the symbol is gone.
fn chip_groups(ui: &mut Ui, language: Language, television: &HdmiTelevision) {
    let groups: [(Text, &[String]); 3] = [
        (Text::TelevisionHdr, &television.hdr),
        (Text::TelevisionFeatures, &television.features),
        (Text::TelevisionDataRate, television.max_frl.as_slice()),
    ];
    if labels(ui.ctx()).shows_symbols() {
        let chips: Vec<(Option<char>, &str, &str)> = groups
            .iter()
            .flat_map(|(group, values)| {
                let hint = tr(language, *group);
                let icon = icons::for_text(*group);
                values.iter().map(move |value| (icon, hint, value.as_str()))
            })
            .collect();
        value_chips(ui, &chips);
        return;
    }
    for (group, values) in groups.iter().filter(|(_, values)| !values.is_empty()) {
        let hint = tr(language, *group);
        let chips: Vec<(Option<char>, &str, &str)> = values
            .iter()
            .map(|value| (None, hint, value.as_str()))
            .collect();
        // Left to right after the word: a row's right-to-left control side would reverse them.
        ui.horizontal(|ui| {
            row_label(ui, RowLabel::of(language, *group));
            ui.vertical(|ui| value_chips(ui, &chips));
        });
    }
}

/// Families by frame rates: a filled dot where the TV takes the rate, a faint ring where not.
/// Each row is one node for a screen reader, named as the dots read.
fn resolution_raster(ui: &mut Ui, television: &HdmiTelevision) {
    let (columns, rows) = raster(television);
    if rows.is_empty() {
        return;
    }
    let tokens = Tokens::get(ui.ctx());
    let row_height = ui.text_style_height(&TextStyle::Body) + ui.spacing().item_spacing.y;
    let width = RASTER_FAMILY_WIDTH + RASTER_COLUMN_WIDTH * columns.len() as f32;
    let font = FontId::monospace(TextStyle::Small.resolve(ui.style()).size);
    let (header, _) = ui.allocate_exact_size(vec2(width, row_height), Sense::hover());
    let painter = ui.painter();
    painter.text(
        header.left_center(),
        Align2::LEFT_CENTER,
        RATE_UNIT,
        font.clone(),
        tokens.text_faint,
    );
    for (index, hertz) in columns.iter().enumerate() {
        painter.text(
            column_mark(header, index),
            Align2::CENTER_CENTER,
            hertz.to_string(),
            font.clone(),
            tokens.text_faint,
        );
    }
    for (index, row) in rows.iter().enumerate() {
        raster_row(ui, row, index, vec2(width, row_height));
    }
}

fn raster_row(ui: &mut Ui, row: &RasterRow, index: usize, size: Vec2) {
    let tokens = Tokens::get(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let response = ui.interact(
        rect,
        ui.scope_id().with(("hdmi-raster", index)),
        Sense::hover(),
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Row, true, &row.spoken));
    let painter = ui.painter();
    painter.text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        &row.family,
        TextStyle::Body.resolve(ui.style()),
        tokens.text_dim,
    );
    for (column, mark) in row.marks.iter().enumerate() {
        let centre = column_mark(rect, column);
        let Some(suffix) = mark else {
            painter.circle_stroke(
                centre,
                RASTER_RING_RADIUS,
                Stroke::new(RASTER_RING_STROKE, tokens.card_border),
            );
            continue;
        };
        painter.circle_filled(centre, RASTER_MARK_RADIUS, tokens.accent);
        if !suffix.is_empty() {
            painter.text(
                centre + vec2(RASTER_MARK_RADIUS + RASTER_SUFFIX_GAP, 0.0),
                Align2::LEFT_CENTER,
                suffix,
                FontId::proportional(RASTER_SUFFIX_SIZE),
                tokens.text_faint,
            );
        }
    }
}

/// Where a column's dot sits in a raster row.
fn column_mark(row: Rect, column: usize) -> Pos2 {
    let left = row.left() + RASTER_FAMILY_WIDTH + RASTER_COLUMN_WIDTH * column as f32;
    Pos2::new(left + RASTER_MARK_INSET, row.center().y)
}

/// One signal row, `input → output`; a dash alone while neither side is known.
pub fn signal_row(ui: &mut Ui, model: &DeviceModel, language: Language, row: HdmiSignalRow) {
    let (input, output) = signal_value_text(language, row, &model.state.hdmi.signal);
    let text = match (input, output) {
        (None, None) => UNKNOWN_VALUE.to_owned(),
        (input, output) => format!(
            "{} {SIGNAL_ARROW} {}",
            input.as_deref().unwrap_or(UNKNOWN_VALUE),
            output.as_deref().unwrap_or(UNKNOWN_VALUE)
        ),
    };
    ui.scope(|ui| {
        if model.hdmi_stale_since().is_some() {
            ui.multiply_opacity(STALE_OPACITY);
        }
        value_row(ui, RowLabel::of(language, row.label()), &text);
    });
}

/// The playing source's HDCP or 4K/8K format, named with the source; a pick goes through
/// `HdmiSettingRow::pick`, so the view decides nothing about what may be sent.
pub fn setting_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    kind: HdmiSettingKind,
    actions: &mut Vec<Action>,
) {
    let Some(row) = setting_rows(model).into_iter().find(|row| row.kind == kind) else {
        return;
    };
    let name = format!("{} ({})", tr(language, kind.label()), row.source_name);
    let label = RowLabel::dashboard(icons::for_text(kind.label()), &name);
    let current = value_text(language, kind, &row.current);
    if !row.editable {
        value_row(ui, label, &current);
        return;
    }
    let id_salt = match kind {
        HdmiSettingKind::Hdcp => "hdmi-hdcp",
        HdmiSettingKind::SignalFormat => "hdmi-signal-format",
    };
    let pending = model.pending().is_pending(ControlId::HdmiSetting(kind))
        || model.hdmi_diagnostics.moves_settings();
    let picked = combo_row(ui, label, id_salt, &current, pending, |ui| {
        let mut chosen = None;
        for choice in &row.choices {
            let selected = *choice == row.current;
            if ui
                .selectable_label(selected, value_text(language, kind, choice))
                .clicked()
            {
                chosen = Some(choice.clone());
            }
        }
        chosen
    });
    if let Some(action) = picked.and_then(|token| row.pick(&token)) {
        actions.push(action);
    }
}

fn local_time(time: SystemTime) -> String {
    jiff::ZonedDateTime::try_from(time).map_or_else(
        |_| UNKNOWN_VALUE.to_owned(),
        |local| local.strftime(LOCAL_TIME_FORMAT).to_string(),
    )
}
