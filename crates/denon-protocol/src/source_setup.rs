//! Per-source setup over Telnet: connector assignment, input mode, level and the name rules.
//! None of these lines is in Denon's command sheet; the answer form works as the set, as for
//! the speaker setup lines (X3800H, 2026-12-11).

use crate::change::KnownSource;
use crate::level::LEVEL_ZERO;
use std::fmt;
use std::ops::RangeInclusive;

/// The receiver keeps 16 characters and cuts a longer name without a note.
pub const SOURCE_NAME_LIMIT: usize = 16;
/// The range of the Web Control source level page; one `SSSLV` step is one dB.
pub const SOURCE_LEVEL_DECIBELS: RangeInclusive<i8> = -12..=12;

const OFF: &str = "OFF";
const FRONT_HDMI: &str = "FRO";
const HDMI_PREFIX: &str = "HD";
const COAXIAL_PREFIX: &str = "CO";
const OPTICAL_PREFIX: &str = "OP";
const ANALOG_PREFIX: &str = "AN";

/// The three connector lists of a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ConnectorKind {
    Hdmi,
    Digital,
    Analog,
}

impl ConnectorKind {
    pub const ALL: [Self; 3] = [Self::Hdmi, Self::Digital, Self::Analog];

    /// Line prefix of the list (`SSHDM`, `SSDIN`, `SSANA`).
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Hdmi => "SSHDM",
            Self::Digital => "SSDIN",
            Self::Analog => "SSANA",
        }
    }
}

/// Builds a numbered connector (`HD3` → `Hdmi(3)`).
type Numbered = fn(u8) -> Connector;

/// One connector of the receiver, or none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Connector {
    Off,
    Hdmi(u8),
    /// The HDMI input on the front of some models (X3600H).
    FrontHdmi,
    Coaxial(u8),
    Optical(u8),
    Analog(u8),
}

impl Connector {
    /// `OFF`, `HD1`, `FRO`, `CO2`, `OP1`, `AN4`.
    pub fn parse(token: &str) -> Option<Self> {
        if token == OFF {
            return Some(Self::Off);
        }
        if token == FRONT_HDMI {
            return Some(Self::FrontHdmi);
        }
        let numbered: [(&str, Numbered); 4] = [
            (HDMI_PREFIX, Self::Hdmi),
            (COAXIAL_PREFIX, Self::Coaxial),
            (OPTICAL_PREFIX, Self::Optical),
            (ANALOG_PREFIX, Self::Analog),
        ];
        numbered.into_iter().find_map(|(prefix, connector)| {
            let number = token.strip_prefix(prefix)?.parse().ok()?;
            Some(connector(number))
        })
    }

    pub fn token(self) -> String {
        match self {
            Self::Off => OFF.to_owned(),
            Self::Hdmi(number) => format!("{HDMI_PREFIX}{number}"),
            Self::FrontHdmi => FRONT_HDMI.to_owned(),
            Self::Coaxial(number) => format!("{COAXIAL_PREFIX}{number}"),
            Self::Optical(number) => format!("{OPTICAL_PREFIX}{number}"),
            Self::Analog(number) => format!("{ANALOG_PREFIX}{number}"),
        }
    }

    /// Whether a set may name this connector. The front socket was never measured as a set
    /// (decision 2026-12-17), so it is only read.
    pub fn is_settable(self) -> bool {
        self != Self::FrontHdmi
    }

    /// Whether this connector belongs in the `kind` list; `Off` belongs in every one.
    pub fn fits(self, kind: ConnectorKind) -> bool {
        match self {
            Self::Off => true,
            Self::Hdmi(_) | Self::FrontHdmi => kind == ConnectorKind::Hdmi,
            Self::Coaxial(_) | Self::Optical(_) => kind == ConnectorKind::Digital,
            Self::Analog(_) => kind == ConnectorKind::Analog,
        }
    }
}

/// The input mode of a source. Only the measured tokens can be set: `SSIPM<src> DIGITAL` and
/// `ANALOG` were not taken (2026-12-11), so their real tokens are unknown.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourceInputMode {
    Auto,
    Hdmi,
    Earc,
    Other(String),
}

impl SourceInputMode {
    pub fn parse(token: &str) -> Self {
        match token {
            "AUTO" => Self::Auto,
            "HDMI" => Self::Hdmi,
            "EARC" => Self::Earc,
            other => Self::Other(other.to_owned()),
        }
    }

    pub fn token(&self) -> &str {
        match self {
            Self::Auto => "AUTO",
            Self::Hdmi => "HDMI",
            Self::Earc => "EARC",
            Self::Other(token) => token,
        }
    }

    pub fn is_settable(&self) -> bool {
        !matches!(self, Self::Other(_))
    }
}

