//! The values of Audyssey, against the simulator on tokio's paused clock.

use std::time::Duration;

use denon_core::{
    AudysseyRefusal, AudysseySetting, AudysseySettingKind, Command, Confirmation, ConnectionState,
    DeviceConfiguration, DynamicVolumeLevel, Error, KnownDynamicVolumeLevel, KnownMultEqMode,
    MultEqMode, REFERENCE_LEVEL_DECIBELS, Receiver, ReceiverHandle, ReceiverState,
    SETTABLE_MULT_EQ_MODES, SimulatedReceiver, SimulatorProfile, audyssey_refusal,
};
use tokio::time::Instant;

const DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(5);
/// By then every read after going online has ended.
const ALL_READ: Duration = Duration::from_secs(25);

struct Bench {
    receiver: SimulatedReceiver,
    handle: ReceiverHandle,
}

impl Bench {
    /// Online and everything read.
    async fn online(profile: SimulatorProfile) -> Self {
        let receiver = SimulatedReceiver::start(profile).await;
        let device = DeviceConfiguration {
            name: "Simulated".to_owned(),
            host: receiver.telnet_address().ip().to_string(),
            mac: None,
            web_control_url: None,
        };
        let handle = Receiver::spawn_with_ports(device, receiver.device_ports());
        let deadline = Instant::now() + DEADLINE;
        while handle.snapshot().connection != ConnectionState::Online {
            assert!(Instant::now() < deadline, "never online");
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        tokio::time::sleep(ALL_READ).await;
        Self { receiver, handle }
    }

    fn state(&self) -> ReceiverState {
        self.handle.snapshot().state
    }

    async fn set(&self, setting: AudysseySetting) -> Result<Confirmation, Error> {
        self.handle.send(Command::SetAudyssey(setting)).await
    }

    async fn is_confirmed(&self, setting: AudysseySetting) {
        let confirmation = self.set(setting).await;
        let confirmation = confirmation.unwrap_or_else(|error| panic!("{setting:?}: {error}"));
        assert!(confirmation.sent, "{setting:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn every_audyssey_value_is_set_and_kept() {
    let bench = Bench::online(SimulatorProfile::X3600h).await;
    for on in [true, false, true] {
        bench.is_confirmed(AudysseySetting::DynamicEq(on)).await;
        assert_eq!(bench.state().audio.dynamic_eq, Some(on));
    }
    for level in KnownDynamicVolumeLevel::ALL {
        bench
            .is_confirmed(AudysseySetting::DynamicVolume(*level))
            .await;
        let told = bench.state().audio.dynamic_volume;
        assert_eq!(told, Some(DynamicVolumeLevel::Known(*level)));
    }
    let [as_it_was, others @ ..] = REFERENCE_LEVEL_DECIBELS;
    for decibels in others.into_iter().chain([as_it_was]) {
        bench
            .is_confirmed(AudysseySetting::ReferenceLevel(decibels))
            .await;
        assert_eq!(bench.state().audio.reference_level, Some(decibels));
    }
    let [as_it_was, others @ ..] = SETTABLE_MULT_EQ_MODES;
    for mode in others.into_iter().chain([as_it_was]) {
        bench.is_confirmed(AudysseySetting::MultEq(mode)).await;
        assert_eq!(bench.state().audio.mult_eq, Some(MultEqMode::Known(mode)));
    }
}

#[tokio::test(start_paused = true)]
async fn an_audyssey_value_the_receiver_has_is_not_sent() {
    let bench = Bench::online(SimulatorProfile::X3600h).await;
    let same = AudysseySetting::MultEq(KnownMultEqMode::Audyssey);
    let confirmation = bench.set(same).await.expect("already set");
    assert!(!confirmation.sent);
}

/// Measured on the X3600H (2027-01-01).
#[tokio::test(start_paused = true)]
async fn dynamic_eq_switches_mult_eq_on_first() {
    let bench = Bench::online(SimulatorProfile::X3600h).await;
    let off = AudysseySetting::MultEq(KnownMultEqMode::Off);
    bench.is_confirmed(off).await;
    bench.is_confirmed(AudysseySetting::DynamicEq(true)).await;
    let audio = bench.state().audio;
    let mode = MultEqMode::Known(KnownMultEqMode::Audyssey);
    assert_eq!((audio.mult_eq, audio.dynamic_eq), (Some(mode), Some(true)));
}

/// Measured on the X3600H (2027-01-01): no echo and no change.
#[tokio::test(start_paused = true)]
async fn the_reference_level_is_ignored_while_dynamic_eq_is_off() {
    let bench = Bench::online(SimulatorProfile::X3600h).await;
    assert_eq!(bench.state().audio.dynamic_eq, Some(false));
    let ignored = bench.set(AudysseySetting::ReferenceLevel(5)).await;
    assert!(
        matches!(ignored, Err(Error::Unconfirmed { .. })),
        "{ignored:?}"
    );
    assert_eq!(bench.state().audio.reference_level, Some(0));
    let kind = AudysseySettingKind::ReferenceLevel;
    let refusal = audyssey_refusal(&bench.state(), kind);
    assert_eq!(refusal, Some(AudysseyRefusal::DynamicEqOff));
}

/// The X3800H without a calibration told so on its web page only (2026-10-23).
#[tokio::test(start_paused = true)]
async fn without_a_calibration_every_audyssey_value_is_ignored() {
    let receiver_is = |calibrated| async move {
        let bench = Bench::online(SimulatorProfile::X3600h).await;
        bench.receiver.set_audyssey_calibrated(calibrated);
        bench.receiver.drop_connections();
        tokio::time::sleep(ALL_READ * 2).await;
        bench
    };
    let bench = receiver_is(false).await;
    assert_eq!(bench.state().audio.audyssey_calibrated, Some(false));
    let ignored = bench.set(AudysseySetting::DynamicEq(true)).await;
    assert!(
        matches!(ignored, Err(Error::Unconfirmed { .. })),
        "{ignored:?}"
    );
    let calibrated = receiver_is(true).await;
    assert_eq!(calibrated.state().audio.audyssey_calibrated, Some(true));
    calibrated
        .is_confirmed(AudysseySetting::DynamicEq(true))
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_model_with_dirac_is_sent_no_audyssey_value() {
    let bench = Bench::online(SimulatorProfile::X3800h).await;
    let refused = bench.set(AudysseySetting::DynamicEq(true)).await;
    assert!(matches!(refused, Err(Error::Unsupported(_))), "{refused:?}");
    let lines = bench.receiver.sent_lines();
    assert!(lines.iter().all(|(_, line)| line != "PSDYNEQ ON"));
}
