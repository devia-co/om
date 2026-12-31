# 0050. The Android app people install is a release build, and the tests run against it

Date: 2026-12-30
Status: accepted; running the tests against this build is replaced by [ADR 0064](0064-the-android-tests-run-in-an-unshrunk-build.md)

## Context
Until now CI kept the debug build to install: 59 MB, open to a debugger, and with every library whole. That was fine to get going. For everyday use the owner should have what an app normally is: smaller, and closed.

A release build is made by leaving out everything the app does not seem to use. The tool that decides cannot see what is found by name while the app runs, and the shared core is reached exactly that way (UniFFI's Kotlin calls it through JNA). A rule left out of the list of what to keep gives an app that compiles and then stops when opened.

## Decision
- **A release build**: shrunk code and resources, not debuggable, signed with the same key as before (ADR 0047), so it installs over what is on the phone.
- **Kept whole**: the Kotlin code UniFFI writes, and JNA. The reasons are in `apps/android/app/proguard-rules.pro`.
- **The end-to-end tests run against the release build**, not the debug one. The emulator journey is then the proof that nothing the app needs was left out, on every pull request.
- **CI keeps the release build** as the artifact `om-android`, and lints it. The debug build is still there for a developer's machine, and CI no longer builds it.

## Consequences
- The file to install is about 19 MB.
- A crash seen on the phone names shortened classes. The table that turns them back is made with each build (`app/build/outputs/mapping/release/mapping.txt`); CI does not keep it yet.
- A fault that only the debug build would have is no longer seen by CI. Nobody installs that build.