impl fmt::Display for SourceInputMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.token())
    }
}

/// The sources whose HDCP and 4K/8K format may be set: both lists name eight sources, and the
/// receiver's own page greys TV Audio and CD, so those two are only read (2026-12-12).
pub const HDMI_SETTING_SOURCES: [KnownSource; 6] = [
    KnownSource::SatelliteCable,
    KnownSource::MediaPlayer,
    KnownSource::BluRay,
    KnownSource::Game1,
    KnownSource::Aux1,
    KnownSource::Aux2,
];

/// The HDCP version a source offers (`SSHDC`). Only the measured tokens can be set; `2P3` is
/// what the page calls 2.3, but its set was never tried (2026-12-12).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HdcpSetting {
    Auto,
    Hdcp14,
    Other(String),
}

impl HdcpSetting {
    pub fn parse(token: &str) -> Self {
        match token {
            "AUT" => Self::Auto,
            "1P4" => Self::Hdcp14,
            other => Self::Other(other.to_owned()),
        }
    }

    pub fn token(&self) -> &str {
        match self {
            Self::Auto => "AUT",
            Self::Hdcp14 => "1P4",
            Self::Other(token) => token,
        }
    }

    pub fn is_settable(&self) -> bool {
        !matches!(self, Self::Other(_))
    }
}

impl fmt::Display for HdcpSetting {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.token())
    }
}

/// The 4K/8K signal format of a source (`SS48K`). Only the measured tokens can be set.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SignalFormat {
    Standard,
    Enhanced,
    /// Told once a limit of the source was changed on its own (2026-12-25); not a choice.
    Custom,
    Other(String),
}

impl SignalFormat {
    pub fn parse(token: &str) -> Self {
        match token {
            "STD" => Self::Standard,
            "ENH" => Self::Enhanced,
            "CTM" => Self::Custom,
            other => Self::Other(other.to_owned()),
        }
    }

    pub fn token(&self) -> &str {
        match self {
            Self::Standard => "STD",
            Self::Enhanced => "ENH",
            Self::Custom => "CTM",
            Self::Other(token) => token,
        }
    }

    pub fn is_settable(&self) -> bool {
        matches!(self, Self::Standard | Self::Enhanced)
    }
}

impl fmt::Display for SignalFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.token())
    }
}

/// Why a name cannot be given to a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceNameProblem {
    Empty,
    TooLong,
    ControlCharacter,
}

/// A source name the receiver keeps as given: trimmed, not empty, at most 16 characters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceName(String);

impl SourceName {
    pub fn new(name: &str) -> Result<Self, SourceNameProblem> {
        let name = name.trim();
        if name.is_empty() {
            return Err(SourceNameProblem::Empty);
        }
        if name.chars().any(char::is_control) {
            return Err(SourceNameProblem::ControlCharacter);
        }
        if name.chars().count() > SOURCE_NAME_LIMIT {
            return Err(SourceNameProblem::TooLong);
        }
        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Padded with spaces to the limit, as the receiver answers it.
    pub(crate) fn to_telnet(&self) -> String {
        format!("{:<width$}", self.0, width = SOURCE_NAME_LIMIT)
    }
}

/// `None` for a value outside the page's range: no receiver answer may enter the state there.
pub(crate) fn level_from_raw(raw: &str) -> Option<i8> {
    let raw: i16 = raw.parse().ok()?;
    // `parse` accepts a sign, so the bottom of the range would overflow a plain subtraction.
    let decibels = i8::try_from(raw.checked_sub(i16::from(LEVEL_ZERO))?).ok()?;
    SOURCE_LEVEL_DECIBELS
        .contains(&decibels)
        .then_some(decibels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connector_tokens_round_trip() {
        for token in [
            "OFF", "HD1", "HD6", "FRO", "CO1", "CO2", "OP1", "OP2", "AN5",
        ] {
            assert_eq!(Connector::parse(token).unwrap().token(), token);
        }
        assert_eq!(Connector::parse("XX1"), None);
        assert_eq!(Connector::parse("HD"), None);
    }

    #[test]
    fn a_connector_fits_only_its_own_list() {
        assert!(Connector::parse("FRO").is_some_and(|front| front.fits(ConnectorKind::Hdmi)));
        assert!(Connector::Optical(1).fits(ConnectorKind::Digital));
        assert!(!Connector::Optical(1).fits(ConnectorKind::Hdmi));
        assert!(Connector::Off.fits(ConnectorKind::Analog));
    }

    #[test]
    fn the_name_is_padded_to_the_limit() {
        let name = SourceName::new("CD").unwrap();
        assert_eq!(name.to_telnet().chars().count(), SOURCE_NAME_LIMIT);
    }
}
