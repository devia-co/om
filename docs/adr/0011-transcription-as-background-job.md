# 0011. Transcription runs as a background job

Date: 2026-12-27
Status: accepted

## Context
Local transcription on a small machine can take longer than the recording itself. Entries are immutable, so a processing status cannot live on the entry row.

## Decision
- Uploading a voice note stores the fact and returns immediately.
- Transcription runs afterwards as a background job in the backend process.
- Jobs are rows in their own table, with a status (waiting, running, done, failed), attempts and the last error. That table is mutable; it is working state, not a fact and not a derivation.

## Consequences
- The app shows an entry at once with "transcribing" and later replaces it with the transcript, or with a failure the user can see.
- A job that was running when the process stopped must be picked up again on start.
- The same table serves later derivations (image description, diagram extraction).
