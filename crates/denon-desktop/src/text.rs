//! User-visible strings in German and English. Presentation data only: no egui types, so the
//! model stays testable without a window. Denon tokens (STEREO, MULTI CH IN) are never translated.

use denon_core::{SettingRefusal, Volume, Zone};
use serde::{Deserialize, Serialize};

use crate::appearance::VolumeScale;
use crate::model::hdmi::HdmiSettingKind;

/// Low ten bits of a Windows language identifier; the rest is the sublanguage.
#[cfg(windows)]
const PRIMARY_LANGUAGE_MASK: u16 = 0x3ff;
#[cfg(windows)]
const PRIMARY_LANGUAGE_GERMAN: u16 = 0x07;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Language {
    German,
    English,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::German, Language::English];
}

#[cfg(windows)]
const FIREWALL_HINT_GERMAN: &str =
    "Wenn Windows nach einer Firewall-Freigabe gefragt hat, erlaube sie und suche erneut.";
#[cfg(windows)]
const FIREWALL_HINT_ENGLISH: &str =
    "If Windows asked for firewall access, allow it and search again.";
/// A Linux firewall drops the answers without asking; a connection to a known address passes.
#[cfg(not(windows))]
const FIREWALL_HINT_GERMAN: &str = "Eine Firewall kann die Antworten der Receiver blockieren. Dann hilft es, die Adresse selbst einzugeben.";
#[cfg(not(windows))]
const FIREWALL_HINT_ENGLISH: &str =
    "A firewall can block the receivers' answers. Entering the address yourself helps then.";

#[cfg(windows)]
const THEME_SYSTEM_GERMAN: &str = "Wie Windows";
#[cfg(windows)]
const THEME_SYSTEM_ENGLISH: &str = "As Windows";
#[cfg(not(windows))]
const THEME_SYSTEM_GERMAN: &str = "Wie das System";
#[cfg(not(windows))]
const THEME_SYSTEM_ENGLISH: &str = "As the system";

/// One list defines the variants, their translations and `Text::ALL`, so none can drift apart.
macro_rules! texts {
    ($($variant:ident => ($german:expr, $english:expr)),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Text {
            $($variant),+
        }

        impl Text {
            pub const ALL: [Text; [$(Text::$variant),+].len()] = [$(Text::$variant),+];
        }

        fn german(text: Text) -> &'static str {
            match text {
                $(Text::$variant => $german),+
            }
        }

        fn english(text: Text) -> &'static str {
            match text {
                $(Text::$variant => $english),+
            }
        }
    };
}

