//! What may overtake what: the one place that says which commands wait while a source request is
//! held back, and which values a command still on its way may move besides its own.

use std::collections::BTreeMap;

use denon_protocol::{
    AudysseySetting, CoalescingKey, Command, DeviceDetail, DeviceDetailKind, SetupValueKind,
    SoundDetailKind, StateChange, Zone,
};
use tokio::time::Instant;

use super::pending::Confirmations;

const NO_ZONE: &[Zone] = &[];
const MAIN: &[Zone] = &[Zone::Main];
const ZONE_2: &[Zone] = &[Zone::Zone2];
pub(super) const EVERY_ZONE: &[Zone] = &[Zone::Main, Zone::Zone2];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    /// Switches the zone's source itself.
    Source,
    /// Belongs to the source asked for before it: the receiver keeps the value per source, or,
    /// starting All Zone Stereo, plays that source in zone 2 too.
    PerSource,
    /// Keeps its place behind a source request, but stays meant without it.
    AfterSource,
    PowerOn,
    /// Makes a source asked for before it pointless: carried out later, it would switch zone 2
    /// on again.
    PowerOff,
    /// Means the same whichever source plays.
    Any,
}

/// The zones a command acts on and how it stands to their source; no zone for what concerns
/// the receiver as a whole.
fn place(command: &Command) -> (&'static [Zone], Order) {
    match command {
        Command::SelectSource { zone, .. } | Command::QuickSelectRecall { zone, .. } => {
            (one(*zone), Order::Source)
        }
        Command::ZonePower { zone, on } => (one(*zone), power(*on)),
        Command::SystemPower { on } => (EVERY_ZONE, power(*on)),
        Command::SelectSoundMode(_)
        | Command::SelectSoundModeCategory(_)
        | Command::StepSoundMode { .. }
        | Command::SubwooferLevel { .. }
        | Command::DiracSlot(_) => (MAIN, Order::PerSource),
        Command::SetSoundDetail(detail) if detail.kind() == SoundDetailKind::BassSync => {
            (MAIN, Order::PerSource)
        }
        Command::SetDeviceDetail(detail) if is_kept_per_source(detail.kind()) => {
            (MAIN, Order::PerSource)
        }
        Command::SetSetupValue {
            kind: SetupValueKind::AutoLipSync | SetupValueKind::VideoSelect,
            ..
        } => (MAIN, Order::PerSource),
        // Not measured: the receiver may keep the graphic EQ and Audyssey per source.
        Command::SetSetupValue {
            kind: SetupValueKind::EqualizerSpeakers,
            ..
        }
        | Command::SetEqualizerCurve(_)
        | Command::SetAudyssey(_) => (MAIN, Order::PerSource),
        _ if starts_all_zone_stereo(command) => (EVERY_ZONE, Order::PerSource),
        _ if is_all_zone_stereo(command) => (EVERY_ZONE, Order::AfterSource),
        Command::SetVolume { zone, .. }
        | Command::StepVolume { zone, .. }
        | Command::Mute { zone, .. }
        | Command::Sleep { zone, .. } => (one(*zone), Order::Any),
        Command::ToneControl(_)
        | Command::Bass(_)
        | Command::Treble(_)
        | Command::SubwooferMode(_)
        | Command::Lfe(_)
        | Command::StepChannelLevel { .. }
        | Command::SetSoundDetail(_) => (MAIN, Order::Any),
        Command::Zone2Bass(_)
        | Command::Zone2Treble(_)
        | Command::Zone2ChannelLevel { .. }
        | Command::SetZone2Setting(_) => (ZONE_2, Order::Any),
        Command::Dimmer(_)
        | Command::AutoStandby(_)
        | Command::SpeakerLevel { .. }
        | Command::SpeakerDistance { .. }
        | Command::Crossover { .. }
        | Command::TactileTransducer(_)
        | Command::TactileTransducerLevel(_)
        | Command::TactileTransducerLowPass(_)
        | Command::SetDeviceDetail(_)
        | Command::SetSetupValue { .. }
        | Command::SetTriggerEntry { .. }
        | Command::SetSourceName { .. }
        | Command::SetSourceUsage { .. }
        | Command::SetSourceConnector { .. }
        | Command::SetSourceInputMode { .. }
        | Command::SetSourceLevel { .. }
        | Command::SetSourceHdcp { .. }
        | Command::SetSourceSignalFormat { .. }
        | Command::MenuKey(_)
        | Command::OnScreenMenu { .. }
        | Command::Query(_) => (NO_ZONE, Order::Any),
    }
}

