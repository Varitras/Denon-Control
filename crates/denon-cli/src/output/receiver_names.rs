//! Zone and quick select names in the snapshot and in `watch` lines.

use denon_core::ReceiverNames;
use serde::Serialize;

use super::layout::{Rows, UNKNOWN, or_unknown, row};

#[derive(Debug, Serialize)]
pub(super) struct QuickSelectNameReport {
    slot: u8,
    name: String,
    source: Option<String>,
}

/// `None` and an empty list while unknown.
#[derive(Debug, Serialize)]
pub(super) struct ReceiverNamesReport {
    main_zone: Option<String>,
    zone2: Option<String>,
    quick_selects: Vec<QuickSelectNameReport>,
}

impl From<&ReceiverNames> for ReceiverNamesReport {
    fn from(names: &ReceiverNames) -> Self {
        Self {
            main_zone: names.main_zone.clone(),
            zone2: names.zone2.clone(),
            quick_selects: names
                .quick_selects
                .iter()
                .map(|(slot, quick_select)| QuickSelectNameReport {
                    slot: *slot,
                    name: quick_select.name.clone(),
                    source: quick_select.source.clone(),
                })
                .collect(),
        }
    }
}

impl ReceiverNamesReport {
    pub(super) fn rows(&self) -> Rows {
        let mut rows = vec![
            row("Main zone name", or_unknown(self.main_zone.clone())),
            row("Zone 2 name", or_unknown(self.zone2.clone())),
        ];
        rows.extend(self.quick_selects.iter().map(|quick_select| {
            row(
                format!("Quick select {}", quick_select.slot),
                with_source(&quick_select.name, quick_select.source.as_deref()),
            )
        }));
        rows
    }
}

fn with_source(name: &str, source: Option<&str>) -> String {
    match source {
        Some(source) => format!("{name} ({source})"),
        None => name.to_owned(),
    }
}

/// One `watch` value: both zone names, then every slot with its source.
pub(super) fn receiver_names_text(names: &ReceiverNames) -> String {
    let zone = |name: &Option<String>| name.clone().unwrap_or_else(|| UNKNOWN.to_owned());
    let mut parts = vec![
        format!("main_zone {}", zone(&names.main_zone)),
        format!("zone2 {}", zone(&names.zone2)),
    ];
    parts.extend(names.quick_selects.iter().map(|(slot, quick_select)| {
        format!(
            "quick_select_{slot} {}",
            with_source(&quick_select.name, quick_select.source.as_deref())
        )
    }));
    parts.join(", ")
}