texts! {
    MainZone => ("Hauptzone", "Main zone"),
    Zone2 => ("Zone 2", "Zone 2"),
    Power => ("Ein/Aus", "Power"),
    Volume => ("Lautstärke", "Volume"),
    Mute => ("Stumm", "Mute"),
    Muted => ("stumm geschaltet", "muted"),
    Source => ("Quelle", "Source"),
    SleepTimer => ("Einschlaf-Timer", "Sleep timer"),
    SleepOff => ("Aus", "Off"),
    QuickSelect => ("Schnellwahl", "Quick select"),
    AllowLoud => ("Laut erlauben", "Allow loud"),
    Settings => ("Einstellungen", "Settings"),
    ShowReceiverNames => ("Namen vom Receiver anzeigen", "Show names from the receiver"),
    ZoneIsOff => ("Zone ist aus", "Zone is off"),
    Reconnecting => ("Verbindung wird wiederhergestellt…", "Reconnecting…"),
    ReceiverDidNotConfirm => ("Receiver hat nicht bestätigt – Zone im Standby?", "Receiver did not confirm – zone in standby?"),
    ReceiverDidNotSwitch => ("Receiver hat die Umschaltung nicht bestätigt – angezeigten Wert prüfen und bei Bedarf erneut wählen", "The receiver did not confirm the switch – check the value shown and choose again if needed"),
    ReceiverDidNotTakeDirac => ("Receiver hat Dirac nicht übernommen – in ein paar Sekunden erneut versuchen; klappt es nie, Filter aus Dirac Live neu übertragen", "The receiver did not take Dirac – try again in a few seconds; if it never works, export the filters from Dirac Live again"),
    SynchronisationRunning => ("Synchronisierung läuft", "Synchronisation running"),
    DeviceMenu => ("Gerätemenü", "Device menu"),
    SwitchReceiverOff => ("Ganzen Receiver ausschalten", "Switch whole receiver off"),
    ConfirmSwitchReceiverOff => ("Ganzen Receiver wirklich ausschalten?", "Really switch the whole receiver off?"),
    Cancel => ("Abbrechen", "Cancel"),
    ConfirmSpeakerPreset => ("Anderes Lautsprecher-Preset laden? Das lädt dessen ganzes Lautsprecher-Setup, eventuell ohne Dirac-Filter.", "Load the other speaker preset? It loads that preset's whole speaker setup, possibly without the Dirac filter."),
    LoadPreset => ("Laden", "Load"),
    ConfirmAllZoneStereo => ("All Zone Stereo starten? Zone 2 schaltet sich ein und spielt die Quelle der Hauptzone.", "Start All Zone Stereo? Zone 2 switches on and plays the main zone's source."),
    StartAllZoneStereo => ("Starten", "Start"),
    ConfirmHdmiControl => ("HDMI-Steuerung einschalten? Der Fernseher kann sich dann ein- oder ausschalten oder die Quelle wechseln.", "Switch HDMI control on? The TV can then switch on or off or change its source."),
    SwitchOn => ("Einschalten", "Switch on"),
    FullBand => ("Full Band", "Full Band"),
    InputSignal => ("Eingangssignal", "Input signal"),
    ActiveSpeakers => ("Aktive Lautsprecher", "Active speakers"),
    SoundMode => ("Klangmodus", "Sound mode"),
    DiracSlot => ("Dirac-Speicher", "Dirac slot"),
    DiracOff => ("Dirac aus", "Dirac off"),
    ToneControl => ("Klangregelung", "Tone control"),
    Bass => ("Bass", "Bass"),
    Treble => ("Höhen", "Treble"),
    Subwoofer => ("Subwoofer", "Subwoofer"),
    NowPlaying => ("Aktuelle Wiedergabe", "Now playing"),
    SoundGroupStereo => ("Stereo und Direkt", "Stereo and direct"),
    SoundGroupDolby => ("Dolby", "Dolby"),
    SoundGroupDts => ("DTS", "DTS"),
    SoundGroupMultiChannelInput => ("Mehrkanal-Eingang", "Multi-channel input"),
    SoundGroupOther => ("Weitere Modi", "Other modes"),
    SoundCategoryMovie => ("Film", "Movie"),
    SoundCategoryMusic => ("Musik", "Music"),
    SoundCategoryGame => ("Spiel", "Game"),
    SoundCategoryPure => ("Pur", "Pure"),
    StatusOnline => ("Online", "Online"),
    StatusStandby => ("Standby", "Standby"),
    StatusConnecting => ("Verbindung wird aufgebaut…", "Connecting…"),
    StatusUnreachable => ("Nicht erreichbar", "Unreachable"),
    LanguageGerman => ("DE", "DE"),
    LanguageSetting => ("Sprache", "Language"),
    LanguageNameGerman => ("Deutsch", "Deutsch"),
    LanguageNameEnglish => ("English", "English"),
    LanguageEnglish => ("EN", "EN"),
    SwitchOff => ("Ausschalten", "Switch off"),
    Signal => ("Signal", "Signal"),
    InputFormat => ("Eingangsformat", "Input format"),
    SampleRate => ("Abtastrate", "Sample rate"),
    ChannelLayout => ("Kanalbelegung", "Channel layout"),
    InputResolution => ("Eingangsauflösung", "Input resolution"),
    OutputResolution => ("Ausgangsauflösung", "Output resolution"),
    SkippedEntries => ("Nicht zugeordnete Einträge", "Unassigned entries"),
    Sound => ("Klang", "Sound"),
    SubwooferMode => ("Subwoofer-Modus", "Subwoofer mode"),
    DynamicEq => ("Dynamic EQ", "Dynamic EQ"),
    DynamicVolume => ("Dynamic Volume", "Dynamic Volume"),
    MultEq => ("MultEQ", "MultEQ"),
    ReferenceLevel => ("Referenzpegel-Offset", "Reference level offset"),
    CinemaEq => ("Cinema EQ", "Cinema EQ"),
    ChannelLevels => ("Kanalpegel", "Channel levels"),
    On => ("Ein", "On"),
    Off => ("Aus", "Off"),
    DynamicVolumeLight => ("Leicht", "Light"),
    DynamicVolumeMedium => ("Mittel", "Medium"),
    DynamicVolumeHeavy => ("Stark", "Heavy"),
    MultEqAudyssey => ("Audyssey", "Audyssey"),
    MultEqBypassLeftRight => ("Bypass L/R", "Bypass L/R"),
    MultEqFlat => ("Flach", "Flat"),
    MultEqManual => ("Manuell", "Manual"),
    Minutes => ("min", "min"),
    Cover => ("Cover", "Cover"),
    NoCover => ("Kein Cover", "No cover"),
    Song => ("Titel", "Song"),
    Artist => ("Interpret", "Artist"),
    Album => ("Album", "Album"),
    Station => ("Sender", "Station"),
    Previous => ("Zurück", "Previous"),
    Play => ("Wiedergabe", "Play"),
    Pause => ("Pause", "Pause"),
    Stop => ("Stopp", "Stop"),
    Next => ("Weiter", "Next"),
    Repeat => ("Wiederholen", "Repeat"),
    RepeatOff => ("aus", "off"),
    RepeatAll => ("alle", "all"),
    RepeatOne => ("eins", "one"),
    Shuffle => ("Zufall", "Shuffle"),
    ShuffleOn => ("an", "on"),
    ShuffleOff => ("aus", "off"),
    Position => ("Position", "Position"),
    Queue => ("Warteschlange", "Queue"),
    QueueMore => ("weitere", "more"),
    NotForStation => ("Weiter und Zurück sind beim Sender nicht möglich", "Next and previous are not possible for a station"),
    NoticeAboveQuiet => ("Über 0 dB nur mit „Laut erlauben“", "Above 0 dB only with “Allow loud”"),
    NoticeUnknownVolume => ("Lautstärke noch unbekannt – lauter gesperrt", "Volume not known yet – louder blocked"),
    NoticeOutOfRange => ("Wert außerhalb des Bereichs des Receivers", "Value outside the receiver's range"),
    NoticeDeviceReported => ("Der Receiver hat einen Fehler gemeldet", "The receiver reported an error"),
    NoticeUnsupported => ("Vom Receiver nicht unterstützt", "Not supported by the receiver"),
    NoticeFailed => ("Anfrage fehlgeschlagen", "Request failed"),
    NoticeUnreachable => ("Receiver nicht erreichbar", "Receiver not reachable"),
    NoticeOtherReceiver => ("An dieser Adresse antwortet jetzt ein anderer Receiver. Der Verlauf wurde geleert.", "Another receiver now answers at this address. The history was cleared."),
    NoticeHeosSilent => ("HEOS antwortet nicht", "HEOS does not answer"),
    NoticePlaybackStopped => ("HEOS hat die Wiedergabe abgebrochen", "HEOS stopped the playback"),
    NoticeFavouriteMoved => ("Die Favoriten haben sich geändert – bitte neu wählen.", "The favourites changed – choose again."),
    SettingsUnreadable => ("Die gespeicherten Einstellungen konnten nicht gelesen werden.", "The saved settings could not be read."),
    SetUpAgain => ("Neu einrichten", "Set up again"),
    SetupBackupFailed => ("Die alten Einstellungen konnten nicht gesichert werden.", "The old settings could not be saved as a backup."),
    ProgramFolderUnknown => ("Der Ordner des Programms ist nicht bekannt.", "The program's folder is not known."),
    SearchForReceivers => ("Nach Receivern suchen", "Search for receivers"),
    SearchFromMenu => ("Nach Receivern suchen…", "Search for receivers…"),
    DiscoveryNow => ("jetzt", "now"),
    DiscoveryConfigured => ("bereits eingerichtet", "already configured"),
    Close => ("Schließen", "Close"),
    NoticeEditFailed => ("Die Konfiguration konnte nicht geändert werden.", "The configuration could not be changed."),
    NoticeConfigurationUnreadable => ("Die Konfiguration konnte nicht gelesen werden.", "The configuration could not be read."),
    NoticeConfigurationChanged => ("Die Konfiguration hat sich seit der Suche geändert – bitte erneut suchen.", "The configuration changed since the search – search again."),
    NoticeDialogConfigurationChanged => ("Die Konfiguration hat sich geändert, seit die App gestartet wurde – bitte die App neu starten.", "The configuration changed since the app was started – restart the app."),
    DiscoverySearching => ("Suche läuft…", "Searching…"),
    DiscoveryFound => ("Gefundene Receiver", "Found receivers"),
    DiscoveryNothingFound => ("Es wurde kein Receiver gefunden. Du kannst die Adresse selbst eingeben.", "No receiver was found. You can enter its address yourself."),
    DiscoveryAddress => ("Adresse des Receivers", "Receiver address"),
    DiscoveryCheckAddress => ("Adresse prüfen", "Check address"),
    DiscoveryChecking => ("Adresse wird geprüft…", "Checking the address…"),
    DiscoveryApply => ("Übernehmen", "Apply"),
    NoticeInvalidAddress => ("Das ist keine gültige IP-Adresse und kein gültiger Rechnername.", "This is neither a valid IP address nor a valid host name."),
    NoticeNotAReceiver => ("An dieser Adresse antwortet kein Denon-Receiver:", "No Denon receiver answers at this address:"),
    NoticeConfigurationAppeared => ("Inzwischen gibt es eine Konfiguration. Sie wurde nicht verändert. Starte das Programm neu, um sie zu verwenden.", "A configuration exists now. It was left unchanged. Restart the program to use it."),
    DeviceRename => ("Umbenennen…", "Rename…"),
    DeviceRemove => ("Entfernen", "Remove"),
    RenameNewName => ("Neuer Name", "New name"),
    RenameApply => ("Umbenennen", "Rename"),
    RemoveQuestion => ("Diesen Receiver aus der Liste entfernen?", "Remove this receiver from the list?"),
    RemoveLastHint => ("Das ist der letzte Receiver. Danach öffnet sich die Einrichtung.", "This is the last receiver. The setup opens afterwards."),
    NameEmpty => ("Der Name darf nicht leer sein.", "The name must not be empty."),
    NameReserved => ("„all“ ist für alle Geräte reserviert.", "“all” is reserved for all devices."),
    NameTaken => ("Dieser Name wird schon verwendet.", "This name is already used."),
    SetupTitle => ("Denon Control einrichten", "Set up Denon Control"),
    SetupSearching => ("Im Netzwerk wird nach Receivern gesucht…", "Searching for receivers in the network…"),
    SetupNothingFound => ("Es wurde kein Receiver gefunden", "No receivers found"),
    SetupSearchAgain => ("Erneut suchen", "Search again"),
    SetupFirewallHint => (FIREWALL_HINT_GERMAN, FIREWALL_HINT_ENGLISH),
    SetupEnterAddress => ("Adresse selbst eingeben", "Enter address yourself"),
    NoticeWriteFailed => ("Die Konfiguration konnte nicht geschrieben werden.", "The configuration could not be written."),
    DeviceInfo => ("Geräteinfo…", "Device info…"),
    Model => ("Modell", "Model"),
    MacAddress => ("MAC-Adresse", "MAC address"),
    SerialNumber => ("Seriennummer", "Serial number"),
    Firmware => ("Firmware", "Firmware"),
    MaximumVolume => ("Lautstärkegrenze", "Volume limit"),
    VolumeDisplay => ("Lautstärkeanzeige", "Volume display"),
    VolumeDisplayAbsolute => ("Absolut (0–98)", "Absolute (0–98)"),
    VolumeDisplayRelative => ("Relativ (dB)", "Relative (dB)"),
    Lfe => ("LFE", "LFE"),
    DynamicCompression => ("Dynamikkompression", "Dynamic compression"),
    Automatic => ("Auto", "Auto"),
    CompressionLow => ("Niedrig", "Low"),
    CompressionMiddle => ("Mittel", "Medium"),
    CompressionHigh => ("Hoch", "High"),
    SoundDetails => ("Klangdetails", "Sound details"),
    DialogueEnhancer => ("Dialog Enhancer", "Dialogue Enhancer"),
    AudioDelay => ("Audio-Verzögerung", "Audio delay"),
    BassSync => ("Bass Sync", "Bass Sync"),
    GraphicEq => ("Grafik-EQ", "Graphic EQ"),
    HeadphoneEq => ("Kopfhörer-EQ", "Headphone EQ"),
    Restorer => ("Restorer", "Restorer"),
    AudysseyLfc => ("Audyssey LFC", "Audyssey LFC"),
    ContainmentAmount => ("LFC-Stärke", "Containment amount"),
    CenterSpread => ("Center Spread", "Center Spread"),
    SpeakerVirtualizer => ("Speaker Virtualizer", "Speaker Virtualizer"),
    NeuralX => ("Neural:X", "Neural:X"),
    DialogControl => ("Dialogregelung", "Dialog control"),
    Imax => ("IMAX", "IMAX"),
    ImaxAudio => ("IMAX-Audio", "IMAX audio"),
    ImaxHighPass => ("IMAX-Hochpass", "IMAX high-pass"),
    ImaxLowPass => ("IMAX-Tiefpass", "IMAX low-pass"),
    ImaxSubwooferOutput => ("IMAX-Subwoofer-Ausgang", "IMAX subwoofer output"),
    EffectLevel => ("Effektpegel", "Effect level"),
    DelayTime => ("Verzögerungszeit", "Delay time"),
    AuroMaticPreset => ("Auro-Matic-Preset", "Auro-Matic preset"),
    AuroMaticStrength => ("Auro-Matic-Stärke", "Auro-Matic strength"),
    AuroMaticMode => ("Auro-Matic-Modus", "Auro-Matic mode"),
    Manual => ("Manuell", "Manual"),
    Small => ("Klein", "Small"),
    Large => ("Groß", "Large"),
    Speech => ("Sprache", "Speech"),
    Direct => ("Direkt", "Direct"),
    Expansion => ("Kanalerweiterung", "Channel expansion"),
    LfeAndMain => ("LFE + Main", "LFE + Main"),
    HdmiMonitor => ("HDMI-Ausgang", "HDMI output"),
    HdmiAudioOutput => ("HDMI-Audioausgang", "HDMI audio output"),
    VideoProcessing => ("Videoverarbeitung", "Video processing"),
    Upscaler => ("Upscaler", "Upscaler"),
    InputMode => ("Eingangsmodus", "Input mode"),
    BluetoothTransmitter => ("Bluetooth-Sender", "Bluetooth transmitter"),
    BluetoothOutput => ("Bluetooth-Ausgabe", "Bluetooth output"),
    BluetoothHeadphones => ("Bluetooth-Kopfhörer", "Bluetooth headphones"),
    SpeakerPreset => ("Lautsprecher-Preset", "Speaker preset"),
    SpeakerSelection => ("Lautsprecherauswahl", "Speaker selection"),
    FrontSpeakers => ("Frontlautsprecher", "Front speakers"),
    AirPlay => ("AirPlay", "AirPlay"),
    SpotifyConnect => ("Spotify Connect", "Spotify Connect"),
    SetupLock => ("Setup-Sperre", "Setup lock"),
    MenuLock => ("Menüsperre", "Menu lock"),
    FrontLeft => ("Front links", "Front left"),
    FrontRight => ("Front rechts", "Front right"),
    Zone2Channels => ("Kanäle", "Channels"),
    Stereo => ("Stereo", "Stereo"),
    Mono => ("Mono", "Mono"),
    HighPassFilter => ("Hochpassfilter", "High-pass filter"),
    HdmiAudio => ("HDMI-Audio", "HDMI audio"),
    Through => ("Durchleiten", "Through"),
    Pcm => ("PCM", "PCM"),
    TwoHours => ("2 h", "2 h"),
    FourHours => ("4 h", "4 h"),
    EightHours => ("8 h", "8 h"),
    SpeakerSetup => ("Lautsprecher-Setup…", "Speaker setup…"),
    SpeakerSetupReading => ("Das Lautsprecher-Setup wird gelesen…", "Reading the speaker setup…"),
    SpeakerSetupUnavailable => ("Das Lautsprecher-Setup konnte nicht gelesen werden.", "The speaker setup could not be read."),
    SpeakerSetupSwitching => ("Das Lautsprecher-Preset oder der Dirac-Speicher wird gewechselt. Änderungen sind erst danach möglich.", "The speaker preset or Dirac slot is being switched. Changes are possible once it is done."),
    SetupNotRead => ("nicht gelesen", "not read"),
    Inputs => ("Eingänge…", "Inputs…"),
    InputsReading => ("Eingänge werden gelesen…", "Reading the inputs…"),
    InputsReadAgain => ("Neu lesen", "Read again"),
    InputsUnavailable => ("Die Eingänge konnten nicht gelesen werden.", "The inputs could not be read."),
    InputsSource => ("Quelle", "Source"),
    InputsName => ("Name", "Name"),
    InputsHdmi => ("HDMI", "HDMI"),
    InputsSourceNotReported => ("Diese Quelle lässt sich bei diesem Receiver-Modell hier nicht ändern", "This source cannot be changed here on this receiver model"),
    InputsHdmiFront => ("HDMI vorn", "HDMI front"),
    InputsDigital => ("Digital", "Digital"),
    InputsAnalog => ("Analog", "Analogue"),
    InputsMode => ("Eingangsmodus", "Input mode"),
    InputsShow => ("Anzeigen", "Show"),
    InputsLevel => ("Pegel", "Level"),
    InputsAlsoOn => ("auch bei", "also on"),
    InputsNoConnector => ("Keiner", "None"),
    ConnectorCoaxial => ("Koaxial", "Coaxial"),
    ConnectorOptical => ("Optisch", "Optical"),
    InputsChange => ("Änderung", "change"),
    InputsChanges => ("Änderungen", "changes"),
    Apply => ("Übernehmen", "Apply"),
    InputsApplying => ("Wird übernommen…", "Applying…"),
    InputsNotTaken => ("Nicht übernommen", "Not taken"),
    InputsChangedOnReceiver => ("Am Receiver geändert", "Changed on the receiver"),
    InputsNotReset => ("Nicht zurückgesetzt", "Not reset"),
    InputsNoWayBack => ("Der alte Wert lässt sich in der App nicht wieder wählen", "The old value cannot be chosen again in the app"),
    InputsCannotBeChecked => ("Nicht prüfbar", "Cannot be checked"),
    InputsNameResetUnverifiable => ("Zurücksetzen nicht prüfbar", "Reset cannot be checked"),
    InputsNamesResetUnverified => ("Ob der Receiver die Namen zurückgesetzt hat, lässt sich ohne seine Weboberfläche nicht prüfen.", "Whether the receiver reset the names cannot be checked without its web interface."),
    InputsResetUnverified => ("Ob der Receiver die Anschlüsse zurückgesetzt hat, lässt sich nicht prüfen.", "Whether the receiver reset the connectors cannot be checked."),
    InputsNameEmpty => ("Name fehlt", "Name missing"),
    InputsNameTooLong => ("Höchstens 16 Zeichen", "16 characters at most"),
    InputsNameControl => ("Steuerzeichen sind nicht erlaubt", "No control characters"),
    InputsNoPage => ("Die Anschlüsse lassen sich nur ändern, solange die Weboberfläche des Receivers erreichbar ist.", "Connectors can be changed only while the receiver's web interface can be reached."),
    InputsAssignmentDefaults => ("Zuordnung zurücksetzen…", "Reset connectors…"),
    InputsNamesDefaults => ("Namen zurücksetzen…", "Reset names…"),
    InputsAssignmentDefaultsQuestion => ("Alle Anschlüsse auf die Werkseinstellung des Receivers zurücksetzen? Die App schickt dieselbe Anfrage wie die Weboberfläche des Receivers. Ob er sie ausführt, lässt sich danach nicht prüfen.", "Reset every connector to the receiver's factory setting? The app sends the same request as the receiver's web page. Whether the receiver carries it out cannot be checked afterwards."),
    InputsNamesDefaultsQuestion => ("Alle Quellnamen auf die Werkseinstellung des Receivers zurücksetzen? Die App schickt dieselbe Anfrage wie die Weboberfläche des Receivers, liest die Namen danach neu und markiert jeden, der geblieben ist.", "Reset every source name to the receiver's factory setting? The app sends the same request as the receiver's web page, then reads the names again and marks any that stayed."),
    InputsReset => ("Zurücksetzen", "Reset"),
    InputsDiscardQuestion => ("Die Änderungen verwerfen?", "Discard the changes?"),
    InputsDiscard => ("Verwerfen", "Discard"),
    InputsKeepEditing => ("Weiter bearbeiten", "Keep editing"),
    InputsStopQuestion => ("Ein Teil der Änderungen ist schon gesendet; der Receiver kann sie noch übernehmen. Den Rest nicht mehr senden und schließen?", "Some changes are already sent; the receiver may still take them. Stop sending the rest and close?"),
    InputsStop => ("Rest nicht senden", "Stop the rest"),
    InputsWait => ("Weiter warten", "Keep waiting"),
    SpeakerConfiguration => ("Konfiguration", "Configuration"),
    SpeakerFront => ("Front", "Front"),
    SpeakerCenter => ("Center", "Center"),
    SpeakerSurround => ("Surround", "Surround"),
    SpeakerSurroundBack => ("Surround Back", "Surround back"),
    SubwooferLayout => ("Subwoofer-Anordnung", "Subwoofer layout"),
    SubwooferDirectional => ("Gerichtet", "Directional"),
    LeftRight => ("Links/Rechts", "Left/right"),
    FrontBack => ("Vorne/Hinten", "Front/back"),
    SpeakerYes => ("Ja", "Yes"),
    SpeakerNo => ("Nein", "No"),
    TwoSpeakers => ("2 Lautsprecher", "2 speakers"),
    SpeakerStandard => ("Standard", "Standard"),
    SpeakerLevel => ("Pegel", "Level"),
    SpeakerDistance => ("Abstand", "Distance"),
    Crossovers => ("Trennfrequenzen", "Crossovers"),
    TactileTransducer => ("Körperschallwandler", "Tactile transducer"),
    LowPass => ("Tiefpass", "Low-pass"),
    DiracCalibrationWarning => ("Dirac ist aktiv: Änderungen passen nicht mehr zur Dirac-Einmessung.", "Dirac is active: changes no longer match the Dirac calibration."),
    SpeakerSetupEmpty => ("Der Receiver meldet kein Lautsprecher-Setup.", "The receiver reports no speaker setup."),
    DistanceWithoutUnit => ("Abstand ohne Einheit (Abstandsseite von Web Control nicht lesbar) – nur Anzeige", "Distance without unit (Web Control distances page not readable) – shown only"),
    DistanceFeetShownOnly => ("Abstand in Fuß – nur Anzeige: Die Umrechnung dieses Receivers ist nicht bestätigt, Werte ohne Einheit sind Rohwerte", "Distance in feet – shown only: this receiver's conversion is not confirmed, values without a unit are raw"),
    Amplifier => ("Verstärker", "Amplifier"),
    Television => ("Fernseher", "TV"),
    Game => ("Spiel", "Game"),
    Bypass => ("Bypass", "Bypass"),
    Hdmi => ("HDMI", "HDMI"),
    Digital => ("Digital", "Digital"),
    Analog => ("Analog", "Analogue"),
    Arc => ("ARC", "ARC"),
    Earc => ("eARC", "eARC"),
    NoInput => ("Kein Eingang", "No input"),
    HeadphonesPluggedIn => ("Kopfhörer eingesteckt", "Headphones plugged in"),
    BluetoothHeadphonesConnected => ("Bluetooth-Kopfhörer verbunden", "Bluetooth headphones connected"),
    HeadphonesConnected => ("Verbunden", "Connected"),
    HeadphonesSearched => ("Wird gesucht…", "Searching…"),
    HeadphonesDisconnected => ("Getrennt", "Disconnected"),
    WithSpeakers => ("Mit Lautsprechern", "With speakers"),
    BluetoothOnly => ("Nur Bluetooth", "Bluetooth only"),
    Floor => ("Boden", "Floor"),
    HeightAndFloor => ("Höhe + Boden", "Height + floor"),
    SpeakerA => ("A", "A"),
    SpeakerB => ("B", "B"),
    SpeakerAAndB => ("A + B", "A + B"),
    OutputFirst => ("1", "1"),
    OutputSecond => ("2", "2"),
    LoudnessManagement => ("Loudness Management", "Loudness management"),
    DiracFilter => ("Dirac-Filter", "Dirac filter"),
    FilterLoaded => ("geladen", "loaded"),
    FilterEmpty => ("leer", "empty"),
    MusicSource => ("Musikquelle", "Music source"),
    FollowMainZone => ("Wie Hauptzone", "Follow main zone"),
    Device => ("Gerät", "Device"),
    EcoMode => ("ECO-Modus", "ECO mode"),
    Dimmer => ("Display-Helligkeit", "Display brightness"),
    DimmerBright => ("Hell", "Bright"),
    DimmerDim => ("Gedimmt", "Dim"),
    DimmerDark => ("Dunkel", "Dark"),
    AutoStandby => ("Auto-Standby", "Auto standby"),
    SourceNotSelectable => ("Diese Quelle lässt sich aus der App nicht wählen", "This source cannot be selected from the app"),
    HiddenSources => ("Ausgeblendet", "Hidden"),
    DiracDetails => ("Dirac-Details…", "Dirac details…"),
    DiracDetailsReading => ("Die Dirac-Daten werden gelesen…", "Reading the Dirac data…"),
    DiracDetailsMissing => ("Der Receiver hat keine Filterdaten für Dirac. Übertrage die Filter aus Dirac Live neu.", "The receiver holds no Dirac filter data. Export the filters from Dirac Live again."),
    DiracDetailsUnavailable => ("Die Dirac-Daten konnten nicht gelesen werden.", "The Dirac data could not be read."),
    DiracFiltersAtRisk => ("Das Lautsprecher-Layout wurde geändert. Wird der Receiver jetzt stromlos, können die Dirac-Filter verloren gehen. Übertrage sie aus Dirac Live neu.", "The speaker layout was changed. If the receiver loses power now, the Dirac filters can be lost. Export them from Dirac Live again."),
    DiracChannel => ("Kanal", "Channel"),
    AudysseyNotCalibrated => ("Audyssey ist nicht eingemessen.", "Audyssey is not calibrated."),
    Customise => ("Anpassen", "Customise"),
    CustomiseDone => ("Fertig", "Done"),
    CustomiseMenu => ("Anpassen…", "Customise…"),
    Hide => ("Ausblenden", "Hide"),
    ShowAgain => ("Einblenden", "Show"),
    ShowInDashboard => ("Anzeigen", "Show"),
    CustomiseDefault => ("Standard", "Default"),
    CustomiseResetConfirm => ("Zurücksetzen", "Reset"),
    Playback => ("Wiedergabe", "Playback"),
    Audyssey => ("Audyssey", "Audyssey"),
    SignalLine => ("Signalzeile", "Signal line"),
    LibraryPart => ("Bibliothek", "Library"),
    ShowTab => ("Tab anzeigen", "Show tab"),
    ShowSection => ("Bereich anzeigen", "Show section"),
    TrackDetails => ("Titelangaben", "Track details"),
    NothingPlaying => ("Gerade läuft nichts.", "Nothing is playing."),
    PlaybackButtons => ("Wiedergabeknöpfe", "Playback buttons"),
    Zone2Line => ("Zone-2-Zeile", "Zone 2 line"),
    CustomiseDefaultQuestion => ("Alle Anpassungen für dieses Modell zurücksetzen?", "Reset all customisations for this model?"),
    CustomiseNeedsModel => ("Erst verfügbar, wenn der Receiver sein Modell gemeldet hat.", "Available once the receiver has reported its model."),
    Library => ("Bibliothek…", "Library…"),
    SaveFavourite => ("Als Favorit speichern", "Save as favourite"),
    LibraryFavourites => ("Favoriten", "Favourites"),
    LibraryHistory => ("Verlauf", "History"),
    LibraryStations => ("Sender", "Stations"),
    LibraryTracks => ("Titel", "Tracks"),
    LibraryPlaylists => ("Playlists", "Playlists"),
    LibraryRefresh => ("Aktualisieren", "Refresh"),
    LibraryReading => ("Die Liste wird gelesen…", "Reading the list…"),
    LibraryEmpty => ("Keine Einträge in deinem HEOS-Konto.", "No entries in your HEOS account."),
    LibraryFailed => ("Die Liste konnte nicht gelesen werden.", "The list could not be read."),
    SignInHeos => ("Melde dich in der HEOS-App an.", "Sign in in the HEOS app."),
    SwitchToNetAndPlay => ("Auf NET umschalten und abspielen?", "Switch to NET and play?"),
    SwitchAndPlay => ("Umschalten und abspielen", "Switch and play"),
    RemoveFavourite => ("Entfernen", "Remove"),
    RemoveFavouriteQuestion => ("Diesen Favoriten aus deinem HEOS-Konto entfernen?", "Remove this favourite from your HEOS account?"),
    RemoveFavouriteConfirm => ("Favorit entfernen", "Remove favourite"),
    TabListen => ("Hören", "Listen"),
    TabSound => ("Klang", "Sound"),
    TabSignal => ("Signal und Bild", "Signal and picture"),
    TabZone2 => ("Zone 2", "Zone 2"),
    TabDevice => ("Gerät", "Device"),
    TabHome => ("Start", "Home"),
    AddToHome => ("Zum Start holen", "Add to Home"),
    RemoveFromHome => ("Vom Start entfernen", "Remove from Home"),
    ListenSoundOnHome => ("Klang (Hören)", "Sound (Listen)"),
    MoveUp => ("Nach oben", "Move up"),
    MoveDown => ("Nach unten", "Move down"),
    MoveLeft => ("Nach links", "Move left"),
    MoveRight => ("Nach rechts", "Move right"),
    DragHandle => ("Ziehen zum Verschieben", "Drag to move"),
    Appearance => ("Aussehen", "Appearance"),
    SettingsGeneral => ("Allgemein", "General"),
    SettingsProgram => ("Programm", "Program"),
    SettingsReceiverValues => ("Werte vom Receiver", "Values from the receiver"),
    SettingsDisplay => ("Darstellung", "Display"),
    DashboardLayout => ("Aufbau", "Layout"),
    LayoutClassic => ("Klassisch", "Classic"),
    LayoutPlayerHeader => ("Mit Kopfzeile", "With header"),
    HeaderPartsNote => ("Was in der Kopfzeile steht, ist hier nicht aufgeführt.", "Parts shown in the header are not listed here."),
    HeaderHoldsEverything => ("Alles, was angezeigt werden soll, steht schon in der Kopfzeile.", "Everything chosen to be shown is already in the header."),
    Quieter => ("leiser", "quieter"),
    Louder => ("lauter", "louder"),
    SettingsCards => ("Karten", "Cards"),
    SettingsAbout => ("Über", "About"),
    ProgramVersion => ("Version", "Version"),
    ProgramLicence => ("Lizenz", "Licence"),
    ProjectPage => ("Projektseite", "Project page"),
    ResetAppearance => ("Aussehen und Farben zurücksetzen", "Reset appearance and colours"),
    Colours => ("Farben", "Colours"),
    Theme => ("Design", "Theme"),
    ThemeSystem => (THEME_SYSTEM_GERMAN, THEME_SYSTEM_ENGLISH),
    ThemeLight => ("Hell", "Light"),
    ThemeDark => ("Dunkel", "Dark"),
    Zoom => ("Zoom", "Zoom"),
    AccentColour => ("Akzentfarbe", "Accent colour"),
    AccentFromCover => ("Akzentfarbe vom Cover", "Accent colour from the cover"),
    AccentFromCoverNeedsHeader => ("Nur mit dem Aufbau „Mit Kopfzeile“.", "Only with the “With header” layout."),
    AccentBrightness => ("Helligkeit", "Brightness"),
    AccentWheel => ("Farbrad", "Colour wheel"),
    HexCode => ("Hex-Code", "Hex code"),
    ResetColour => ("Farbe zurücksetzen", "Reset this colour"),
    AccentAndStatus => ("Akzent und Status", "Accent and status"),
    BaseColours => ("Grundfarben", "Base colours"),
    ColourSuccess => ("Erfolg", "Success"),
    ColourWarning => ("Warnung", "Warning"),
    ColourDanger => ("Fehler", "Error"),
    ColourCanvas => ("Hintergrund", "Background"),
    ColourCard => ("Karte", "Card"),
    ColourCardBorder => ("Kartenrand", "Card border"),
    ColourField => ("Feld", "Field"),
    ColourFieldBorder => ("Feldrand", "Field border"),
    ColourHover => ("Hover", "Hover"),
    ColourPressed => ("Gedrückt", "Pressed"),
    ColourText => ("Text", "Text"),
    ColourTextDim => ("Text gedämpft", "Dimmed text"),
    ColourTextFaint => ("Text blass", "Faint text"),
    ToOtherColumn => ("In andere Spalte", "To the other column"),
    BackIntoCard => ("Zurück in die Karte", "Back into the card"),
    DropHere => ("Hierher ziehen", "Drag here"),
    RemoveFromTab => ("Vom Tab entfernen", "Remove from tab"),
    AddParts => ("Teile hinzufügen", "Add parts"),
    Add => ("Hinzufügen", "Add"),
    AddPartsHint => ("Suchen, z. B. Bass", "Search, e.g. Bass"),
    AddPartsNoMatch => ("Kein Teil passt zur Suche.", "No part matches the search."),
    WholeCard => ("ganze Karte", "whole card"),
    AddablePart => ("Teil", "part"),
    AddableParts => ("Teile", "parts"),
    Search => ("Suchen", "Search"),
    Present => ("vorhanden", "present"),
    NotAvailableNow => ("Erscheint, sobald der Receiver es anbietet.", "Appears once the receiver offers it."),
    AutoColumns => ("Zwei Spalten, wenn Platz ist", "Two columns when there is room"),
    ThirdColumn => ("Dritte Spalte in breiten Fenstern", "Third column in wide windows"),
    ThirdColumnWithHeader => ("Mit Kopfzeile gehört die dritte Spalte schon zum Schalter darüber.", "With the header, the switch above already includes the third column."),
    Labels => ("Beschriftung", "Labels"),
    LabelsSymbolsAndText => ("Symbole und Text", "Symbols and text"),
    LabelsText => ("Nur Text", "Text only"),
    VolumeScale => ("Lautstärke anzeigen", "Show the volume"),
    VolumeScaleDecibels => ("dB", "dB"),
    VolumeScaleAbsolute => ("0–98", "0–98"),
    ShowUnavailable => ("Nicht verfügbare Einstellungen ausgegraut zeigen", "Show unavailable settings greyed out"),
    BeingRead => ("Wird vom Receiver gelesen…", "Being read from the receiver…"),
    OpenAtStart => ("Beim Start öffnen", "Open at start"),
    LastUsedTab => ("Zuletzt benutzt", "Last used"),
    LibrarySources => ("Quellen", "Sources"),
    SourcesBack => ("Zurück", "Back"),
    SourcesLoadMore => ("Weitere laden", "Load more"),
    SourcesSearch => ("Suchen", "Search"),
    SourcesSearchIn => ("Suchen in", "Search in"),
    SourcesNoEntries => ("Keine Einträge.", "No entries."),
    SourcesNoHits => ("Keine Treffer.", "No hits."),
    ServiceNotSignedIn => ("Dieser Dienst ist in der HEOS-App nicht angemeldet.", "This service is not signed in in the HEOS app."),
    PlayNext => ("Als Nächstes", "Play next"),
    AddToQueue => ("Ans Ende der Warteschlange", "Add to queue"),
    ReplaceQueue => ("Warteschlange ersetzen", "Replace queue"),
    QueueTitle => ("Titel", "title"),
    QueueTitles => ("Titel", "titles"),
    QueueEmpty => ("Die Warteschlange ist leer.", "The queue is empty."),
    QueueUnread => ("Die Warteschlange konnte nicht gelesen werden.", "The queue could not be read."),
    QueueStale => ("Die Warteschlange ist eventuell veraltet – erst neu lesen.", "The queue may be out of date – read it again first."),
    QueuePageUnread => ("Weitere Titel konnten nicht gelesen werden.", "More titles could not be read."),
    QueueUnreadable => ("Die Warteschlange enthält Titel, aber keiner war lesbar.", "The queue has titles, but none could be read."),
    QueueChanged => ("Die Warteschlange hat sich geändert – bitte prüfen und erneut versuchen.", "The queue has changed – check it and try again."),
    QueueReadAgain => ("Neu lesen", "Read again"),
    QueueSave => ("Speichern…", "Save…"),
    QueueSaveName => ("Name der Playlist", "Playlist name"),
    QueueSaveConfirm => ("Speichern", "Save"),
    QueueClear => ("Leeren", "Clear"),
    QueueClearConfirm => ("Warteschlange leeren?", "Clear the queue?"),
    QueuePlay => ("Abspielen", "Play"),
    QueueMoveToEnd => ("Ans Ende", "Move to end"),
    QueueRemove => ("Entfernen", "Remove"),
    QueueEntryActions => ("Aktionen", "Actions"),
    UnknownTitle => ("Unbekannter Titel", "Unknown title"),
    HdmiCard => ("TV und HDMI", "TV and HDMI"),
    RemoteTitle => ("Fernbedienung", "Remote"),
    RemoteSetup => ("Setup", "Setup"),
    RemoteChannelLevel => ("Kanalpegel", "CH Level"),
    RemoteInfo => ("Info", "Info"),
    RemoteUp => ("Nach oben", "Up"),
    RemoteDown => ("Nach unten", "Down"),
    RemoteLeft => ("Nach links", "Left"),
    RemoteRight => ("Nach rechts", "Right"),
    RemoteEnter => ("OK", "Enter"),
    RemoteBack => ("Zurück", "Back"),
    RemoteOptions => ("Optionen", "Option"),
    RemoteVolumeDown => ("Leiser", "Volume down"),
    RemoteVolumeUp => ("Lauter", "Volume up"),
    RemoteKeys => ("Pfeiltasten, Enter, Rücktaste", "Arrow keys, Enter, Backspace"),
    RemoteKeyboardActive => ("Tastatur aktiv", "Keyboard active"),
    RemoteClickToUse => ("Zum Benutzen hier klicken", "Click here to use the keyboard"),
    RemoteNotConnected => ("Receiver nicht verbunden", "Receiver not connected"),
    RemoteReceiverOff => ("Receiver ist aus", "Receiver is off"),
    HdmiDiagnostics => ("HDMI-Diagnose", "HDMI diagnostics"),
    HdmiCheckConnection => ("Verbindung prüfen", "Check the connection"),
    HdmiDiagnosticsOpen => ("HDMI-Diagnose…", "HDMI diagnostics…"),
    HdmiPlayerSends => ("Zuspieler sendet", "Player sends"),
    HdmiReceiverOutputs => ("Receiver gibt aus", "Receiver outputs"),
    HdmiTelevisionTakes => ("TV kann", "TV supports"),
    HdmiNoPicture => ("kein Bild", "no picture"),
    HdmiHints => ("Hinweise", "Hints"),
    HdmiTests => ("Tests", "Tests"),
    HdmiInputs => ("Eingänge", "Inputs"),
    HdmiReport => ("Bericht kopieren", "Copy report"),
    HdmiVideoTest => ("Bildtest", "Picture test"),
    HdmiAudioTest => ("Tontest", "Sound test"),
    HdmiInputTest => ("Eingang testen", "Test input"),
    HdmiCableTest => ("Kabel testen", "Test cable"),
    HdmiCableTestOpen => ("Kabel testen…", "Test cable…"),
    HdmiCableExplained => ("Prüft ein Kabel zwischen HDMI 6 und MONITOR 1, auch ohne Bild", "Checks a cable between HDMI 6 and MONITOR 1, even without a picture"),
    HdmiCableRunning => ("Test läuft… Bitte den Receiver eingeschaltet lassen", "Test running… Please leave the receiver switched on"),
    HdmiCablePutBackFirst => ("Geht erst wieder, wenn der Hinweis oben erledigt ist", "Works again once the note above is settled"),
    HdmiCableNothingPassed => ("Keine Stufe bestanden. Steckt das Kabel richtig?", "No level passed. Is the cable plugged in properly?"),
    HdmiCableNotPassed => ("Nicht bestanden", "Failed"),
    HdmiCableNotKept => ("Nicht gestartet: Die alten HDMI-Einstellungen ließen sich nicht auf der Festplatte sichern", "Not started: the old HDMI settings could not be saved to disk"),
    HdmiCableTelevisionBack => ("Jetzt das TV-Kabel wieder in MONITOR 1 stecken.", "Now plug the TV cable back into MONITOR 1."),
    HdmiCableGuidePower => ("Der Receiver bleibt eingeschaltet und am Strom. Der TV hat kein Bild, bis sein Kabel wieder steckt.", "The receiver stays switched on and plugged in to the mains. The TV has no picture until its cable is back."),
    HdmiCableGuideUnplug => ("Am Receiver das TV-Kabel aus MONITOR 1 ziehen.", "At the receiver, unplug the TV cable from MONITOR 1."),
    HdmiCableGuidePlug => ("Das Kabel, das geprüft werden soll, von HDMI 6 (Eingang) zu MONITOR 1 stecken.", "Plug the cable to be tested from HDMI 6 (input) to MONITOR 1."),
    HdmiCableGuideStart => ("„Test starten“ drücken. Nach etwa einer halben Minute steht das Ergebnis hier in der App.", "Press “Start test”. The result appears here in the app after about half a minute."),
    HdmiCableGuideBack => ("Danach das TV-Kabel wieder in MONITOR 1 stecken.", "Then plug the TV cable back into MONITOR 1."),
    HdmiCableStart => ("Test starten", "Start test"),
    HdmiPutBack => ("Zurückstellen", "Put back"),
    HdmiPuttingBack => ("Wird zurückgestellt…", "Putting it back…"),
    HdmiRestoreFailed => ("Das Zurückstellen hat nicht geklappt. Bitte noch einmal versuchen.", "Putting it back did not work. Please try again."),
    HdmiSettingLeft => ("Nach einem Kabeltest ist noch eine Einstellung zurückzustellen.", "After a cable test, a setting still has to be put back."),
    HdmiLeftUnreadable => ("Nach einem Kabeltest lassen sich die gespeicherten alten HDMI-Einstellungen nicht lesen, die App kann sie nicht zurückstellen.", "After a cable test, the saved old HDMI settings cannot be read, so the app cannot put them back."),
    HdmiLeftNotice => ("Kabeltest: Eine HDMI-Einstellung ist noch zurückzustellen.", "Cable test: an HDMI setting still has to be put back."),
    HdmiUnreadableNotice => ("Kabeltest: Die gespeicherten alten HDMI-Einstellungen lassen sich nicht lesen.", "Cable test: the saved old HDMI settings cannot be read."),
    HdmiGoToDiagnostics => ("Zur HDMI-Diagnose", "Go to HDMI diagnostics"),
    HdmiKeep => ("So lassen", "Keep as they are"),
    HdmiComparing => ("Die jetzigen Werte werden gelesen…", "Reading the present values…"),
    HdmiCouldNotForget => ("Der gespeicherte Eintrag ließ sich nicht löschen. Bitte noch einmal versuchen.", "The saved entry could not be deleted. Please try again."),
    HdmiKeepQuestion => ("Die HDMI-Einstellungen so lassen, wie sie jetzt sind?", "Keep the HDMI settings as they are now?"),
    HdmiKeepNotRead => ("Was jetzt anders ist, ließ sich nicht lesen.", "What differs now could not be read."),
    HdmiKeepNoDifference => ("Was der Test geändert hatte, ist wieder wie vorher.", "What the test had changed is as before again."),
    HdmiKeepConsequence => ("An den Receiver wird nichts gesendet. Die alten Werte werden vergessen, und der nächste Test nimmt die jetzigen als die alten.", "Nothing is sent to the receiver. The old values are forgotten, and the next test takes the present ones as the old ones."),
    HdmiHdcpLimit => ("HDCP-Einschränkung", "HDCP limit"),
    HdmiRestoreNotRead => ("Der Receiver hat beim Zurückstellen nicht geantwortet. Bitte noch einmal versuchen.", "The receiver did not answer while putting it back. Please try again."),
    HdmiReportCopied => ("Kopiert", "Copied"),
    HdmiTestNeverRun => ("Noch nicht geprüft", "Not tested yet"),
    HdmiTestRunning => ("Test läuft…", "Test running…"),
    HdmiTestPassed => ("Bestanden", "Passed"),
    HdmiTestNoDevice => ("Der Receiver findet an diesem Eingang kein Gerät", "The receiver finds no device at this input"),
    HdmiTestTimedOut => ("Kein Ergebnis: Der Test wurde nicht fertig", "No result: the test did not finish"),
    HdmiTestNotRead => ("Kein Ergebnis: Der Receiver hat nicht wie erwartet geantwortet", "No result: the receiver did not answer as expected"),
    HdmiTestSourceChanged => ("Kein Ergebnis: Quelle gewechselt oder Hauptzone ausgeschaltet", "No result: the source changed or the main zone went off"),
    HdmiTestDisconnected => ("Kein Ergebnis: Verbindung zum Receiver verloren", "No result: the connection to the receiver was lost"),
    HdmiTestEndedElsewhere => ("Kein Ergebnis: Ein anderes Gerät hat den Test beendet", "No result: another device ended the test"),
    HdmiTestNotStarted => ("Der Test ließ sich nicht starten", "The test could not be started"),
    HdmiTestNotEnded => ("Der Receiver hat das Ende des Tests nicht bestätigt", "The receiver did not confirm the end of the test"),
    HdmiTestNeedsPicture => ("Tests gehen erst, wenn ein HDMI-Bild ankommt", "Tests need an HDMI picture coming in"),
    HdmiTestNoSource => ("Für diese Quelle gibt es keine HDMI-Tests", "There are no HDMI tests for this source"),
    HdmiTestOtherModel => ("Für dieses Modell werden die HDMI-Tests nicht angeboten", "The HDMI tests are not offered for this model"),
    HdmiTestAlreadyRunning => ("Am Receiver läuft schon ein Test", "A test is already running on the receiver"),
    HdmiTestOtherSockets => ("Dieser Receiver prüft Kabel an anderen Buchsen als HDMI 6 und MONITOR 1. Das kann die App nicht.", "This receiver tests cables at other sockets than HDMI 6 and MONITOR 1. The app cannot do that."),
    HdmiTestSettingsNotRead => ("Nicht gestartet: Die HDMI-Einstellungen ließen sich nicht alle lesen und wären nicht sicher zurückzustellen", "Not started: not every HDMI setting could be read, so they could not be put back safely"),
    HdmiMaximumResolution => ("Max. Auflösung", "Max. resolution"),
    HdmiMaximumUnlimited => ("unbegrenzt", "no limit"),
    HdmiLimit => ("Einschränkung", "Limits"),
    HdmiNoLimit => ("keine", "none"),
    HdmiLastInputTest => ("Eingangstest", "Input test"),
    HdmiInputNotTested => ("kein bestandener Test", "no passed test"),
    HdmiInputFailed => ("nicht bestanden", "failed"),
    HdmiCustomFormat => ("Das 4K/8K-Format ist eine eigene Einstellung", "The 4K/8K format is a custom setting"),
    HdmiOnlyTwoChannels => ("Nur PCM 2.0", "PCM 2.0 only"),
    HdmiFaultNoCable => ("Am Eingang wird kein Kabel oder kein Gerät erkannt", "No cable or no device is found at the input"),
    HdmiFaultNoSignal => ("Vom Zuspieler kommt kein HDMI-Signal an", "No HDMI signal arrives from the player"),
    HdmiFaultNoPictureData => ("Im Signal des Zuspielers ist kein Bild zu erkennen", "No picture can be found in the player's signal"),
    HdmiFaultNoPictureDetails => ("Der Zuspieler sagt nicht, welches Bild er sendet", "The player does not say which picture it sends"),
    HdmiFaultTiming => ("Das Bild des Zuspielers hat einen falschen Takt", "The player's picture has the wrong timing"),
    HdmiFaultPlayerProtection => ("Der Kopierschutz (HDCP) zwischen Zuspieler und Receiver klappt nicht", "Copy protection (HDCP) between player and receiver fails"),
    HdmiFaultProtectionTooOld => ("Das Bild braucht HDCP 2.2 oder neuer, der TV hat nur HDCP 1.4", "The picture needs HDCP 2.2 or newer, the TV has only HDCP 1.4"),
    HdmiFaultResolution => ("Der TV nimmt die Auflösung des Zuspielers nicht an", "The TV does not take the player's resolution"),
    HdmiFaultPlayerMuted => ("Der Zuspieler hält Bild und Ton dauernd stumm", "The player keeps picture and sound muted"),
    HdmiFaultPoorSignal => ("Das Signal des Zuspielers ist schlecht. Hilft ein anderes Kabel?", "The player's signal is poor. Does another cable help?"),
    HdmiFaultPlayerFastLink => ("Die schnelle Verbindung (HDMI 2.1) zum Zuspieler klappt nicht, nur die ältere", "The fast link (HDMI 2.1) to the player fails, only the older one works"),
    HdmiFaultTelevisionSilent => ("Keine Antwort. Ist er an und verbunden?", "No response. Is it on and connected?"),
    HdmiFaultTelevision4k60 => ("Die Ausgabe in 4K60 ist falsch eingestellt", "The 4K60 output is not set up correctly"),
    HdmiFaultTelevisionDetection => ("Die Erkennung ist dauerhaft gestört", "It is never detected correctly"),
    HdmiFaultTelevisionReception => ("Er empfängt dauerhaft kein Signal", "It never receives the signal"),
    HdmiFaultTelevisionDetails => ("Er sagt nicht, was er kann", "It does not say what it supports"),
    HdmiFaultTelevisionProtection => ("Der Kopierschutz (HDCP) mit dem Receiver klappt nicht", "Copy protection (HDCP) with the receiver fails"),
    HdmiFaultTelevisionFastLink => ("Die schnelle Verbindung (HDMI 2.1) klappt nicht, nur die ältere", "The fast link (HDMI 2.1) fails, only the older one works"),
    HdmiFaultNoSound => ("Vom Zuspieler kommt kein Ton an", "No sound arrives from the player"),
    HdmiFaultSoundDetails => ("Die Angaben zum Ton am Eingang sind falsch", "The details about the sound at the input are wrong"),
    HdmiFaultSoundMismatch => ("Der Ton passt nicht zu den Angaben, die mitkommen", "The sound does not match the details sent with it"),
    HdmiFaultReceiverMuted => ("Der Receiver bleibt trotz Ton am Eingang stumm. Bitte den Kundendienst fragen.", "The receiver stays muted although sound arrives. Please ask customer service."),
    NoTelevision => ("Kein Fernseher angeschlossen", "No TV connected"),
    TelevisionHdr => ("HDR", "HDR"),
    TelevisionFeatures => ("Merkmale", "Features"),
    TelevisionDataRate => ("Max. Datenrate", "Max. data rate"),
    SignalHdr => ("HDR", "HDR"),
    ColourSpace => ("Farbraum", "Colour space"),
    ColourDepth => ("Farbtiefe", "Colour depth"),
    Colorimetry => ("Farbmetrik", "Colorimetry"),
    SignalDataRate => ("Datenrate", "Data rate"),
    Bits8 => ("8 Bit", "8 bits"),
    Bits12 => ("12 Bit", "12 bits"),
    HdcpLabel => ("HDCP", "HDCP"),
    SignalFormatLabel => ("4K/8K-Format", "4K/8K format"),
    HdcpAuto => ("Auto", "Auto"),
    SignalFormatStandard => ("Standard", "Standard"),
    SignalFormatEnhanced => ("Erweitert", "Enhanced"),
    SignalFormatCustom => ("eigene Einstellung", "custom"),
    ChangeHdmiSetting => ("Ändern", "Change"),
    HistoryReasonNotKept => ("Der vorherige Stand wird nicht gemerkt", "The previous state is not kept"),
    HistoryReasonPlayback => ("Wiedergabe lässt sich nicht zurücknehmen", "Playback cannot be taken back"),
    HistoryReasonFavourite => ("Favoriten lassen sich hier nicht zurücknehmen", "Favourites cannot be taken back here"),
    HistoryReasonQueue => ("Eine Änderung der Warteschlange lässt sich nicht zurücknehmen", "A queue change cannot be taken back"),
    HistoryReasonNothingChanged => ("Am Receiver hat sich nichts geändert", "Nothing changed on the receiver"),
    HistoryReasonReadOnlyValue => ("Der vorherige Wert wird nur gelesen und lässt sich nicht setzen", "The previous value is only read and cannot be set"),
    HistoryReasonUnknown => ("Der vorherige Wert ist unbekannt", "The previous value is unknown"),
    HistoryReasonSleepRunning => ("Ein laufender Einschlaf-Timer lässt sich nicht zurücknehmen", "A running sleep timer cannot be taken back"),
    HistoryReasonUndone => ("Rückgängig gemacht", "Undone"),
    HistoryReasonOtherSource => ("Inzwischen ist eine andere Quelle gewählt; der Receiver merkt sich diesen Wert je Quelle", "Another source is selected now; the receiver keeps this value per source"),
    HistoryReasonZone2Off => ("Zone 2 ist nicht an; eine Quelle würde sie einschalten", "Zone 2 is not on; a source would switch it on"),
    ReasonHdmiControlOff => ("Geht nur bei eingeschalteter HDMI-Steuerung", "Works only while HDMI control is on"),
    ReasonDiracOn => ("Nimmt der Receiver bei eingeschaltetem Dirac nicht an", "The receiver does not take this while Dirac is on"),
    ReasonEqualizerDirac => ("Geht nur bei ausgeschaltetem Dirac", "Works only while Dirac is off"),
    ReasonEqualizerMultEq => ("Geht nur bei ausgeschaltetem MultEQ", "Works only while MultEQ is off"),
    ReasonNotOfferedNow => ("Bietet der Receiver gerade nicht an", "The receiver does not offer this now"),
    ReasonHeadphonesSearched => ("Der Receiver sucht den Kopfhörer: ihn einschalten oder den Bluetooth-Sender ausschalten", "The receiver looks for the headphones: switch them on, or the Bluetooth transmitter off"),
    ReasonBluetoothTransmitterOff => ("Geht nur bei eingeschaltetem Bluetooth-Sender", "Works only while the Bluetooth transmitter is on"),
    ReasonNeedsHeadphones => ("Bietet der Receiver nur mit eingestecktem Kopfhörer an", "The receiver offers this only with headphones plugged in"),
    ReasonVideoSelectNotOffered => ("Bietet der Receiver bei der laufenden Quelle nicht an", "The receiver does not offer this with the current source"),
    ReasonMainZoneOff => ("Geht nur bei eingeschalteter Hauptzone", "Works only while the main zone is on"),
    ReasonZone2VolumeFixed => ("Geht nur bei variabler Lautstärke von Zone 2", "Works only while zone 2's volume is variable"),
    ReasonAllZoneStereoRuns => ("Nicht wählbar, solange All Zone Stereo läuft", "Not available while All Zone Stereo runs"),
    HistoryReasonOtherSpeakerSetup => ("Inzwischen ist ein anderes Lautsprecher-Preset, ein anderer Dirac-Speicher oder eine andere Abstandseinheit aktiv", "Another speaker preset, Dirac slot or distance unit is active now"),
    HistoryUndoPrefix => ("Rückgängig: ", "Undo: "),
    HistorySystemPower => ("Receiver Ein/Aus", "Receiver power"),
    HistoryValueUnknown => ("–", "–"),
    HistoryNamesResetRequested => ("Zurücksetzen der Quellnamen angefordert", "Source name reset requested"),
    HistoryConnectorsResetRequested => ("Zurücksetzen der Anschlüsse angefordert", "Connector reset requested"),
    HistoryNotConnected => ("Nicht verbunden", "Not connected"),
    HistoryNow => ("jetzt", "now"),
    HistoryAfterChange => ("nach der Änderung", "after the change"),
    HistoryValueNotKnown => ("unbekannt", "unknown"),
    HistoryStaysAsItIs => ("bleibt, wie es ist", "stays as it is"),
    History => ("Verlauf", "History"),
    HistoryTitle => ("Verlauf dieser Sitzung", "History of this session"),
    HistoryEmpty => ("Noch keine Änderungen in dieser Sitzung.", "No changes in this session yet."),
    Undo => ("Rückgängig", "Undo"),
    HistoryChangedSince => ("Seit dieser Änderung wurde am Receiver etwas geändert:", "Something was changed on the receiver since:"),
    HistoryUndoAnyway => ("Trotzdem rückgängig machen", "Undo anyway"),
    HistoryUndoReading => ("Liest…", "Reading…"),
    HistoryUndoWaiting => ("Wartet auf den Receiver…", "Waiting for the receiver…"),
    OverviewDiracSlot => ("Speicher", "Slot"),
    OverviewTitle => ("Alle Einstellungen", "All settings"),
    OverviewOpen => ("Alle Einstellungen…", "All settings…"),
    OverviewSearch => ("Name oder Wert suchen", "Search name or value"),
    OverviewMatch => ("Treffer", "match"),
    OverviewMatches => ("Treffer", "matches"),
    OverviewNothingFound => ("Kein Treffer in diesem Bereich.", "No match in this area."),
    OverviewReading => ("Liest vom Receiver…", "Reading from the receiver…"),
    OverviewReadingSpeakers => ("Liest vom Receiver… Das kann bis zu 20 Sekunden dauern.", "Reading from the receiver… This can take up to 20 seconds."),
    OverviewReadAll => ("Alles neu lesen", "Read all again"),
    OverviewReadSection => ("Bereich neu lesen", "Read this area again"),
    OverviewMarkReading => ("wird gelesen", "reading"),
    OverviewMarkFailed => ("nicht gelesen", "not read"),
    OverviewFailed => ("Dieser Bereich konnte nicht gelesen werden.", "This area could not be read."),
    OverviewPartlyFailed => ("Ein Teil dieses Bereichs konnte nicht gelesen werden.", "Part of this area could not be read."),
    OverviewEarlierValues => ("Dieser Bereich konnte nicht ganz neu gelesen werden. Einige Werte können von vorher sein.", "This area could not be fully read again. Some values may be from before."),
    OverviewNotRead => ("Noch nicht gelesen.", "Not read yet."),
    OverviewEmpty => ("Der Receiver nennt hier keine Einstellungen.", "The receiver lists no settings here."),
    OverviewUnreachable => ("Web Control, die Weboberfläche des Receivers, ist nicht erreichbar.", "Web Control, the receiver's web page, cannot be reached."),
    OverviewDisconnected => ("Keine Verbindung zum Receiver. Schon gelesene Werte bleiben stehen.", "Not connected to the receiver. Values read before stay shown."),
    OverviewPerSource => ("Je Quelle", "Per source"),
    OverviewSideBySide => ("Nebeneinander", "Side by side"),
    OverviewOther => ("Weitere Einstellungen", "Other settings"),
    OverviewAudio => ("Audio", "Audio"),
    OverviewVideo => ("Video", "Video"),
    OverviewInputs => ("Eingänge", "Inputs"),
    OverviewSpeakers => ("Lautsprecher", "Speakers"),
    OverviewNetwork => ("Netzwerk", "Network"),
    OverviewGeneral => ("Allgemein", "General"),
    OverviewControlInterface => ("CI-Menü", "CI menu"),
    HistorySetupWindowOpen => ("Erst das Fenster Eingänge oder Lautsprecher-Setup schließen", "Close the Inputs or speaker setup window first"),
    AllZoneStereo => ("All Zone Stereo", "All Zone Stereo"),
    Zone2VolumeLevel => ("Lautstärke fest oder variabel", "Volume fixed or variable"),
    VolumeVariable => ("Variabel", "Variable"),
    VolumeLimitSetting => ("Lautstärke-Grenze (Einstellung)", "Volume limit (setting)"),
    PowerOnVolume => ("Einschaltlautstärke", "Power-on volume"),
    LastUsed => ("Zuletzt verwendet", "Last used"),
    MuteLevel => ("Muting-Pegel", "Mute level"),
    FullMute => ("Ganz stumm", "Full mute"),
    MuteLevelMinus40 => ("-40 dB", "-40 dB"),
    MuteLevelMinus20 => ("-20 dB", "-20 dB"),
    AutoLipSync => ("Auto Lip Sync", "Auto Lip Sync"),
    EqualizerSpeakers => ("Grafik-EQ: Lautsprecher", "Graphic EQ speakers"),
    EqualizerCurves => ("Grafik-EQ-Kurven", "Graphic EQ curves"),
    EqualizerAdjust => ("EQ einstellen…", "Adjust EQ…"),
    EqualizerAppliesTo => ("Gilt für", "Applies to"),
    EqualizerGroup => ("Gruppe", "Group"),
    EqualizerSpeaker => ("Lautsprecher", "Speaker"),
    AllSpeakers => ("Alle Lautsprecher", "All speakers"),
    EachSpeaker => ("Einzeln", "Each speaker"),
    EqualizerScale => ("Hz, -20 bis +6 dB. Änderungen wirken sofort.", "Hz, -20 to +6 dB. Changes take effect at once."),
    EqualizerReset => ("Alles auf 0", "Set all to 0"),
    EqualizerReading => ("Die Kurven werden gelesen…", "Reading the curves…"),
    EqualizerNotRead => ("Die Kurve konnte nicht gelesen werden.", "The curve could not be read."),
    EqualizerIsOff => ("Der EQ ist aus. Die Kurve lässt sich trotzdem ändern.", "The EQ is off. Its curve can still be changed."),
    EqualizerAllDiffer => ("Die Lautsprecher haben verschiedene Kurven. Eine Änderung hier gilt für alle.", "The speakers have different curves. A change here applies to all of them."),
    EqualizerPairDiffers => ("Die beiden Lautsprecher haben verschiedene Kurven. Eine Änderung hier gilt für beide.", "The two speakers have different curves. A change here applies to both."),
    EqualizerCurvesDiffer => ("verschiedene Kurven", "different curves"),
    EqualizerCurveChanged => ("Kurve geändert", "Curve changed"),
    VideoSelect => ("Video-Quelle", "Video select"),
    HdmiControl => ("HDMI-Steuerung", "HDMI control"),
    TvAudioSwitching => ("TV-Ton-Umschaltung", "TV audio switching"),
    HdmiPowerOffControl => ("Ausschaltkontrolle", "Power-off control"),
    PowerOffControlAll => ("Alle", "All"),
    HdmiPassThrough => ("HDMI Pass Through", "HDMI pass-through"),
    HdmiPassThroughSource => ("Pass-Through-Quelle", "Pass-through source"),
    HdmiPowerSaving => ("Stromsparfunktion", "Power saving"),
    RemoteSourceSelect => ("Quellenwahl per Fernbedienung", "Remote source select"),
    PowerOnAndSource => ("Ein + Quellenwahl", "Power on + source"),
    OnScreenDisplay => ("Bildschirmanzeige", "On-screen display"),
    OnScreenVolume => ("Lautstärke im Bild", "Volume on screen"),
    OnScreenTop => ("Oben", "Top"),
    OnScreenBottom => ("Unten", "Bottom"),
    OnScreenInformation => ("Informationen im Bild", "Information on screen"),
    TelevisionFormat => ("TV-Format", "TV format"),
    ScreenSaver => ("Bildschirmschoner", "Screen saver"),
    NowPlayingDisplay => ("Wiedergabe im Bild", "Now playing on screen"),
    AlwaysOn => ("Immer ein", "Always on"),
    ThirtySeconds => ("30 s", "30 s"),
    WideScreenDisplay => ("21:9-Modus", "21:9 mode"),
    TriggerOutput => ("Trigger-Ausgang 1", "Trigger out 1"),
    TriggerAssignments => ("Trigger 1 schaltet bei", "Trigger 1 switches with"),
    ArcHint => (
        "Ohne ARC kann der Ton des Fernsehers am Receiver fehlen.",
        "Without ARC the TV's sound may not reach the receiver."
    ),
    TriggerHint => (
        "Schaltet Geräte am Trigger-Ausgang, etwa eine Endstufe.",
        "Switches devices on the trigger output, such as a power amplifier."
    ),
    MenuLanguage => ("Menüsprache", "Menu language"),
    MenuLanguageGerman => ("Deutsch", "German"),
    MenuLanguageEnglish => ("Englisch", "English"),
    TimeZone => ("Zeitzone", "Time zone"),
    NetworkControl => ("Netzwerksteuerung im Standby", "Network control in standby"),
    SubwooferAndLfe => ("Subwoofer und LFE", "Subwoofer and LFE"),
    LfeLowPass => ("LFE-Tiefpass", "LFE low-pass"),
    SubwooferOutput => ("Subwoofer-Ausgang", "Subwoofer output"),
    LfeDistribution => ("LFE-Verteilung", "LFE distribution"),
    BassExtraction => ("Bassextraktion (Tiefpass)", "Bass extraction (low-pass)"),
    SpeakerOutputs => ("Lautsprecher-Ausgänge", "Speaker outputs"),
    PreOutOnly => ("Nur Pre-Out", "Pre-out only"),
    SpeakerAndPreOut => ("Lautsprecher + Pre-Out", "Speaker + pre-out"),
    AmplifierAssignment => ("Endstufen-Zuweisung", "Amp assignment"),
    Preamplifier => ("Vorverstärker", "Preamplifier"),
    AmplifierNormal => ("Normal", "Normal"),
    DolbySpeakerDistance => ("Dolby-Lautsprecher: Abstand zur Decke", "Dolby speakers: distance to the ceiling"),
    SpeakerFrontHeight => ("Front Height", "Front height"),
    SpeakerTopFront => ("Top Front", "Top front"),
    SpeakerTopMiddle => ("Top Middle", "Top middle"),
    SpeakerFrontDolby => ("Front Dolby", "Front Dolby"),
    SpeakerSurroundDolby => ("Surround Dolby", "Surround Dolby"),
    SpeakerTopRear => ("Top Rear", "Top rear"),
    SpeakerRearHeight => ("Rear Height", "Rear height"),
    SpeakerBackDolby => ("Back Dolby", "Back Dolby"),
    SpeakerSurroundHeight => ("Surround Height", "Surround height"),
    SpeakerTopSurround => ("Top Surround", "Top surround"),
    SpeakerCenterHeight => ("Center Height", "Center height"),
    SpeakerHeightsFront => ("Höhe vorne", "Front heights"),
    SpeakerHeightsMiddle => ("Höhe Mitte", "Middle heights"),
    SpeakerHeightsRear => ("Höhe hinten", "Rear heights"),
    SpeakerTopAndCenterHeight => ("Top Surround / Center Height", "Top surround / center height"),
    InputsAnalogVideo => ("Analog-Video", "Analogue video"),
    ConnectorVideo => ("Video", "Video"),
    ConnectorComponent => ("Komponente", "Component"),
    NoEffectHdmiControlOff => ("Gespeichert, wirkt nicht, solange die HDMI-Steuerung aus ist", "Stored, has no effect while HDMI control is off"),
    NoEffectHdmiControlAndPassThroughOff => ("Gespeichert, wirkt nicht, solange HDMI-Steuerung und HDMI Pass Through aus sind", "Stored, has no effect while HDMI control and HDMI pass-through are off"),
    NoEffectSubwooferOutputLfe => ("Gespeichert, wirkt nicht, solange der Subwoofer-Ausgang auf LFE steht", "Stored, has no effect while the subwoofer output is set to LFE"),
}