fn one(zone: Zone) -> &'static [Zone] {
    match zone {
        Zone::Main => MAIN,
        Zone::Zone2 => ZONE_2,
    }
}

fn power(on: bool) -> Order {
    if on { Order::PowerOn } else { Order::PowerOff }
}

/// Starts or stops All Zone Stereo, which moves zone 2's power, source and volume and the main
/// zone's sound mode.
pub(super) fn is_all_zone_stereo(command: &Command) -> bool {
    matches!(
        command,
        Command::SetSetupValue {
            kind: SetupValueKind::AllZoneStereo,
            ..
        }
    )
}

fn starts_all_zone_stereo(command: &Command) -> bool {
    matches!(command, Command::SetSetupValue { kind, value }
        if denon_protocol::starts_all_zone_stereo(*kind, value))
}

/// Whether `command` waits in the queue while All Zone Stereo starts or stops: the receiver
/// carries that out over two seconds and would move the command's value after it.
pub fn waits_behind_all_zone_stereo(command: &Command) -> bool {
    let (zones, order) = place(command);
    let switches_zone2 = zones.contains(&Zone::Zone2) && order != Order::Any;
    sets_sound_mode(command) || switches_zone2
}

pub(super) fn sets_sound_mode(command: &Command) -> bool {
    matches!(
        command,
        Command::SelectSoundMode(_)
            | Command::SelectSoundModeCategory(_)
            | Command::StepSoundMode { .. }
    )
}

/// Besides these, the Dirac slot, the subwoofer level, Bass Sync (`PCBSC`) and, by the owner's manual, Auto Lip Sync.
fn is_kept_per_source(kind: DeviceDetailKind) -> bool {
    matches!(
        kind,
        DeviceDetailKind::VideoProcessing | DeviceDetailKind::Upscaler
    )
}

/// Whether `command` can wait in the queue behind a source request of `zone` that a quick
/// select recall holds back, so that its answer comes as late as that request's. A volume waits
/// when a recall of its zone waits there too.
pub fn waits_behind_source(command: &Command, zone: Zone) -> bool {
    let (zones, order) = place(command);
    let bound = matches!(
        order,
        Order::Source | Order::PerSource | Order::AfterSource | Order::PowerOn
    );
    (bound || is_volume(command)) && zones.contains(&zone)
}

/// Goes through the queued commands in order and says which of them switching off makes
/// pointless: the source requests and quick selects of the zones switched off, and what was
/// queued after such a request because it belongs to its source. Sent alone it would land on
/// another source.
pub(super) struct Dropping {
    switched_off: &'static [Zone],
    /// The zones a source request was dropped for.
    dropped_sources: Vec<Zone>,
}

impl Dropping {
    /// `later` is the command that may switch off.
    pub fn by(later: &Command) -> Self {
        let (zones, order) = place(later);
        Self {
            switched_off: if order == Order::PowerOff {
                zones
            } else {
                NO_ZONE
            },
            dropped_sources: Vec::new(),
        }
    }

    pub fn drops(&mut self, earlier: &Command) -> bool {
        let (zones, order) = place(earlier);
        let in_one_of = |chosen: &[Zone]| zones.iter().any(|zone| chosen.contains(zone));
        match order {
            Order::Source if in_one_of(self.switched_off) => {
                self.dropped_sources.extend(zones);
                true
            }
            Order::PerSource => in_one_of(&self.dropped_sources),
            _ => false,
        }
    }
}

/// When each zone was last switched off, and the last source request that dropped, as the places
/// of these commands in the order the callers asked in. A command still reading its value then
/// reaches the actor only after the power-off.
#[derive(Debug, Default)]
pub(super) struct SwitchedOff {
    asked_at: BTreeMap<Zone, u64>,
    dropped_sources: BTreeMap<Zone, u64>,
}

impl SwitchedOff {
    pub fn note(&mut self, command: &Command, asked_at: u64) {
        let (zones, order) = place(command);
        if order != Order::PowerOff {
            return;
        }
        for zone in zones {
            let latest = self.asked_at.entry(*zone).or_default();
            *latest = asked_at.max(*latest);
            self.dropped_sources.remove(zone);
        }
    }

