mod encode;
mod ignored;
mod parse;

pub use encode::{
    BASS_TREBLE_DECIBELS, DIRAC_SLOTS, LEVEL_LIMIT_DECIBELS, LFE_DECIBELS, QUICK_SELECT_SLOTS,
    SLEEP_MINUTES, SUBWOOFER_INDICES, encode, encode_with_maximum_volume,
};
pub use parse::{NO_RESOLUTION, NO_SAMPLE_RATE, is_empty_channel_layout, parse_line};
pub(crate) use {
    encode::switch_token,
    parse::{find_token, switch},
};
