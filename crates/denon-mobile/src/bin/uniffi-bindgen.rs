//! Writes the Kotlin side of the library:
//! `uniffi-bindgen generate --language kotlin --no-format --out-dir <folder> <libdenon_mobile.so>`.
//! The library must still have its symbols, so run it before anything strips the file.

fn main() {
    uniffi::uniffi_bindgen_main();
}
