mod actor;
mod auxiliary;
mod cable_test;
#[cfg(test)]
mod captured_log;
mod configuration;
mod connection;
mod cover;
mod devices;
mod discovery;
mod error;
pub mod files;
mod graphic_eq;
mod hdmi_test;
mod heos_link;
mod http;
mod mac;
mod pacing;
mod queue;
mod queue_edit;
mod receiver_mark;
mod refusal;
#[cfg(feature = "test-support")]
mod simulator;
mod station_name;
mod tcp_connect;
mod telnet_io;
mod tls;
mod volume_guard;

#[cfg(feature = "test-support")]
pub use actor::DevicePorts;
pub use actor::{
    Confirmation, EVENT_CHANNEL_CAPACITY, Event, HELD_SOURCE_ANSWER_DEADLINE, HdmiOffered,
    HdmiRead, InputSetupRead, LONGEST_CONFIRM_DEADLINE, NOT_ON_HEOS_SOURCE, Receiver,
    ReceiverHandle, SOURCE_SETUP_LISTS, SWITCH_ANSWER_DEADLINE, Snapshot, SpeakerSetupRead,
    Startup, is_asked_about, is_speaker_setup_value, selection_deadline,
    waits_behind_all_zone_stereo, waits_behind_source,
};
#[cfg(feature = "test-support")]
pub use auxiliary::setup_overview_offered_with_ports;
pub use auxiliary::{is_heos_source, setup_overview_offered};
pub use cable_test::{
    CableTestFailure, CableTestRecord, CableTestRestore, CableTestRun, HdmiDifference, HdmiSetting,
};
pub use configuration::{Configuration, DeviceConfiguration};
pub use connection::ConnectionState;
pub use cover::fetch_cover;
/// Applications depend on denon-core only, so every protocol type the documented surface names
/// (commands, events, the snapshot with state and capabilities, the auxiliary reads) is
/// re-exported here. Protocol methods that exist for denon-core itself and name types outside
/// this list (`Command::confirmation`, `ReceiverState::apply` …) are `#[doc(hidden)]`.
pub use denon_protocol::{
    AUDIO_DELAY_MILLISECONDS, AudioState, AudysseySetting, AudysseySettingKind, AuroMaticMode,
    AuroMaticPreset, AutoStandby, Availability, BASS_SYNC_LEVELS, BASS_TREBLE_DECIBELS,
    BluetoothOutput, BrowseContainer, BrowseEntry, BrowseEntryKind, BrowseLocation, BrowsePage,
    CROSSOVER_HERTZ, CableRate, Capabilities, Changed, Channel, ChannelCell, ChannelLevel,
    ChannelPresence, Colorimetry, ColourSpace, Command, Connector, ConnectorKind, CrossoverGroup,
    CrossoverSetting, DELAY_TIME_MILLISECONDS, DIRAC_SLOTS, DeviceDetail, DeviceDetailKind,
    DeviceIdentifier, DeviceServices, DeviceSettings, DimmerLevel, DiracChannel, DiracSlot,
    DiracSlotState, DistanceUnit, DynamicCompression, DynamicVolumeLevel, EFFECT_LEVEL_DECIBELS,
    EQUALIZER_BAND_HERTZ, EQUALIZER_STEP_TENTHS, EQUALIZER_TENTHS, EcoMode, EqualizerBands,
    EqualizerCurve, EqualizerSpeakers, EqualizerTarget, EqualizerTargets, FeetRatio, FrameRate,
    FrontSpeakers, HDMI_SETTING_SOURCES, HdcpSetting, HdmiAudioOutput, HdmiFault, HdmiFaultPart,
    HdmiList, HdmiMonitor, HdmiOutput, HdmiSignal, HdmiSignalField, HdmiState, HdmiTelevision,
    HdmiTelevisionField, HeosPlayback, HeosPlayer, HistoryKind, IMAX_HIGH_PASS_HERTZ,
    IMAX_LOW_PASS_HERTZ, Identity, ImaxAudio, ImaxMode, ImaxSubwooferOutput, InOut, InputDefaults,
    InputField, InputMode, InputPageSource, InputSetupPage, Intensity, KnownAutoStandby,
    KnownChannel, KnownDimmerLevel, KnownDynamicVolumeLevel, KnownEcoMode, KnownMultEqMode,
    KnownSoundMode, KnownSoundModeCategory, KnownSource, LEVEL_LIMIT_DECIBELS, LFE_DECIBELS,
    LastInputTest, LibraryIds, LibraryItem, LibraryItemKind, LibraryPage, LibrarySection,
    MAXIMUM_DISTANCE_RAW, MAXIMUM_SET_DECIBELS, MINIMUM_VOLUME_DECIBELS, MediaKind, MenuKey,
    MenuMode, MultEqMode, MusicSource, MusicSourceKind, NO_RESOLUTION, NO_SAMPLE_RATE, NowPlaying,
    OverviewArea, OverviewEntry, OverviewGroup, OverviewPage, PixelDepth, PlayMode, PlayState,
    PlaybackCommand, Progress, ProtocolError, QUICK_SELECT_SLOTS, QueryTarget, QueueCommand,
    QueueEntry, QueueMode, QuickSelectName, RATELESS_FAMILIES, REFERENCE_LEVEL_DECIBELS,
    ReceiverNames, ReceiverState, Repeat, Resolution, ResolutionEntry, SETTABLE_DEVICE_DETAILS,
    SETTABLE_MULT_EQ_MODES, SETTABLE_ON_THE_X3800H, SETTABLE_SETUP_VALUES, SETTABLE_SOUND_DETAILS,
    SETTABLE_ZONE2_SETTINGS, SLEEP_MINUTES, SOURCE_LEVEL_DECIBELS, SOURCE_NAME_LIMIT,
    SUBWOOFER_INDICES, SUBWOOFER_OUTPUT_LFE, SearchCriterion, SetupEntry, SetupQuery, SetupValue,
    SetupValueKind, SignalFormat, SignalSide, SignalState, SleepTimer, SoundDetail,
    SoundDetailKind, SoundMode, SoundModeCategory, SoundModeMenu, SoundModeMenuEntry, Source,
    SourceInfo, SourceInputMode, SourceName, SourceNameProblem, SpeakerCurves, SpeakerLayout,
    SpeakerMap, SpeakerPreset, SpeakerSelection, SpeakerSetup, SpeakerSetupKind, SpeakerSetupLine,
    TACTILE_LEVEL_DECIBELS, TactileTransducer, TestedSignal, TestedSignals, TriggerEntry,
    UNRECOGNISED_LINE_CAPACITY, VideoProcessing, Volume, VolumeDisplay, XmlElement,
    ZONE2_BASS_TREBLE_DECIBELS, ZONE2_CHANNEL_LEVEL_DECIBELS, Zone, Zone2AutoStandby, Zone2Channel,
    Zone2Channels, Zone2HdmiAudio, Zone2Setting, Zone2SettingKind, Zone2Settings, ZoneState,
    equalizer_decibels, equalizer_targets, is_all_zone_stereo_mode, is_directly_settable,
    is_empty_channel_layout, is_settable_setup_value, menu_matches_sound_mode, menu_sound_mode,
    offered_crossover_hertz, offers_hdmi_diagnostics, settable_setup_tokens, setup_volume,
    starts_all_zone_stereo, takes_equalizer_curves, takes_trigger_sets,
};
#[cfg(feature = "test-support")]
pub use devices::discover_via_heos_with_port;
pub use devices::{Devices, discover_via_heos};
pub use discovery::{FoundReceiver, confirm_receiver, discover_receivers};
#[cfg(feature = "test-support")]
pub use discovery::{confirm_receiver_with, discover_receivers_with};
pub use error::Error;
pub use graphic_eq::{
    EqualizerPlace, graphic_eq_refusal, offered_equalizer_targets, shown_equalizer_curves,
};
pub use hdmi_test::{
    HdmiTest, HdmiTestRefusal, HdmiTestResult, HdmiTestRun, NoHdmiTestResult, check_cable_test,
    check_hdmi_test,
};
pub use heos_link::HEOS_REPLY_DEADLINE;
pub use mac::MacAddress;
pub use pacing::{HDMI_PERIODIC, VOLUME_SEND_INTERVAL_SECONDS, VolumeThrottle};
pub use queue_edit::{move_for_drop, move_to_end, move_to_place, play_next, playing_queue_id};
pub use receiver_mark::{is_receiver_key, significant_identifier};
pub use refusal::{
    AudysseyRefusal, SettingRefusal, all_zone_stereo_runs, audyssey_refusal, device_detail_refusal,
    missing_offer, sound_detail_refusal, takes_channel_levels,
};
#[cfg(feature = "test-support")]
pub use simulator::{QueueReads, SimulatedMusic, SimulatedReceiver, SimulatorProfile, SsdpAnswer};
pub use station_name::station_name_and_genre;
pub use volume_guard::{MAXIMUM_QUIET_DECIBELS, QuietRefusal, check_step, check_volume};
