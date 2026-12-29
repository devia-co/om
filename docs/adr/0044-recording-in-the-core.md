# 0044. The core makes the recording; voice notes on Android

Date: 2026-12-29
Status: accepted

## Context
A voice note has to reach the server as FLAC (ADR 0012). The Mac app has macOS write the FLAC file (ADR 0029). Android has no ready way to record one, and what a recording is (its format, how long it has been going, what becomes of it when stopped or cancelled) is neither a screen nor a device, so it belongs in the shared core (ADR 0039).

## Decision
- **The device only listens.** It hands the core what its microphone hears: one channel, sixteen bits a sample, at the rate the microphone gives. On Android that is 48 kHz, as on the Mac.
- **The core makes the FLAC file as the sound arrives**, block by block, with the `flacenc` library (Rust, Apache-2.0). A long recording is held only in its encoded form, and stopping has almost nothing left to do.
- **The core holds the state of a recording**: whether one is under way, how many seconds, how loud. The screens show that. Stopping adds the recording to the log like anything else (ADR 0042); cancelling throws it away; one in which nothing was heard is dropped; signing out ends it.
- **On Android the microphone sits behind an interface**, and the end-to-end test puts a steady tone in its place. The phone asks the person the first time whether om may listen.

## Consequences
- The Mac app still records its own way until it moves onto the core.
- A recording lives in memory until it is stopped: if the app is killed meanwhile, it is lost.
- Android only lets an app listen while it is on screen, unless it runs a service made for that. There is none yet: a voice note is recorded with om open.
- The real microphone, and the phone's question about it, are not driven by tests. They are checked by hand.
- Listening to a voice note, and notes said about an entry, are not on Android yet. The core already takes both.