    /// Remembers a command the power-off dropped, for what belongs to its source and comes later.
    pub fn note_dropped(&mut self, command: &Command, asked_at: u64) {
        let (zones, order) = place(command);
        if order != Order::Source {
            return;
        }
        for zone in zones {
            let latest = self.dropped_sources.entry(*zone).or_default();
            *latest = asked_at.max(*latest);
        }
    }

    /// Whether `command`, asked for before its zone was switched off, chooses a source or belongs
    /// to one that was dropped.
    pub fn supersedes(&self, command: &Command, asked_at: u64) -> bool {
        let (zones, order) = place(command);
        zones.iter().any(|zone| {
            let is_before_off = self.asked_at.get(zone).is_some_and(|off| asked_at < *off);
            let source = self.dropped_sources.get(zone);
            let source_dropped = source.is_some_and(|source| *source < asked_at);
            let is_pointless =
                order == Order::Source || (order == Order::PerSource && source_dropped);
            is_before_off && is_pointless
        })
    }
}

/// Goes through the queued commands in order and says which of them wait.
///
/// Sent before a recall's own source line a source request would be overwritten, and judged
/// against the old source it would be dropped as already set; it waits until the recall settled.
/// The later source moves and per-source values of its zone keep their order behind it, and
/// behind a power command that waits there everything waits that its zone's power decides about. A
/// volume waits behind a waiting command that may set the volume of its zone (a recall, a zone 2
/// source with its power-on volume), which would otherwise overwrite the volume asked for later.
/// What All Zone Stereo moves waits while it is unanswered or waits itself.
pub(super) struct Waiting<'a> {
    confirmations: &'a Confirmations,
    now: Instant,
    held_sources: Vec<Zone>,
    held_power: Vec<Zone>,
    held_volumes: Vec<Zone>,
    all_zone_stereo_ahead: bool,
}

impl<'a> Waiting<'a> {
    pub fn new(confirmations: &'a Confirmations, now: Instant) -> Self {
        Self {
            confirmations,
            now,
            held_sources: Vec::new(),
            held_power: Vec::new(),
            held_volumes: Vec::new(),
            all_zone_stereo_ahead: confirmations.all_zone_stereo_runs(),
        }
    }

    pub fn waits(&mut self, command: &Command) -> bool {
        let (zones, order) = place(command);
        let in_one_of = |held: &[Zone]| zones.iter().any(|zone| held.contains(zone));
        let recall_runs = matches!(command, Command::SelectSource { zone, .. }
            if self.confirmations.source_may_move(*zone, self.now));
        let behind_source = order != Order::Any && in_one_of(&self.held_sources);
        let behind_volume = is_volume(command) && in_one_of(&self.held_volumes);
        let behind_all_zone_stereo =
            self.all_zone_stereo_ahead && waits_behind_all_zone_stereo(command);
        let waits = recall_runs
            || behind_source
            || behind_volume
            || behind_all_zone_stereo
            || in_one_of(&self.held_power);
        if !waits {
            return false;
        }
        if order == Order::Source {
            self.held_sources.extend(zones);
        }
        if matches!(order, Order::PowerOn | Order::PowerOff) {
            self.held_power.extend(zones);
        }
        self.all_zone_stereo_ahead |= is_all_zone_stereo(command);
        if starts_all_zone_stereo(command) {
            self.held_power.push(Zone::Zone2);
        }
        let volumes_moved = EVERY_ZONE
            .iter()
            .filter(|zone| moves_volume_besides(command, **zone));
        self.held_volumes.extend(volumes_moved);
        true
    }
}

fn is_volume(command: &Command) -> bool {
    matches!(
        command,
        Command::SetVolume { .. } | Command::StepVolume { .. }
    )
}

