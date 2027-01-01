//! What every om client does that is neither a screen nor a device: the
//! shared core (ADR 0039). The Mac and Android apps call this library, so a
//! rule is written and tested once.
//!
//! So far: the client of the server's API, the state behind the sign-in
//! screen and the timeline, keeping and sending what a person adds, and
//! making a voice recording out of what a microphone hears.
//!
//! Swift and Kotlin call it through code that UniFFI generates from the
//! `uniffi` marks on the types and functions here. That is why what crosses
//! is kept plain: an id is its usual text, and a moment is milliseconds since
//! 1970 (see `entry::moment`).

pub mod api;
pub mod app;
pub mod copy;
pub mod editor;
pub mod entry;
pub mod foreign;
pub mod outbox;
pub mod picture;
pub mod player;
pub mod reading;
pub mod recording;
pub mod take;

uniffi::setup_scaffolding!();
