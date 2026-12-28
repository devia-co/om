# 0020. Files are uploaded by hash, then referenced by entries

Date: 2026-12-27
Status: accepted

## Context
The app has to send a recording and the entry that describes it, over connections that can drop half-way. Either the two travel in one request, or the file goes first and the entry refers to it. Files are already named by the SHA-256 of their contents ([ADR 0004](0004-facts-and-derivations.md)).

## Decision
Two requests, each safe to repeat:

1. `PUT /blobs/{sha256}` with the file as the body. The server computes the hash of what arrived and refuses the file if it differs from the one in the address.
2. `POST /entries` with a small JSON description that names the file by its hash and carries an id chosen by the app.

Further rules:

- Sending the same file again, or the very same entry again, succeeds and changes nothing. Reusing an entry id for a different entry is refused.
- The file is written to the file store first and recorded in the database after, so a recorded file always exists.
- Only FLAC is accepted for now ([ADR 0012](0012-lossless-audio.md)). The server reads the file's header to confirm it is FLAC and to learn its length; the app's word is not taken for either.
- A file may be at most 64 MiB, about an hour of speech. The server holds a file in memory while checking it.
- Creating a voice entry queues its transcription job in the same transaction ([ADR 0011](0011-transcription-as-background-job.md)).
- A file can be downloaded only by an owner who has an entry that uses it.
- The timeline is served newest first by time of occurrence, 50 entries at a time by default and at most 200, with an opaque cursor for the next page.

## Consequences
- After a failure the app repeats whichever request did not get an answer, with no risk of duplicates.
- A file damaged on the way is caught on arrival rather than at playback.
- A file uploaded but never referenced by an entry stays in the store unused. Nothing removes it; it costs its storage.
- Holding a whole file in memory sets a ceiling on length. A recording longer than about an hour needs a different upload path, to be designed if it is ever wanted.
- Downloads are whole files. Seeking within a long recording without downloading it first is not supported.
