//! Gives the program its version and embeds the application icon in the Windows executable, so
//! Explorer shows it too.

#[path = "src/icon.rs"]
mod icon;
#[path = "../product_version.rs"]
mod product_version;

use std::path::PathBuf;

/// The sizes Windows picks from for lists, tiles and the taskbar.
const ICON_SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];
const RESOURCE_FILE: &str = "denon-desktop.res";

fn main() {
    product_version::embed();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon.rs");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    // Only the MSVC linker takes a `.res` file as a plain input.
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|environment| environment == "msvc");
    if !(windows && msvc) {
        return;
    }
    let folder = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let path = folder.join(RESOURCE_FILE);
    std::fs::write(&path, icon::resource_file(&ICON_SIZES)).expect("write the icon resource");
    println!("cargo:rustc-link-arg-bins={}", path.display());
}
