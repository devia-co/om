# 0041. The Android app's end-to-end tests run against the real server

Date: 2026-12-29
Status: accepted

## Context
The Mac app's end-to-end tests talk to a stand-in server, because the real one needs Docker and GitHub's macOS runners have none (ADR 0028). The cost is that nothing proves the app and the real server understand each other. The Android app can be tested on Linux, where Docker is available and minutes are not the scarce resource (ADR 0015).

The owner reviews changes by watching a video of the end-to-end run (ADR 0008). His Mac must not run emulators while he works.

## Decision
- **The tests run in CI only, on an Android emulator on a Linux runner**, on every pull request that touches the app, the core or the backend.
- **They talk to the real server program**, with a real database and file store in containers. `core/examples/test-server.rs` starts it, reusing what the core's own tests use, enrols one person and prints the authenticator's secret. Everything is thrown away with the runner.
- **The app is built for the tests with `-Pom.server`** naming that server. Without it the app talks to `https://om.devia.co`. The build that the owner installs is made in another job, without it.
- **The test works out sign-in codes itself**, from the secret. This is the only place outside the server where that sum is written; it is test code, not a rule of the app.
- **One journey per sign-in.** The server takes each code once, so a second sign-in in the same run would wait half a minute for the next code.
- **The emulator's screen is recorded** with Android's own recorder, and the video is linked from a comment on the pull request, pass or fail.
- **The emulator comes from the GitHub action `reactivecircus/android-emulator-runner`**, pinned to a commit. It only runs in CI.

## Consequences
- A change to the server's API that the app cannot read fails the app's tests in the same pull request.
- Android's recorder stops after three minutes. The app is built before recording starts; if the tests ever outgrow three minutes the recording is split or the tests are.
- The journey pauses for a second and a half at each step so that the video can be followed. It costs seconds.
- Kotlin code other than the tests has no coverage figure: it is screens and the phone's own services, and the rules are in the core, which is held to 100%.
