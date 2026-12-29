//! UniFFI's own generator, at the version the core is built with. It reads
//! the compiled core and writes the Swift or Kotlin code that calls it:
//!
//!     cargo run --manifest-path core/bindgen/Cargo.toml -- \
//!         generate --library <compiled core> --language kotlin --out-dir <folder>

fn main() {
    uniffi::uniffi_bindgen_main()
}