/// Whether `command`, under way, may also move the value of `change`, which it does not set, so
/// the value reported now does not say where the receiver ends up.
pub(super) fn moves_besides(command: &Command, change: &StateChange) -> bool {
    if is_all_zone_stereo(command) {
        return is_moved_by_all_zone_stereo(change);
    }
    if let StateChange::ZoneVolume { zone, .. } = change {
        return moves_volume_besides(command, *zone);
    }
    match command {
        Command::SelectSource { zone, .. } => {
            (*zone == Zone::Main && is_per_source_value(change)) || is_power_of_zone2(*zone, change)
        }
        Command::QuickSelectRecall { zone, .. } => {
            *zone == Zone::Main && is_per_source_value(change)
        }
        Command::SystemPower { .. } => matches!(change, StateChange::ZonePower { .. }),
        Command::ZonePower { .. } => matches!(change, StateChange::SystemPower { .. }),
        Command::SetDeviceDetail(DeviceDetail::SpeakerPreset(_)) => {
            matches!(
                change,
                StateChange::SpeakerSetup(_) | StateChange::DiracActiveSlot(_)
            ) || is_of_the_graphic_eq(change)
        }
        Command::SetAudyssey(AudysseySetting::DynamicEq(true)) => {
            matches!(change, StateChange::MultEq(_))
        }
        _ => false,
    }
}

/// Whether `command` may move the volume of `zone` without being a volume command itself.
pub(super) fn moves_volume_besides(command: &Command, zone: Zone) -> bool {
    !is_volume(command) && CoalescingKey::Volume(zone).is_moved_by(command)
}

fn is_moved_by_all_zone_stereo(change: &StateChange) -> bool {
    match change {
        StateChange::SoundMode(_) => true,
        StateChange::ZonePower { zone, .. }
        | StateChange::ZoneSource { zone, .. }
        | StateChange::ZoneVolume { zone, .. } => *zone == Zone::Zone2,
        _ => false,
    }
}

/// The values the receiver keeps per source, as the receiver reports them.
fn is_per_source_value(change: &StateChange) -> bool {
    match change {
        StateChange::SoundMode(_)
        | StateChange::SubwooferLevel { .. }
        | StateChange::DiracActiveSlot(_)
        | StateChange::DynamicEq(_)
        | StateChange::DynamicVolume(_)
        | StateChange::MultEq(_)
        | StateChange::ReferenceLevel(_) => true,
        StateChange::SoundDetail(detail) => detail.kind() == SoundDetailKind::BassSync,
        StateChange::DeviceDetail(detail) => is_kept_per_source(detail.kind()),
        StateChange::SetupValue(line) => {
            let is_kept = matches!(
                line.kind,
                SetupValueKind::AutoLipSync
                    | SetupValueKind::VideoSelect
                    | SetupValueKind::VideoSelectSource
            );
            is_kept || is_of_the_graphic_eq(change)
        }
        _ => false,
    }
}

/// Whether the receiver keeps these values per source or speaker preset was not measured.
fn is_of_the_graphic_eq(change: &StateChange) -> bool {
    matches!(change, StateChange::SetupValue(line) if line.kind.is_of_the_graphic_eq())
}

/// A source switches zone 2 on when it is off.
fn is_power_of_zone2(switched: Zone, change: &StateChange) -> bool {
    let is_power = matches!(
        change,
        StateChange::ZonePower {
            zone: Zone::Zone2,
            ..
        }
    );
    switched == Zone::Zone2 && is_power
}

#[cfg(test)]
mod tests {
    use denon_protocol::{
        ChannelLevel, ConfirmationRule, Connector, ConnectorKind, CrossoverGroup, EqualizerCurve,
        EqualizerTarget, HdcpSetting, KnownAutoStandby, KnownChannel, KnownDimmerLevel,
        KnownSoundMode, KnownSoundModeCategory, KnownSource, MenuKey, QueryTarget, SignalFormat,
        SoundDetail, SoundMode, Source, SourceInputMode, SourceName, SpeakerPreset, Volume,
        Zone2Channel, Zone2Setting,
    };

    use super::*;

    const ZONES: [Zone; 2] = [Zone::Main, Zone::Zone2];

    fn is_dropped_by(earlier: &Command, later: &Command) -> bool {
        Dropping::by(later).drops(earlier)
    }

    fn volume() -> Volume {
        Volume::from_telnet("40").unwrap()
    }

    fn level() -> ChannelLevel {
        ChannelLevel::from_decibels(1.0).unwrap()
    }

    fn tuner() -> Source {
        Source::Known(KnownSource::Tuner)
    }

    fn select(zone: Zone) -> Command {
        Command::SelectSource {
            zone,
            source: tuner(),
        }
    }

    /// Commands that wait behind a source request of their zone held back.
    fn bound_to_source(zone: Zone) -> Vec<Command> {
        let mut commands = vec![
            select(zone),
            Command::QuickSelectRecall { zone, slot: 1 },
            Command::ZonePower { zone, on: true },
            Command::SystemPower { on: true },
        ];
        if zone == Zone::Main {
            commands.extend(per_source_sets());
        }
        commands.extend([true, false].map(all_zone_stereo));
        commands
    }

