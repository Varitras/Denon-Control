//! What the TV on each HDMI output can take and what the HDMI signal carries, read over Telnet
//! with one query per field (`SSINFMO1RES ?`, `SSINFSIGCOS ?` …). The whole-group queries
//! `SSINFMO ?` and `SSINFSIG ?` stay unanswered (X3800H, 2026-12-12). None of these lines is in
//! Denon's command sheet.

use std::collections::BTreeMap;

/// Families the receiver names without rates; each is shown at its norm rate.
pub const RATELESS_FAMILIES: [(&str, u16); 2] = [("480p", 60), ("576i/p", 50)];

const RATE_SEPARATOR: char = '/';

/// The HDMI outputs; only outputs 1 and 2 were measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HdmiOutput {
    One,
    Two,
}

impl HdmiOutput {
    pub const ALL: [Self; 2] = [Self::One, Self::Two];

    pub fn number(self) -> u8 {
        match self {
            Self::One => 1,
            Self::Two => 2,
        }
    }

    pub(crate) fn from_digit(digit: char) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|output| char::from(b'0' + output.number()) == digit)
    }
}

/// One frame rate of a resolution; `suffix` is the receiver's letters after it (`AB` in
/// `100AB`, meaning unknown).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameRate {
    pub hertz: u16,
    pub suffix: String,
}

/// A resolution family with the frame rates the TV takes in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    pub family: String,
    pub rates: Vec<FrameRate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolutionEntry {
    Family(Resolution),
    /// A value the split does not recognise, kept as sent.
    Unread(String),
}

/// `1080p24/25/30` → family `1080p` with three rates; `480p` and `576i/p` are families without
/// rates. A family is digits followed by letters, so `480p` is never read as `4` at `80p`.
pub fn split_resolution(value: &str) -> ResolutionEntry {
    let value = value.trim();
    let unread = || ResolutionEntry::Unread(value.to_owned());
    if let Some((family, _)) = RATELESS_FAMILIES.iter().find(|(name, _)| *name == value) {
        return ResolutionEntry::Family(Resolution {
            family: (*family).to_owned(),
            rates: Vec::new(),
        });
    }
    let (digits, rest) = split_digits(value);
    let letters_end = rest
        .find(|character: char| !character.is_ascii_alphabetic())
        .unwrap_or(rest.len());
    let (letters, rates) = rest.split_at(letters_end);
    if digits.is_empty() || letters.is_empty() || rates.is_empty() {
        return unread();
    }
    let rates: Option<Vec<FrameRate>> = rates.split(RATE_SEPARATOR).map(frame_rate).collect();
    match rates {
        Some(rates) => ResolutionEntry::Family(Resolution {
            family: format!("{digits}{letters}"),
            rates,
        }),
        None => unread(),
    }
}

fn split_digits(text: &str) -> (&str, &str) {
    let end = text
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(text.len());
    text.split_at(end)
}

/// `60` or `100AB`; `None` for anything else.
fn frame_rate(text: &str) -> Option<FrameRate> {
    let (digits, suffix) = split_digits(text);
    let all_letters = suffix
        .chars()
        .all(|character| character.is_ascii_alphabetic());
    if digits.is_empty() || !all_letters {
        return None;
    }
    Some(FrameRate {
        hertz: digits.parse().ok()?,
        suffix: suffix.to_owned(),
    })
}

/// What the TV on one output reports. `connected` is `Some(false)` for `NON`; any other
/// interface word still means a device is there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HdmiTelevision {
    pub connected: Option<bool>,
    pub hdr: Vec<String>,
    pub resolutions: Vec<Resolution>,
    /// Resolution values the split did not recognise.
    pub unread: Vec<String>,
    pub features: Vec<String>,
    pub max_frl: Option<String>,
}

/// Colour space codes of `SSINFSIGCOS`, matched against the receiver's info screen and the
/// information page of Web Control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColourSpace {
    YCbCr422,
    YCbCr444,
    Rgb,
    YCbCr420,
    /// The X3600H names BT.2020 here, in place of the format, the X3800H as colorimetry.
    Bt2020,
    Other(u8),
}

impl ColourSpace {
    /// `None` for 0, the code without a signal.
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => None,
            1 => Some(Self::YCbCr422),
            2 => Some(Self::YCbCr444),
            3 => Some(Self::Rgb),
            8 => Some(Self::YCbCr420),
            9 => Some(Self::Bt2020),
            other => Some(Self::Other(other)),
        }
    }
}

/// Pixel depth codes of `SSINFSIGPIX`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelDepth {
    Bits8,
    Bits12,
    Other(u8),
}

impl PixelDepth {
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => None,
            1 => Some(Self::Bits8),
            3 => Some(Self::Bits12),
            other => Some(Self::Other(other)),
        }
    }
}

/// Colorimetry codes of `SSINFSIGECI`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colorimetry {
    Bt2020,
    Other(u8),
}

impl Colorimetry {
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => None,
            5 => Some(Self::Bt2020),
            other => Some(Self::Other(other)),
        }
    }
}

/// A value of the signal coming in and going out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InOut<T> {
    pub input: Option<T>,
    pub output: Option<T>,
}

impl<T> Default for InOut<T> {
    fn default() -> Self {
        Self {
            input: None,
            output: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalSide {
    Input,
    Output,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HdmiSignal {
    pub hdr: InOut<String>,
    pub colour_space: InOut<ColourSpace>,
    pub depth: InOut<PixelDepth>,
    pub colorimetry: InOut<Colorimetry>,
    pub frl: InOut<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HdmiState {
    /// An output appears with its first line.
    pub televisions: BTreeMap<HdmiOutput, HdmiTelevision>,
    pub signal: HdmiSignal,
}

/// The per-output fields, each with its own query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HdmiTelevisionField {
    Interface,
    Hdr,
    Resolutions,
    Features,
    MaxFrl,
}

impl HdmiTelevisionField {
    pub const ALL: [Self; 5] = [
        Self::Interface,
        Self::Hdr,
        Self::Resolutions,
        Self::Features,
        Self::MaxFrl,
    ];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Interface => "INT",
            Self::Hdr => "HDR",
            Self::Resolutions => "RES",
            Self::Features => "FEA",
            Self::MaxFrl => "MFR",
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.key() == key)
    }
}

/// The signal fields, each with its own query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HdmiSignalField {
    Hdr,
    ColourSpace,
    PixelDepth,
    Colorimetry,
    Frl,
}

impl HdmiSignalField {
    pub const ALL: [Self; 5] = [
        Self::Hdr,
        Self::ColourSpace,
        Self::PixelDepth,
        Self::Colorimetry,
        Self::Frl,
    ];
}
