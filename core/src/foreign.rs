//! What each app provides to the core: the two things here are written in
//! Swift and in Kotlin, not in Rust.
//!
//! This file holds declarations only, and is the one file left out of the
//! core's coverage: the code UniFFI generates for these lets another
//! language answer, which no Rust test can make happen. The apps' own
//! end-to-end tests run it.

use crate::app::State;

/// Where the session token is kept between launches: the Keychain on a Mac,
/// the Keystore on Android.
#[uniffi::export(with_foreign)]
pub trait SessionStore: Send + Sync {
    fn load(&self) -> Option<String>;
    fn save(&self, token: String);
    fn clear(&self);
}

/// Told every time what the screens should show changes.
#[uniffi::export(with_foreign)]
pub trait Watcher: Send + Sync {
    fn changed(&self, state: State);
}