    fn setup_set(kind: SetupValueKind, value: &str) -> Command {
        let value = value.to_owned();
        Command::SetSetupValue { kind, value }
    }

    fn all_zone_stereo(on: bool) -> Command {
        setup_set(SetupValueKind::AllZoneStereo, if on { "ON" } else { "OFF" })
    }

    /// How many of `per_source_sets` choose the sound mode.
    const SOUND_MODE_SETS: usize = 3;

    fn per_source_sets() -> Vec<Command> {
        vec![
            Command::SelectSoundMode(SoundMode::Known(KnownSoundMode::Direct)),
            Command::SelectSoundModeCategory(KnownSoundModeCategory::Movie),
            Command::StepSoundMode { forward: true },
            Command::DiracSlot(Some(1)),
            Command::SubwooferLevel {
                index: 1,
                level: level(),
            },
            Command::SetAudyssey(AudysseySetting::DynamicEq(true)),
            Command::SetAudyssey(AudysseySetting::MultEq(
                denon_protocol::KnownMultEqMode::Flat,
            )),
            Command::SetSoundDetail(SoundDetail::BassSync(1)),
            Command::SetDeviceDetail(DeviceDetail::Upscaler(true)),
            Command::SetSetupValue {
                kind: SetupValueKind::AutoLipSync,
                value: "ON".to_owned(),
            },
            Command::SetSetupValue {
                kind: SetupValueKind::VideoSelect,
                value: "MPLAY".to_owned(),
            },
            Command::SetSetupValue {
                kind: SetupValueKind::EqualizerSpeakers,
                value: "EAC".to_owned(),
            },
            Command::SetEqualizerCurve(EqualizerCurve {
                target: EqualizerTarget::All,
                tenths: [10; 9],
            }),
        ]
    }

    fn switching_off(zone: Zone) -> Vec<Command> {
        vec![
            Command::ZonePower { zone, on: false },
            Command::SystemPower { on: false },
        ]
    }

    /// Commands that act on `zone` whatever its source.
    fn free_in(zone: Zone) -> Vec<Command> {
        let mut commands = volumes_of(zone);
        commands.extend(free_of_volume(zone));
        commands
    }

    /// The volume sets of `zone`, which a recall moves too.
    fn volumes_of(zone: Zone) -> Vec<Command> {
        vec![
            Command::SetVolume {
                zone,
                volume: volume(),
            },
            Command::StepVolume { zone, up: true },
        ]
    }

    /// `free_in` without the volume sets.
    fn free_of_volume(zone: Zone) -> Vec<Command> {
        let mut commands = vec![
            Command::Mute { zone, muted: true },
            Command::Sleep {
                zone,
                minutes: None,
            },
        ];
        commands.extend(match zone {
            Zone::Main => vec![
                Command::ToneControl(true),
                Command::Bass(1),
                Command::Treble(1),
                Command::SubwooferMode(true),
                Command::Lfe(-1),
                Command::StepChannelLevel {
                    channel: KnownChannel::Center,
                    up: true,
                },
                Command::SetSoundDetail(SoundDetail::Imax(denon_protocol::ImaxMode::Auto)),
            ],
            Zone::Zone2 => vec![
                Command::Zone2Bass(1),
                Command::Zone2Treble(1),
                Command::Zone2ChannelLevel {
                    channel: Zone2Channel::FrontLeft,
                    decibels: 1,
                },
                Command::SetZone2Setting(Zone2Setting::HighPass(true)),
            ],
        });
        commands
    }