impl From<SettingRefusal> for Text {
    fn from(refusal: SettingRefusal) -> Self {
        match refusal {
            SettingRefusal::MainZoneOff => Self::ReasonMainZoneOff,
            SettingRefusal::DiracOn => Self::ReasonEqualizerDirac,
            SettingRefusal::MultEqOn => Self::ReasonEqualizerMultEq,
            SettingRefusal::HeadphonesMissing => Self::ReasonNeedsHeadphones,
            SettingRefusal::NotOffered => Self::ReasonNotOfferedNow,
            SettingRefusal::BluetoothTransmitterOff => Self::ReasonBluetoothTransmitterOff,
            SettingRefusal::HeadphonesSearched => Self::ReasonHeadphonesSearched,
        }
    }
}

pub fn tr(language: Language, text: Text) -> &'static str {
    match language {
        Language::German => german(text),
        Language::English => english(text),
    }
}

/// How many entries of a list of switches are on.
pub fn on_count(language: Language, on: usize, all: usize) -> String {
    match language {
        Language::German => format!("{on} von {all} an"),
        Language::English => format!("{on} of {all} on"),
    }
}

/// The title of the list of parts that can be added to the tab named `tab`.
pub fn add_to_title(language: Language, tab: &str) -> String {
    match language {
        Language::German => format!("Zu „{tab}“ hinzufügen"),
        Language::English => format!("Add to “{tab}”"),
    }
}

