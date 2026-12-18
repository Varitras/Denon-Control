//! The quiet-volume guard: without an explicit loud permission, nothing may raise a zone
//! above `MAXIMUM_QUIET_DECIBELS`. Applications ask it before sending, and the actor asks again
//! when the command's turn comes; the receiver itself would accept the louder value.

use denon_protocol::{Command, ReceiverState, Volume, Zone};

/// Highest volume that needs no loud permission.
pub const MAXIMUM_QUIET_DECIBELS: f32 = 0.0;

/// Why the guard refused a volume change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum QuietRefusal {
    /// An absolute target above `MAXIMUM_QUIET_DECIBELS`.
    AboveQuiet,
    /// A step up from `from_decibels` would end above `MAXIMUM_QUIET_DECIBELS`.
    StepWouldPassQuiet { from_decibels: f32 },
    /// A step up from a volume the receiver has not reported, or one a quick select recall or
    /// switching the zone on may have replaced since, could pass the limit.
    UnknownVolume,
}

// The decibels come from a reported `Volume`, which is never NaN; `Error` needs `Eq`.
impl Eq for QuietRefusal {}

/// Checks an absolute volume target.
pub fn check_volume(decibels: f32, loud: bool) -> Result<(), QuietRefusal> {
    if decibels > MAXIMUM_QUIET_DECIBELS && !loud {
        return Err(QuietRefusal::AboveQuiet);
    }
    Ok(())
}

/// Checked before each send, against the state the previous steps left: without `loud`, a
/// step up must not end above `MAXIMUM_QUIET_DECIBELS`, and one from an unknown volume is
/// refused because it could. Every other command passes.
pub fn check_step(
    command: &Command,
    loud: bool,
    state: &ReceiverState,
) -> Result<(), QuietRefusal> {
    let Command::StepVolume { zone, up: true } = *command else {
        return Ok(());
    };
    if loud {
        return Ok(());
    }
    let Some(current) = zone_volume(state, zone) else {
        return Err(QuietRefusal::UnknownVolume);
    };
    let stepped = current.decibels() + zone.volume_step_decibels();
    if stepped > MAXIMUM_QUIET_DECIBELS {
        return Err(QuietRefusal::StepWouldPassQuiet {
            from_decibels: current.decibels(),
        });
    }
    Ok(())
}

/// The volume `zone` reported last, which every step check starts from.
pub(crate) fn zone_volume(state: &ReceiverState, zone: Zone) -> Option<Volume> {
    match zone {
        Zone::Main => state.main.volume,
        Zone::Zone2 => state.zone2.volume,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use denon_protocol::{Command, ReceiverState, Volume, Zone};

    fn state_with(zone: Zone, decibels: Option<f32>) -> ReceiverState {
        let volume = decibels.map(|value| Volume::from_decibels(value).unwrap());
        let mut state = ReceiverState::default();
        match zone {
            Zone::Main => state.main.volume = volume,
            Zone::Zone2 => state.zone2.volume = volume,
        }
        state
    }

    fn step_up(zone: Zone) -> Command {
        Command::StepVolume { zone, up: true }
    }

    #[test]
    fn check_volume_refuses_above_zero_without_loud() {
        assert_eq!(check_volume(0.5, false), Err(QuietRefusal::AboveQuiet));
        assert_eq!(check_volume(0.0, false), Ok(()));
        assert_eq!(check_volume(-30.0, false), Ok(()));
        assert_eq!(check_volume(10.0, true), Ok(()));
    }

    #[test]
    fn check_step_stops_before_passing_zero() {
        let main = |decibels| {
            check_step(
                &step_up(Zone::Main),
                false,
                &state_with(Zone::Main, Some(decibels)),
            )
        };
        assert_eq!(main(-0.5), Ok(()));
        assert_eq!(
            main(0.0),
            Err(QuietRefusal::StepWouldPassQuiet { from_decibels: 0.0 })
        );
        let zone_two = check_step(
            &step_up(Zone::Zone2),
            false,
            &state_with(Zone::Zone2, Some(-0.5)),
        );
        assert_eq!(
            zone_two,
            Err(QuietRefusal::StepWouldPassQuiet {
                from_decibels: -0.5
            })
        );
    }

    #[test]
    fn check_step_refuses_unknown_volume() {
        let result = check_step(&step_up(Zone::Main), false, &state_with(Zone::Main, None));
        assert_eq!(result, Err(QuietRefusal::UnknownVolume));
    }

    #[test]
    fn check_step_ignores_down_and_loud() {
        let at_zero = state_with(Zone::Main, Some(0.0));
        assert_eq!(check_step(&step_up(Zone::Main), true, &at_zero), Ok(()));
        let down = Command::StepVolume {
            zone: Zone::Main,
            up: false,
        };
        assert_eq!(
            check_step(&down, false, &state_with(Zone::Main, None)),
            Ok(())
        );
    }
}