    /// Commands that concern no zone.
    fn of_the_receiver() -> Vec<Command> {
        let source = tuner();
        vec![
            Command::Dimmer(KnownDimmerLevel::Off),
            Command::AutoStandby(KnownAutoStandby::Off),
            Command::SpeakerLevel {
                channel: KnownChannel::Center,
                level: level(),
            },
            Command::SpeakerDistance {
                channel: KnownChannel::Center,
                raw: 1,
            },
            Command::Crossover {
                group: CrossoverGroup::ALL[0],
                hertz: 80,
            },
            Command::TactileTransducer(true),
            Command::TactileTransducerLevel(1),
            Command::TactileTransducerLowPass(80),
            Command::SetDeviceDetail(DeviceDetail::SpeakerPreset(SpeakerPreset::Two)),
            Command::SetSetupValue {
                kind: SetupValueKind::Zone2PowerOnVolume,
                value: "40".to_owned(),
            },
            Command::SetSourceName {
                source: source.clone(),
                name: SourceName::new("Radio").unwrap(),
            },
            Command::SetSourceUsage {
                source: source.clone(),
                used: true,
            },
            Command::SetSourceConnector {
                source: source.clone(),
                kind: ConnectorKind::Hdmi,
                connector: Connector::Off,
            },
            Command::SetSourceInputMode {
                source: source.clone(),
                mode: SourceInputMode::Auto,
            },
            Command::SetSourceLevel {
                source: source.clone(),
                decibels: 1,
            },
            Command::SetSourceHdcp {
                source: source.clone(),
                setting: HdcpSetting::Auto,
            },
            Command::SetSourceSignalFormat {
                source,
                format: SignalFormat::Standard,
            },
            Command::MenuKey(MenuKey::Enter),
            Command::OnScreenMenu { open: true },
            Command::Query(QueryTarget::DiracSlot),
        ]
    }

    /// Every kind of command, each against a held source of every zone.
    #[test]
    fn only_what_belongs_to_a_held_source_waits_behind_it() {
        let recall = |zone| Command::QuickSelectRecall { zone, slot: 1 };
        for held in ZONES {
            let mut confirmations = Confirmations::default();
            let now = Instant::now();
            confirmations.expect(0, String::new(), recall(held), now, Vec::new());
            let waits = |command: &Command| {
                let mut waiting = Waiting::new(&confirmations, now);
                assert!(waiting.waits(&select(held)));
                waiting.waits(command)
            };
            let other = match held {
                Zone::Main => Zone::Zone2,
                Zone::Zone2 => Zone::Main,
            };
            for command in bound_to_source(held) {
                assert!(
                    waits(&command),
                    "{command:?} overtook the source of {held:?}"
                );
                assert!(waits_behind_source(&command, held), "{command:?}");
            }
            let others = bound_to_source(other)
                .into_iter()
                .filter(|command| !bound_to_source(held).contains(command));
            let free = others
                .chain(free_of_volume(held))
                .chain(free_in(other))
                .chain(of_the_receiver())
                .chain([Command::ZonePower {
                    zone: other,
                    on: false,
                }]);
            for command in free {
                assert!(!waits(&command), "{command:?} waits for {held:?}");
                assert!(!waits_behind_source(&command, held), "{command:?}");
                assert!(!is_dropped_by(&select(held), &command), "{command:?}");
            }
            for command in switching_off(held) {
                assert!(is_dropped_by(&select(held), &command), "{command:?}");
                assert!(is_dropped_by(&recall(held), &command), "{command:?}");
                assert!(
                    !is_dropped_by(&recall(other), &command)
                        || command == Command::SystemPower { on: false }
                );
            }
            let source_moves_volume = held == Zone::Zone2;
            for command in volumes_of(held) {
                assert_eq!(waits(&command), source_moves_volume, "{command:?}");
                assert!(waits_behind_source(&command, held), "{command:?}");
                assert!(!is_dropped_by(&select(held), &command), "{command:?}");
                let mut waiting = Waiting::new(&confirmations, now);
                assert!(waiting.waits(&select(held)));
                assert!(waiting.waits(&recall(held)));
                assert!(waiting.waits(&command), "{command:?} overtook a recall");
            }
        }
    }

    /// Queued in the order source, what belongs to it, recall, what belongs to the recall's source:
    /// switching off makes the recall as pointless as the source.
    #[test]
    fn switching_off_drops_what_belongs_to_a_dropped_source_only() {
        for off in switching_off(Zone::Main) {
            for command in per_source_sets() {
                let mut dropping = Dropping::by(&off);
                assert!(!dropping.drops(&command), "{command:?} without a source");
                assert!(dropping.drops(&select(Zone::Main)));
                assert!(dropping.drops(&command), "{command:?}");
                assert!(dropping.drops(&Command::QuickSelectRecall {
                    zone: Zone::Main,
                    slot: 1
                }));
                assert!(dropping.drops(&command), "{command:?} after a recall");
            }
            let mut dropping = Dropping::by(&off);
            assert!(dropping.drops(&select(Zone::Main)));
            let kept = free_in(Zone::Main)
                .into_iter()
                .chain(free_in(Zone::Zone2))
                .chain(of_the_receiver());
            for command in kept {
                assert!(!dropping.drops(&command), "{command:?}");
            }
        }
        for later in switching_off(Zone::Zone2)
            .iter()
            .chain(&free_in(Zone::Main))
        {
            let mut dropping = Dropping::by(later);
            let drops_main = *later == Command::SystemPower { on: false };
            assert_eq!(dropping.drops(&select(Zone::Main)), drops_main);
            for command in per_source_sets() {
                assert_eq!(dropping.drops(&command), drops_main, "{later:?}");
            }
        }
    }

