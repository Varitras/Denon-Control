//! Included by the build scripts of both programs: the product version comes from VERSION in the
//! repository root, not from Cargo.toml. Cargo puts the package version into the identity of every
//! build artifact, so a version bump per commit left a full new set in target/ each time; with the
//! version in this file the artifacts are rebuilt in place. Cargo.toml stays at 0.0.0.
//!
//! Use `env!("APP_VERSION")` where a program shows or embeds its version, never the Cargo package
//! version.

use std::path::Path;

const VERSION_FILE: &str = "../../VERSION";

/// Sets `APP_VERSION` for the crate being built.
pub fn embed() {
    // Read at run time: env! would bake in the folder the build script was compiled in, and a
    // target folder shared with another (later removed) checkout then reads a path that is gone.
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    let path = Path::new(&manifest).join(VERSION_FILE);
    println!("cargo:rerun-if-changed={}", path.display());
    let version = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    let version = version.trim();
    assert!(
        !version.is_empty() && version.split('.').count() == 3,
        "{} must hold one version like 0.1.90, found {version:?}",
        path.display()
    );
    println!("cargo:rustc-env=APP_VERSION={version}");
}
