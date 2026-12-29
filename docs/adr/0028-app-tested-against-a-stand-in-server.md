# 0028. The Mac app is tested end to end against a stand-in server, and its API client is written by hand

Date: 2026-12-29
Status: accepted

## Context
The app now talks to the server: sign-in, the timeline, an entry's detail. Its end-to-end tests (rule 7) need a server to talk to, and must never reach the real one.

The real backend cannot run on a macOS runner: its dependencies (Postgres, an S3 store) run in Docker, which those runners do not have. Running the backend elsewhere and pointing the app at it would make every app test depend on the network and on a second machine.

Apple publishes a generator that writes a Swift client from an OpenAPI description. It is a new tool and three new dependencies.

## Decision
- **Stand-in server.** The end-to-end tests start a small HTTP server inside the test process (`OmUITests/StubServer.swift`), on the loopback address, and give its address to the app through `OM_SERVER_URL`. It answers the routes the app uses in the shapes `docs/api/openapi.json` describes.
- **Client by hand.** The app's API client (`OmCore/Server.swift`) is written by hand and tested to 100% against prepared answers. The app uses three routes; a generator is not worth a new tool yet. Worth revisiting when recording and upload add more.
- **Session.** The token is kept in the Keychain (service `co.devia.om`). With `OM_SESSION=memory` it is kept only while the app runs: the end-to-end tests use this, so each starts signed out and none touches a person's Keychain.
- **Language.** The tests start the app in English whatever the machine's language.
- **Audio playback** is left for the step that adds recording, where the app first handles audio.

## Consequences
- Nothing checks mechanically that the stand-in and the hand-written client match the real server. The API description is checked against the backend (ADR 0024 and the tests behind it), but the app's side is matched to that description by reading. The first use against `om.devia.co` is the real check.
- The test runner needs permission to accept local connections (`ENABLE_INCOMING_NETWORK_CONNECTIONS` on the test target only). The app itself only makes outgoing connections.
- The app is signed ad hoc, so macOS may ask for the Keychain password again after each new build.
- End-to-end tests take over the screen and keyboard. They run in CI; on the owner's Mac only when he asks.
