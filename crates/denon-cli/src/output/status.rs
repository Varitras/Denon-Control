use std::io::{self, Write};

use denon_core::{ConnectionState, SleepTimer, Snapshot, Volume, ZoneState};
use serde::Serialize;

use super::layout::{
    Rows, decibels, dirac_slot, on_off, on_standby, or_unknown, row, sleep_minutes, write_json,
    write_rows,
};

const UNREACHABLE: &str = "unreachable";

#[derive(Debug, Clone, Default, Serialize)]
pub struct ZoneReport {
    pub power: Option<bool>,
    pub volume_db: Option<f32>,
    pub muted: Option<bool>,
    pub source: Option<String>,
    /// 0 when the timer is off.
    pub sleep_minutes: Option<u16>,
}

impl ZoneReport {
    fn from_state(zone: &ZoneState) -> Self {
        Self {
            power: zone.power,
            volume_db: zone.volume.map(Volume::decibels),
            muted: zone.muted,
            source: zone.source.as_ref().map(ToString::to_string),
            sleep_minutes: zone.sleep.map(|timer| match timer {
                SleepTimer::Off => 0,
                SleepTimer::Minutes(minutes) => minutes,
            }),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SignalReport {
    pub format: Option<String>,
    pub sample_rate: Option<String>,
    pub channels: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusReport {
    pub device: String,
    pub connection: String,
    pub model: Option<String>,
    pub system_power: Option<bool>,
    pub main: ZoneReport,
    /// Absent unless the capabilities report two zones.
    pub zone2: Option<ZoneReport>,
    pub sound_mode: Option<String>,
    pub input_signal: SignalReport,
    /// 0 when the Dirac filter is off.
    pub dirac_slot: Option<u8>,
}

impl StatusReport {
    pub fn from_snapshot(device: &str, snapshot: &Snapshot) -> Self {
        let state = &snapshot.state;
        let has_zone2 = snapshot
            .capabilities
            .as_ref()
            .is_some_and(|capabilities| capabilities.has_zone2());
        Self {
            device: device.to_owned(),
            connection: connection_name(snapshot.connection).to_owned(),
            model: state
                .identity
                .as_ref()
                .map(|identity| identity.model.clone()),
            system_power: state.system_power,
            main: ZoneReport::from_state(&state.main),
            zone2: has_zone2.then(|| ZoneReport::from_state(&state.zone2)),
            sound_mode: state.audio.sound_mode.as_ref().map(ToString::to_string),
            input_signal: SignalReport {
                format: state.signal.input_format.clone(),
                sample_rate: state.signal.sample_rate.clone(),
                channels: state.signal.channel_layout.clone(),
            },
            dirac_slot: state
                .audio
                .dirac_active_slot
                .map(|slot| slot.unwrap_or_default()),
        }
    }

    pub fn unreachable(device: &str) -> Self {
        Self {
            device: device.to_owned(),
            connection: UNREACHABLE.to_owned(),
            model: None,
            system_power: None,
            main: ZoneReport::default(),
            zone2: None,
            sound_mode: None,
            input_signal: SignalReport::default(),
            dirac_slot: None,
        }
    }
}

pub(super) fn connection_name(state: ConnectionState) -> &'static str {
    match state {
        ConnectionState::Disconnected => "disconnected",
        ConnectionState::Connecting => "connecting",
        ConnectionState::Synchronising => "synchronising",
        ConnectionState::Online => "online",
        ConnectionState::Waiting { .. } => "waiting",
    }
}

impl ZoneReport {
    pub(super) fn rows(&self, prefix: &str) -> Rows {
        let sleep = self.sleep_minutes.map(sleep_minutes);
        vec![
            row(
                format!("{prefix} power"),
                or_unknown(self.power.map(on_standby)),
            ),
            row(
                format!("{prefix} volume"),
                or_unknown(self.volume_db.map(decibels)),
            ),
            row(
                format!("{prefix} muted"),
                or_unknown(self.muted.map(on_off)),
            ),
            row(format!("{prefix} source"), or_unknown(self.source.clone())),
            row(format!("{prefix} sleep timer"), or_unknown(sleep)),
        ]
    }
}

impl StatusReport {
    pub(super) fn rows(&self) -> Rows {
        let dirac = self.dirac_slot.map(dirac_slot);
        let signal = &self.input_signal;
        let mut rows = vec![
            row("Connection", self.connection.clone()),
            row("Model", or_unknown(self.model.clone())),
            row(
                "Receiver power",
                or_unknown(self.system_power.map(on_standby)),
            ),
        ];
        rows.extend(self.main.rows("Main zone"));
        if let Some(zone2) = &self.zone2 {
            rows.extend(zone2.rows("Zone 2"));
        }
        rows.push(row("Sound mode", or_unknown(self.sound_mode.clone())));
        rows.push(row("Signal format", or_unknown(signal.format.clone())));
        rows.push(row("Sample rate", or_unknown(signal.sample_rate.clone())));
        rows.push(row("Channels", or_unknown(signal.channels.clone())));
        rows.push(row("Dirac filter", or_unknown(dirac)));
        rows
    }
}

/// JSON is always a list, so its shape does not depend on how many devices were selected.
pub fn write_status(
    stdout: &mut impl Write,
    reports: &[StatusReport],
    json: bool,
) -> io::Result<()> {
    if json {
        return write_json(stdout, &reports);
    }
    for (position, report) in reports.iter().enumerate() {
        if position > 0 {
            writeln!(stdout)?;
        }
        writeln!(stdout, "{}", report.device)?;
        write_rows(stdout, &report.rows())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    use denon_core::{Capabilities, ReceiverState, SoundMode, Source};

    fn snapshot(zones: u8) -> Snapshot {
        let mut state = ReceiverState {
            identity: Some(denon_core::Identity {
                model: "AVR-X3800H".to_owned(),
                mac: None,
                serial: None,
                firmware: Default::default(),
            }),
            system_power: Some(true),
            ..ReceiverState::default()
        };
        state.main.power = Some(true);
        state.main.volume = Some(Volume::from_decibels(-30.0).unwrap());
        state.main.muted = Some(false);
        state.main.source = Some(Source::from_token("SAT/CBL"));
        state.main.sleep = Some(SleepTimer::Minutes(30));
        state.audio.sound_mode = Some(SoundMode::from_token("DOLBY ATMOS"));
        state.audio.dirac_active_slot = Some(Some(2));
        state.signal.input_format = Some("Dolby TrueHD".to_owned());
        state.signal.sample_rate = Some("48 kHz".to_owned());
        Snapshot {
            connection: ConnectionState::Online,
            state,
            capabilities: Some(Capabilities {
                model: "AVR-X3800H".to_owned(),
                mac: None,
                zones,
                has_dirac: true,
                has_audyssey: true,
                maximum_volume: None,
                supported_commands: BTreeSet::new(),
                sources: Vec::new(),
                quick_select_slots: None,
            }),
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        }
    }

    const STATUS_TEXT: &str = "Living room
  Connection             online
  Model                  AVR-X3800H
  Receiver power         on
  Main zone power        on
  Main zone volume       -30.0 dB
  Main zone muted        off
  Main zone source       SAT/CBL
  Main zone sleep timer  30 min
  Sound mode             DOLBY ATMOS
  Signal format          Dolby TrueHD
  Sample rate            48 kHz
  Channels               -
  Dirac filter           slot 2
";

    #[test]
    fn status_text_layout() {
        let report = StatusReport::from_snapshot("Living room", &snapshot(1));
        let mut text = Vec::new();
        write_status(&mut text, &[report], false).unwrap();
        assert_eq!(String::from_utf8(text).unwrap(), STATUS_TEXT);
    }

    #[test]
    fn status_json_fields() {
        let report = StatusReport::from_snapshot("Living room", &snapshot(1));
        let mut json = Vec::new();
        write_status(&mut json, &[report], true).unwrap();
        assert_eq!(
            String::from_utf8(json).unwrap(),
            "[{\"device\":\"Living room\",\"connection\":\"online\",\"model\":\"AVR-X3800H\",\"system_power\":true,\"main\":{\"power\":true,\"volume_db\":-30.0,\"muted\":false,\"source\":\"SAT/CBL\",\"sleep_minutes\":30},\"zone2\":null,\"sound_mode\":\"DOLBY ATMOS\",\"input_signal\":{\"format\":\"Dolby TrueHD\",\"sample_rate\":\"48 kHz\",\"channels\":null},\"dirac_slot\":2}]
"
        );
    }

    #[test]
    fn unknown_values_render_as_dash() {
        let unknown = Snapshot {
            connection: ConnectionState::Online,
            state: ReceiverState::default(),
            capabilities: None,
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        };
        let report = StatusReport::from_snapshot("Living room", &unknown);
        let mut text = Vec::new();
        write_status(&mut text, &[report], false).unwrap();
        let text = String::from_utf8(text).unwrap();
        assert!(
            text.contains(
                "  Model                  -
"
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "  Main zone volume       -
"
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "  Dirac filter           -
"
            ),
            "{text}"
        );
    }

    #[test]
    fn zone2_is_reported_only_for_two_zone_models() {
        let one = StatusReport::from_snapshot("A", &snapshot(1));
        let two = StatusReport::from_snapshot("A", &snapshot(2));
        assert!(one.zone2.is_none());
        assert!(two.zone2.is_some());
    }

    #[test]
    fn unreachable_device_keeps_its_name_and_blank_values() {
        let report = StatusReport::unreachable("Bedroom");
        let mut text = Vec::new();
        write_status(&mut text, &[report], false).unwrap();
        let text = String::from_utf8(text).unwrap();
        assert!(
            text.starts_with(
                "Bedroom
  Connection"
            ),
            "{text}"
        );
        assert!(text.contains("unreachable"), "{text}");
    }
}