    /// All Zone Stereo under way, or itself waiting behind a held source of the main zone.
    #[test]
    fn what_all_zone_stereo_moves_waits_behind_it() {
        let now = Instant::now();
        for on in [true, false] {
            let mut running = Confirmations::default();
            let command = all_zone_stereo(on);
            running.expect(0, String::new(), command.clone(), now, Vec::new());
            let recall = Command::QuickSelectRecall {
                zone: Zone::Main,
                slot: 1,
            };
            let mut recalling = Confirmations::default();
            recalling.expect(0, String::new(), recall, now, Vec::new());
            let waits = |command: &Command| {
                let mut held = Waiting::new(&recalling, now);
                assert!(held.waits(&select(Zone::Main)));
                assert!(held.waits(&all_zone_stereo(on)));
                [
                    Waiting::new(&running, now).waits(command),
                    held.waits(command),
                ]
            };
            let waiting = bound_to_source(Zone::Zone2)
                .into_iter()
                .chain(switching_off(Zone::Zone2))
                .chain(per_source_sets().into_iter().take(SOUND_MODE_SETS));
            for command in waiting {
                assert_eq!(waits(&command), [true, true], "{command:?}");
                assert!(waits_behind_all_zone_stereo(&command), "{command:?}");
            }
            for command in free_in(Zone::Main).into_iter().chain(of_the_receiver()) {
                assert_eq!(waits(&command), [false, false], "{command:?}");
                assert!(!waits_behind_all_zone_stereo(&command), "{command:?}");
            }
            for command in free_of_volume(Zone::Zone2) {
                assert_eq!(waits(&command), [false, on], "{command:?} needs zone 2 on");
            }
        }
    }

    #[test]
    fn a_power_command_that_waits_is_not_overtaken_by_the_next_one() {
        let now = Instant::now();
        let mut confirmations = Confirmations::default();
        confirmations.expect(0, String::new(), all_zone_stereo(true), now, Vec::new());
        let mut waiting = Waiting::new(&confirmations, now);
        assert!(waiting.waits(&Command::SystemPower { on: false }));
        assert!(waiting.waits(&Command::ZonePower {
            zone: Zone::Main,
            on: true
        }));
    }

    #[test]
    fn switching_off_drops_the_start_of_all_zone_stereo_with_its_source_only() {
        for (on, is_dropped) in [(true, true), (false, false)] {
            let off = Command::SystemPower { on: false };
            let mut dropping = Dropping::by(&off);
            assert!(!dropping.drops(&all_zone_stereo(on)));
            assert!(dropping.drops(&select(Zone::Main)));
            assert_eq!(dropping.drops(&all_zone_stereo(on)), is_dropped);
        }
    }

    /// Sent before the power-on they follow, these would reach a zone that is still off.
    #[test]
    fn what_needs_the_zone_on_waits_behind_a_held_power_on() {
        let confirmations = Confirmations::default();
        for command in free_in(Zone::Main)
            .into_iter()
            .chain(free_in(Zone::Zone2))
            .chain(bound_to_source(Zone::Main))
            .chain(switching_off(Zone::Main))
        {
            let mut waiting = Waiting::new(&confirmations, Instant::now());
            waiting.held_sources.push(Zone::Zone2);
            assert!(waiting.waits(&Command::SystemPower { on: true }));
            assert!(waiting.waits(&command), "{command:?}");
        }
    }

    fn expected(command: &Command) -> Option<StateChange> {
        match command.confirmation() {
            ConfirmationRule::Exact(expected) => Some(expected),
            ConfirmationRule::Family(_) | ConfirmationRule::Unanswered => None,
        }
    }

