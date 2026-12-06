//! The TLS crypto provider every connection of the core uses.

use rustls::crypto::CryptoProvider;

/// rustls deprecates its ring provider because ring has no post-quantum key exchange. The only
/// provider with one, aws-lc, needs CMake and NASM to build on Windows, so the project stays on
/// ring; every caller goes through here, so that choice sits in one place.
#[allow(deprecated)]
pub(crate) fn ring_provider() -> CryptoProvider {
    rustls::crypto::ring::default_provider()
}
