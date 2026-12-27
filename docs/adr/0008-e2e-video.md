# 0008. End-to-end tests always record video

Date: 2026-12-27
Status: accepted

## Context
The owner does not review code. For user-facing work he needs to see the feature working. ADR 0005 already requires end-to-end tests on every PR that touches the Mac app.

## Decision
Every end-to-end run records video, whether it passes or fails. CI uploads the recording as an artifact of the run and posts a PR comment linking to it. The same tests run locally produce the same result bundle.

## Consequences
- A PR that changes the app is reviewed by watching a short recording.
- Recording on success costs artifact storage. Keep retention short, around 14 days.
- The mechanism is not yet proven on macOS. Try Xcode's own recording in the test result bundle first; fall back to a screen recording of the runner. If neither works on GitHub-hosted runners, raise it with the owner instead of silently dropping the requirement.
- This adds to ADR 0005 and does not replace it.
