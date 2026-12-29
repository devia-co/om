# 0033. An unsent recording says why, and can be discarded

Date: 2026-12-29
Status: accepted

## Context
A recording the server would never accept stayed in the unsent list for good, with "Try Again" as its only button and "something went wrong on the server" as its only explanation (ADR 0029). The owner asked for two things: to be told why the server refused, so that he can decide to record something shorter, and an explicit way to discard.

## Decision
- **The reason is shown.** Too large: the recording's size and the 64 MB limit. Not readable as a recording (the server's `not_flac`). Anything else: the server's status code. The first two say that trying again will not help.
- **The size is checked in the app before sending.** A server may close the connection on an oversized upload before answering, which would look like a lost connection. The limit is therefore written in the app as well as in the server; the server remains the authority, and its "too large" answer is understood too.
- **Discard is explicit and asks first.** A button on every unsent recording, then a confirmation that says the recording exists only on this Mac. A recording being sent cannot be discarded.
- **This does not touch rule 1.** Facts are what the server has accepted. A recording that never arrived is not yet one.

## Consequences
- The limit lives in two places. If the server's changes, the app's must follow; until then the app refuses a file the server would take, or sends one it will refuse and still reports it correctly.
- Nothing warns while recording that the limit is near. A long recording is refused only once it is finished. Stopping or warning before the limit is the natural next step if long notes become usual.
