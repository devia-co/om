//! What every om client does that is neither a screen nor a device: the
//! shared core (ADR 0039). The Mac and Android apps call this library, so a
//! rule is written and tested once.
//!
//! So far: the client of the server's API.

pub mod api;
pub mod entry;
