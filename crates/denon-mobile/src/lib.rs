//! The receiver core for the Android app: a small interface that hands Kotlin finished values and
//! takes tasks. Rust knows the receiver and what a value means, Kotlin knows texts and looks; no
//! word of the receiver's protocol has to be understood over there.

#[cfg(target_os = "android")]
mod android;
mod source;

pub use source::{SourceKind, is_sound_only, source_kind};

uniffi::setup_scaffolding!();
