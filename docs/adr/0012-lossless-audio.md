# 0012. Voice notes are recorded as FLAC mono

Date: 2026-12-27
Status: accepted

## Context
The audio is the fact and is kept for ever. The format chosen for a recording cannot be improved afterwards. Future transcription models may make better use of a cleaner signal. Storage cost at one person's scale is negligible.

## Decision
The Mac app records voice notes as FLAC, one channel. FLAC is lossless: the decoded audio is identical to what was captured.

## Consequences
- Files are roughly four to five times larger than a good lossy encoding.
- The backend must decode FLAC into the samples the transcriber expects.
- Sample rate and bit depth are chosen when recording is built and stored with the blob.
