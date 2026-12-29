# 0039. A core in Rust, shared by every client

Date: 2026-12-29
Status: accepted

## Context
The Mac app keeps its logic in Swift (`OmCore`): talking to the server, the entries, the queue of things not yet sent, and the state behind the window. An Android app is starting (ADR 0040). Written the usual way, all of that logic would exist twice, in two languages, and every rule added later would be written and tested twice. The owner decided on 2026-12-29 that as much as possible is to be Rust code shared by all clients, accepting the work it takes now.

## Decision
- **A Rust library, `core/`, holds everything that is neither a screen nor a device**: the client of the server's API, the entries and their kinds, the queue of recordings and pictures waiting to be sent, with its retries, and the state of the app (session, timeline, search, annotations, what is being recorded or played).
- **Each platform keeps only what belongs to it**: the screens, the microphone, the camera, the gallery, the file panels, and where the session is kept safe (Keychain on the Mac, the Android Keystore). The core reaches those through interfaces the platform implements, as rule 4 already asks.
- **UniFFI**, from Mozilla, generates the Swift and Kotlin code that calls the core. It runs only when building. The owner agreed to this tool (rule 13).
- **The core is tested in Rust, to the same standard as the backend**: 100% of lines and functions, and mutation testing. Because both are Rust, the core's tests run it against the real server program with a real database, which no client test could do before (ADR 0028).
- **Order: the Android app is built on the core from the start. The Mac app moves onto it afterwards, in steps**, each step keeping its end-to-end tests green. Until that is done, the Mac's Swift logic and the core hold the same rules twice.

## Consequences
- More to build: the core is compiled for each platform, so Mac builds will compile Rust, on the scarce macOS runners. Caching will matter.
- A bug in the core is a bug in every client, and a fix is a fix in every client.
- The stand-in server and its check against the API description (ADR 0032) stay for end-to-end tests of the screens, but the question "do the client and the server understand each other" moves to the core's own tests.
- While the Mac has not moved, a rule changed in the core must be changed in `OmCore` too. That is the cost of starting with Android, accepted to reach photographs on the phone sooner.
- `OmCore` shrinks to adapters and view state, and its Swift tests with it, as the Mac moves over.