/// A volume of `zone` as the user chose to read it: decibels, or the receiver's 0–98 scale
/// without unit. On that scale the receiver shows a zone that steps in whole decibels without a
/// decimal ("40") and the main zone with one ("55.0").
pub fn volume(language: Language, volume: Volume, scale: VolumeScale, zone: Zone) -> String {
    match scale {
        VolumeScale::Decibels => decibels(language, volume.decibels()),
        VolumeScale::Absolute if zone.volume_step_decibels().fract() == 0.0 => {
            format!("{:.0}", volume.absolute())
        }
        VolumeScale::Absolute => one_decimal(language, volume.absolute()),
    }
}

/// One decimal place with the language's separator.
fn one_decimal(language: Language, value: f32) -> String {
    let formatted = format!("{value:.1}");
    match language {
        Language::German => formatted.replace('.', ","),
        Language::English => formatted,
    }
}

/// Decibels with one decimal place and the language's separator; other units have their own
/// formatters below.
pub fn decibels(language: Language, value: f32) -> String {
    let formatted = format!("{value:.1}");
    let number = if formatted == "-0.0" {
        "0.0"
    } else {
        &formatted
    };
    match language {
        Language::German => format!("{} dB", number.replace('.', ",")),
        Language::English => format!("{number} dB"),
    }
}

