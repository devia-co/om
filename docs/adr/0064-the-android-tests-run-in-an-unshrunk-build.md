# 0064. The Android end-to-end tests run in an unshrunk build; the shrunk one is opened

Date: 2026-12-31
Status: accepted. Replaces the part of [ADR 0050](0050-the-android-release-build.md) that ran the tests against the release build.

## Context
ADR 0050 pointed the end-to-end tests at the release build, to show that shrinking left out nothing the app needs. It did the opposite. The tests run inside the app and share its libraries. In the shrunk build those libraries are partly gone and partly renamed, so the test program first found no test, and then, once its names were kept, stopped before its first step for want of a class. The build tool called both a pass. From 30 to 31 December every Android run was green without the app being opened once (issue 101), and the video showed the phone's home screen.

## Decision
- **The tests run in a build of their own**, `journey`: the release build, signed the same way, with nothing left out.
- **The shrunk build is opened** on the same emulator after the tests: installed, started, and looked at. It must still be running and showing the sign-in screen, which it reaches only after loading the shared core. That is the stop-when-opened failure ADR 0050 was worried about.
- **A run fails** when no test ran, when the report records a failure, or when the shrunk build did not open, whatever the build tool says. On failure the script prints why a process died.

## Consequences
- What only breaks in the shrunk build after sign-in is not caught by CI. The owner uses that build daily; such a break shows there.
- The run builds the app twice.
