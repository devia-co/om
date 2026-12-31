//! The tests of the client of the server's API.
//!
//! One test program on purpose. The client's functions are compiled into
//! each test program that uses them, and coverage is not added up across
//! programs: split in two, each half would look half tested.

mod answers;
mod app;
mod copy;
mod reading;
mod recording;
mod sending;
mod server;