/// A value with a fixed number of decimals and its unit, in the language's decimal sign.
pub fn measure(language: Language, value: f32, decimals: usize, unit: &str) -> String {
    let formatted = format!("{value:.decimals$}");
    match language {
        Language::German => format!("{} {unit}", formatted.replace('.', ",")),
        Language::English => format!("{formatted} {unit}"),
    }
}

/// Decibels of an equaliser band: signed, one decimal place, without the unit.
pub fn band_decibels(language: Language, value: f32) -> String {
    if value == 0.0 {
        return one_decimal(language, value);
    }
    let sign = if value > 0.0 { "+" } else { "" };
    format!("{sign}{}", one_decimal(language, value))
}

/// Two decimal places with the language's separator, like [`decibels`].
pub fn milliseconds(language: Language, value: f64) -> String {
    let formatted = format!("{value:.2}");
    match language {
        Language::German => format!("{} ms", formatted.replace('.', ",")),
        Language::English => format!("{formatted} ms"),
    }
}

/// The question before an HDCP or 4K/8K format change: what changes, that the picture can go
/// black, and how to undo it.
pub fn hdmi_change_question(
    language: Language,
    kind: HdmiSettingKind,
    source: &str,
    value: &str,
) -> String {
    match (language, kind) {
        (Language::German, HdmiSettingKind::Hdcp) => format!(
            "HDCP von {source} auf {value} ändern? Das Bild kann schwarz werden. Rückgängig: den alten Wert wieder wählen."
        ),
        (Language::German, HdmiSettingKind::SignalFormat) => format!(
            "4K/8K-Format von {source} auf {value} ändern? Das Bild kann schwarz werden. Rückgängig: den alten Wert wieder wählen."
        ),
        (Language::English, HdmiSettingKind::Hdcp) => format!(
            "Change HDCP of {source} to {value}? The picture can go black. To undo, pick the old value again."
        ),
        (Language::English, HdmiSettingKind::SignalFormat) => format!(
            "Change the 4K/8K format of {source} to {value}? The picture can go black. To undo, pick the old value again."
        ),
    }
}