    /// Every set against every other one on its way: the values in `moved` are not settled.
    #[test]
    fn a_value_another_command_may_move_is_not_settled() {
        let zone_power = |zone| Command::ZonePower { zone, on: false };
        let set_volume = |zone| Command::SetVolume {
            zone,
            volume: volume(),
        };
        let recall = |zone| Command::QuickSelectRecall { zone, slot: 1 };
        let with_volume = |zone, mut moved: Vec<Command>| {
            moved.push(set_volume(zone));
            moved
        };
        let mut preset_values: Vec<Command> = of_the_receiver()
            .into_iter()
            .filter(|command| matches!(expected(command), Some(StateChange::SpeakerSetup(_))))
            .collect();
        preset_values.push(Command::DiracSlot(Some(1)));
        let of_the_graphic_eq = per_source_sets()
            .into_iter()
            .filter(|command| expected(command).is_some_and(|value| is_of_the_graphic_eq(&value)));
        preset_values.extend(of_the_graphic_eq);
        let moved_by_all_zone_stereo = || {
            let sound_mode = Command::SelectSoundMode(SoundMode::Known(KnownSoundMode::Direct));
            let zone2 = vec![zone_power(Zone::Zone2), select(Zone::Zone2), sound_mode];
            with_volume(Zone::Zone2, zone2)
        };
        let cases = [
            (all_zone_stereo(true), moved_by_all_zone_stereo()),
            (all_zone_stereo(false), moved_by_all_zone_stereo()),
            (
                setup_set(SetupValueKind::Zone2VolumeLevel, "40"),
                with_volume(Zone::Zone2, Vec::new()),
            ),
            (select(Zone::Main), per_source_sets()),
            (
                select(Zone::Zone2),
                with_volume(Zone::Zone2, vec![zone_power(Zone::Zone2)]),
            ),
            (
                recall(Zone::Main),
                with_volume(Zone::Main, per_source_sets()),
            ),
            (recall(Zone::Zone2), with_volume(Zone::Zone2, Vec::new())),
            (
                Command::SystemPower { on: true },
                with_volume(
                    Zone::Main,
                    with_volume(Zone::Zone2, ZONES.map(zone_power).to_vec()),
                ),
            ),
            (
                Command::SystemPower { on: false },
                ZONES.map(zone_power).to_vec(),
            ),
            (
                Command::ZonePower {
                    zone: Zone::Main,
                    on: true,
                },
                with_volume(Zone::Main, vec![Command::SystemPower { on: false }]),
            ),
            (
                Command::ZonePower {
                    zone: Zone::Zone2,
                    on: true,
                },
                with_volume(Zone::Zone2, vec![Command::SystemPower { on: false }]),
            ),
            (
                zone_power(Zone::Zone2),
                vec![Command::SystemPower { on: false }],
            ),
            (
                Command::SetDeviceDetail(DeviceDetail::SpeakerPreset(SpeakerPreset::Two)),
                preset_values,
            ),
            (
                Command::StepVolume {
                    zone: Zone::Main,
                    up: true,
                },
                Vec::new(),
            ),
            (Command::Lfe(-1), Vec::new()),
            (
                Command::SetAudyssey(AudysseySetting::DynamicEq(true)),
                vec![Command::SetAudyssey(AudysseySetting::MultEq(
                    denon_protocol::KnownMultEqMode::Flat,
                ))],
            ),
        ];
        let sets = || {
            ZONES
                .into_iter()
                .flat_map(|zone| [bound_to_source(zone), switching_off(zone), free_in(zone)])
                .flatten()
                .chain(of_the_receiver())
        };
        for (under_way, moved) in cases {
            for command in sets() {
                let Some(value) = expected(&command) else {
                    continue;
                };
                let is_power_set = matches!(command, Command::ZonePower { .. });
                let same_value = |wanted: &Command| {
                    let same_zone = is_power_set
                        && matches!((wanted, &command),
                            (Command::ZonePower { zone: wanted, .. }, Command::ZonePower { zone, .. })
                                if wanted == zone);
                    let system = matches!(
                        (wanted, &command),
                        (Command::SystemPower { .. }, Command::SystemPower { .. })
                    );
                    *wanted == command || same_zone || system
                };
                assert_eq!(
                    moves_besides(&under_way, &value),
                    moved.iter().any(same_value),
                    "{command:?} during {under_way:?}"
                );
            }
        }
    }
}
