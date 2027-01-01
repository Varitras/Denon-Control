//! What only Android needs before the first download.

use jni::objects::{JClass, JObject};
use jni::{EnvUnowned, errors::ThrowRuntimeExAndDefault, jni_mangle};

/// Hands the app's context to Android's certificate check, which cover downloads over https use.
/// Kotlin calls it once, before the first `Session`, on any thread:
///
/// ```kotlin
/// package io.github.varitras.denoncontrol
///
/// object CertificateCheck {
///     init { System.loadLibrary("denon_mobile") }
///     @JvmStatic external fun prepare(context: Context)
/// }
/// ```
///
/// Class and method name are part of the symbol, so both sides change together.
#[jni_mangle("io.github.varitras.denoncontrol.CertificateCheck")]
pub fn prepare<'caller>(
    mut environment: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    context: JObject<'caller>,
) {
    environment
        .with_env(|environment| {
            rustls_platform_verifier::android::init_with_env(environment, context)
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}