/// The line over values the last read could not renew; `time` is the local `hh:mm`.
pub fn hdmi_last_read(language: Language, time: &str) -> String {
    match language {
        Language::German => format!("Zuletzt gelesen um {time}, seitdem nicht lesbar."),
        Language::English => format!("Last read at {time}, could not be read since."),
    }
}

/// The heading of one TV's block: what the TV can take, not what is playing.
pub fn television_on_output(language: Language, output: u8) -> String {
    match language {
        Language::German => format!("Fernseher an HDMI {output} unterstützt"),
        Language::English => format!("TV on HDMI {output} supports"),
    }
}

/// The TV on one output, by its name in the HDMI diagnostics.
pub fn television_name(language: Language, output: u8) -> String {
    match language {
        Language::German => format!("TV an HDMI {output}"),
        Language::English => format!("TV on HDMI {output}"),
    }
}

/// The best the TV takes; without `hertz` its rate is not told.
pub fn up_to_resolution(language: Language, family: &str, hertz: Option<u16>) -> String {
    let rate = hertz.map_or_else(String::new, |hertz| format!(" {hertz} Hz"));
    match language {
        Language::German => format!("bis {family}{rate}"),
        Language::English => format!("up to {family}{rate}"),
    }
}

pub fn colour_bits(language: Language, bits: &str) -> String {
    match language {
        Language::German => format!("{bits} Bit"),
        Language::English => format!("{bits} bits"),
    }
}

