# 0048. How the Mac app is built on the shared core, and the order it moves in

Date: 2026-12-30
Status: accepted

## Context
ADR 0039 put the rules of the app in a Rust core shared by every client, and left the Mac app to move onto it in steps. Until it has, the Mac's Swift logic and the core hold the same rules twice, and a rule changed in one has to be changed in the other.

## Decision
**How it is built**
- `apps/macos/build-core.sh` compiles the core for the Mac as a static library, has UniFFI write the Swift that calls it, and puts the two where the `OmCore` Swift package expects them: an XCFramework and one generated Swift file. Neither is kept in the repository.
- The generated Swift is a target of its own, `OmRust`. `OmCore` imports from it by name only what it uses, because the core has an `Entry`, an `Unsent` and an `Error` of its own.
- Apple silicon only, like the owner's Mac and the CI runners.
- The script runs before building or testing the app: `install.sh` and CI both call it. CI keeps the compiled libraries between runs, saved from main.

**The order**
1. **Linking, and the rules that stand alone** (this step): whether a code is worth sending, a file's hash, and which kind of picture a file is. Their Swift copies are gone.
2. **The session and the timeline**: signing in and out, reading, searching and loading more come from the core's `App`, as on Android. The Swift client of the server goes.
3. **Adding**: typed notes, pictures and what waits to be sent.
4. **Recording**: the core makes the FLAC file from what the microphone hears, and the Swift encoder goes.

Each step keeps the app's end-to-end tests green, against the same stand-in server.

## Consequences
- Building the Mac app now needs Rust, on the owner's Mac and in CI, and the first build takes a few minutes longer.
- The Mac workflow also runs when the core changes, and once on main to keep the core's compiled libraries.
- `OmCore`'s Swift tests shrink with each step. What they checked is checked by the core's tests, against the real server.
