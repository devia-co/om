# 0053. What is captured is looked at, or listened to, before it is added

Date: 2026-12-30
Status: accepted

## Context
Facts are immutable: once in the log, an entry and its file stay (rule 1). The owner pointed out what that costs in practice: a blurred photograph or a note said badly is kept for good, takes space, and makes one careful in the very act the app is meant to make easy. He asked that everything can be previewed or replayed before it is committed (issue 55).

## Decision
- **Capturing and adding are two steps.** A picture chosen or taken is shown; a voice note that was stopped can be played. Then it is added, or thrown away. Only adding puts it in the log.
- **Immutability starts at adding**, and is unchanged from there on.
- **For a voice note the shared core holds the stopped recording** (`finish_recording`, then `keep_reviewed` or `discard_reviewed`), so both apps behave alike. `stop_recording`, which stops and adds in one go, stays for a client that has not moved yet.
- **A recording that waits is still written down** (ADR 0052): if the app is closed before it is settled, it is found again and offered for sending, not lost.
- **A typed note needs nothing more**: writing it is already looking at it.
- **Pictures wait in each app**, which is where they come from (a picker, a camera, the clipboard); there is no rule in that to share.

## Consequences
- One more touch for each thing added. Adding is the prominent button.
- Thrown away, a photograph just taken with om's camera button is also removed from the phone's gallery; one chosen from the gallery is left where it was.
- What is thrown away never reaches the server.