/// The hint for a player that should send a picture and does not.
pub fn no_picture_from(language: Language, source: &str) -> String {
    match language {
        Language::German => {
            format!("Von {source} kommt kein Bild. Ist das Gerät an und verbunden?")
        }
        Language::English => {
            format!("No picture comes from {source}. Is the device on and connected?")
        }
    }
}

/// The hint for a source without HDMI settings, such as the radio.
pub fn no_hdmi_source(language: Language, source: &str) -> String {
    match language {
        Language::German => format!("{source} sendet kein HDMI-Bild an den Receiver."),
        Language::English => format!("{source} sends no HDMI picture to the receiver."),
    }
}

pub fn television_lacks(language: Language, television: &str, format: &str) -> String {
    match language {
        Language::German => format!("{television} unterstützt kein {format}."),
        Language::English => format!("{television} does not support {format}."),
    }
}

/// The hint for an input whose limits hold it back, named as in the table.
pub fn limited_input(language: Language, source: &str, limits: &str) -> String {
    match language {
        Language::German => format!("{source} ist eingeschränkt ({limits})"),
        Language::English => format!("{source} is limited ({limits})"),
    }
}

/// What the HDMI tests do, before one is started.
pub fn hdmi_tests_note(language: Language, source: &str) -> String {
    match language {
        Language::German => format!(
            "Geprüft wird {source}. Bild und Ton können kurz aussetzen. Bild- und Tontest dauern etwa 3 Sekunden, der Eingangstest etwa 15."
        ),
        Language::English => format!(
            "The tests check {source}. Picture and sound can drop out for a moment. The picture and sound tests take about 3 seconds, the input test about 15."
        ),
    }
}

