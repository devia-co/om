# 0045. Android: an entry by itself, to hear it and to add notes about it

Date: 2026-12-30
Status: accepted

## Context
The Android app showed the timeline and added to it, but a voice note could not be heard on the phone, and nothing could be written or said about an earlier entry. The Mac app does both in the detail of an entry.

## Decision
- **Touching an entry opens it by itself**: all of its words, its picture, the model that produced its text, and what has been written or said about it, oldest first.
- **Which notes are about an entry is the core's rule** (ADR 0039): the entries on screen that point at it, as on the Mac. The app asks the core.
- **A note about it is typed there, or said**: the Record button, while an entry is open, records a note about that entry. Both go through the core like any other note (ADR 0042, ADR 0044).
- **Hearing a recording**: the app fetches the file through the core and hands it to the phone's own player, which reads FLAC. The player sits behind an interface, and the end-to-end test puts a silent one in its place, checking that what it was handed is the recording.

## Consequences
- Notes about an entry older than what the timeline has loaded are not shown until it is loaded, as on the Mac. An entry's own page on the server is the fix, when it matters.
- Playing is all or nothing: there is no moving within a recording yet.
- The real player is not driven by tests. It is checked by hand.