/// Why the cable test is not offered for `source`.
pub fn format_not_restorable(language: Language, source: &str) -> String {
    match language {
        Language::German => format!(
            "Mit {source} geht der Kabeltest nicht: Er ändert das 4K/8K-Format, und das jetzige Format dieser Quelle kann die App nicht wieder einstellen. Bitte für den Test eine andere HDMI-Quelle wählen."
        ),
        Language::English => format!(
            "The cable test does not work with {source}: it changes the 4K/8K format, and the app cannot set the present format of this source again. Please select another HDMI source for the test."
        ),
    }
}

/// The best a cable passed with, `4K (18 Gbit/s)`.
pub fn carries_up_to(language: Language, rate: &str) -> String {
    match language {
        Language::German => format!("Schafft bis {rate}"),
        Language::English => format!("Carries up to {rate}"),
    }
}

/// The values `source` had before a cable test.
pub fn old_settings(language: Language, source: &str, format: &str, maximum: &str) -> String {
    match language {
        Language::German => {
            format!("Vorher bei {source}: 4K/8K-Format {format}, max. Auflösung {maximum}.")
        }
        Language::English => {
            format!("{source} before: 4K/8K format {format}, max. resolution {maximum}.")
        }
    }
}

/// What else can be tried by hand; not known to work in every case.
pub fn choose_format_again(language: Language, source: &str, format: &str) -> String {
    match language {
        Language::German => format!(
            "Es kann auch helfen, {source} als Quelle zu wählen und in der Karte „TV und HDMI“ erst ein anderes 4K/8K-Format und dann wieder „{format}“ einzustellen."
        ),
        Language::English => format!(
            "It can also help to select {source} as the source and, in the “TV and HDMI” card, to choose another 4K/8K format first and then “{format}” again."
        ),
    }
}

/// Marks the result of a test on a source that is not selected any more.
pub fn no_longer_selected(language: Language, source: &str) -> String {
    match language {
        Language::German => format!("{source} (nicht mehr gewählt)"),
        Language::English => format!("{source} (no longer selected)"),
    }
}

/// A failed test whose status has no known meaning.
pub fn failed_with_code(language: Language, code: &str) -> String {
    match language {
        Language::German => format!("Nicht bestanden (Code {code})"),
        Language::English => format!("Failed (code {code})"),
    }
}

/// The signal an input test measured on its way in and out.
pub fn signal_in_and_out(language: Language, input: &str, output: &str) -> String {
    match language {
        Language::German => format!("Eingang {input}; Ausgang {output}"),
        Language::English => format!("Input {input}; output {output}"),
    }
}

/// A signal code without a name: only the measured codes are named.
pub fn unnamed_code(language: Language, code: u8) -> String {
    match language {
        Language::German => format!("Code {code}"),
        Language::English => format!("code {code}"),
    }
}

/// The system's display language decides the first start; everything else falls back to English.
#[cfg(windows)]
pub fn system_language() -> Language {
    // SAFETY: GetUserDefaultUILanguage takes no arguments and has no failure mode.
    let identifier = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    language_for(identifier)
}

#[cfg(not(windows))]
pub fn system_language() -> Language {
    language_for_locale(|name| std::env::var(name).ok())
}

/// In the order the system's own programs ask them; `LANGUAGE` is a list, its first entry counts.
#[cfg(not(windows))]
const LOCALE_VARIABLES: [&str; 4] = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"];
/// Ends the language in a locale such as `de_DE.UTF-8`, `de@euro` or `de:en`.
#[cfg(not(windows))]
const LOCALE_SEPARATORS: [char; 4] = [':', '_', '.', '@'];
#[cfg(not(windows))]
const GERMAN_LOCALE: &str = "de";

/// German when the first locale variable that is set names German, else English.
#[cfg(not(windows))]
fn language_for_locale(variable: impl Fn(&str) -> Option<String>) -> Language {
    let locale = LOCALE_VARIABLES
        .iter()
        .filter_map(|name| variable(name))
        .find(|value| !value.is_empty())
        .unwrap_or_default();
    if locale.split(LOCALE_SEPARATORS).next() == Some(GERMAN_LOCALE) {
        return Language::German;
    }
    Language::English
}

/// Maps a Windows language identifier to the closest supported language.
#[cfg(windows)]
fn language_for(identifier: u16) -> Language {
    if identifier & PRIMARY_LANGUAGE_MASK == PRIMARY_LANGUAGE_GERMAN {
        return Language::German;
    }
    Language::English
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_is_non_empty_in_both_languages() {
        for language in Language::ALL {
            for text in Text::ALL {
                assert!(!tr(language, text).is_empty(), "{text:?} in {language:?}");
            }
        }
    }

    /// The reason named the timer "Sleep-Timer" and said "zurücksetzen", which reads like the
    /// factory reset in the same history; the window calls it "Einschlaf-Timer" and every other
    /// reason says "zurücknehmen".
    #[test]
    fn the_running_sleep_timer_reason_uses_the_words_of_the_window() {
        for language in Language::ALL {
            let reason = tr(language, Text::HistoryReasonSleepRunning).to_lowercase();
            let timer = tr(language, Text::SleepTimer).to_lowercase();
            assert!(reason.contains(&timer), "{reason:?} names {timer:?}");
        }
        let german = tr(Language::German, Text::HistoryReasonSleepRunning);
        assert!(german.ends_with("zurücknehmen"), "{german:?}");
        let english = tr(Language::English, Text::HistoryReasonSleepRunning);
        assert!(english.ends_with("taken back"), "{english:?}");
    }

    /// "Speichern…" was the one text of 25 with a space before its ellipsis.
    #[test]
    fn no_text_has_a_space_before_its_ellipsis() {
        for language in Language::ALL {
            for text in Text::ALL {
                let words = tr(language, text);
                assert!(!words.contains(" \u{2026}"), "{text:?} in {language:?}");
            }
        }
    }

    /// The Inputs window said "Analog" where the input mode of the same connector says
    /// "Analogue"; English spells British throughout.
    #[test]
    fn the_analog_connector_is_spelled_like_the_analog_input_mode() {
        assert_eq!(
            tr(Language::English, Text::InputsAnalog),
            tr(Language::English, Text::Analog)
        );
    }

    #[test]
    fn languages_differ_for_translated_texts() {
        let translated = Text::ALL
            .iter()
            .filter(|text| tr(Language::German, **text) != tr(Language::English, **text))
            .count();
        assert!(translated > Text::ALL.len() / 2);
    }

    #[cfg(windows)]
    #[test]
    fn every_german_variant_selects_german() {
        assert_eq!(language_for(0x0407), Language::German);
        assert_eq!(language_for(0x0C07), Language::German);
        assert_eq!(language_for(0x0807), Language::German);
        assert_eq!(language_for(0x0409), Language::English);
    }

    #[cfg(not(windows))]
    #[test]
    fn no_text_names_windows_on_another_system() {
        for language in Language::ALL {
            for text in Text::ALL {
                assert!(!tr(language, text).contains("Windows"), "{text:?}");
            }
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn the_first_locale_variable_that_is_set_decides() {
        let language = |set: &[(&str, &str)]| {
            language_for_locale(|name| {
                set.iter()
                    .find(|(variable, _)| *variable == name)
                    .map(|(_, value)| (*value).to_owned())
            })
        };
        assert_eq!(language(&[("LANG", "de_DE.UTF-8")]), Language::German);
        assert_eq!(language(&[("LC_MESSAGES", "de")]), Language::German);
        let list_before_lang = [("LANGUAGE", "de_AT:en"), ("LANG", "en_US.UTF-8")];
        assert_eq!(language(&list_before_lang), Language::German);
        let empty_is_not_set = [
            ("LANGUAGE", ""),
            ("LC_ALL", "en_GB.UTF-8"),
            ("LANG", "de_DE"),
        ];
        assert_eq!(language(&empty_is_not_set), Language::English);
        assert_eq!(language(&[("LANG", "C.UTF-8")]), Language::English);
        assert_eq!(language(&[]), Language::English);
    }

    /// The hint once said "these values" while the values it meant are hidden.
    #[test]
    fn the_audyssey_hint_names_no_hidden_values() {
        assert!(!tr(Language::German, Text::AudysseyNotCalibrated).contains("Werte"));
        assert!(!tr(Language::English, Text::AudysseyNotCalibrated).contains("values"));
    }

    #[test]
    fn decibels_follow_language() {
        assert_eq!(decibels(Language::German, -25.0), "-25,0 dB");
        assert_eq!(decibels(Language::English, -25.0), "-25.0 dB");
        assert_eq!(decibels(Language::German, 0.5), "0,5 dB");
    }

    #[test]
    fn decibels_never_show_negative_zero() {
        assert_eq!(decibels(Language::English, -0.0), "0.0 dB");
        assert_eq!(decibels(Language::English, -0.04), "0.0 dB");
    }
}
