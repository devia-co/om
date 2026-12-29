# 0040. The Android app

Date: 2026-12-29
Status: accepted

## Context
The owner wants to add photographs from his phone's gallery and to take photographs with om. A photograph taken with om must behave like one taken with the phone's own camera: it must land in the phone's gallery, because his camera uploads to Tresorit pick photographs up from there. Only an app on the phone can do that. His phone runs Android, which `CLAUDE.md` already named as the mobile platform.

## Decision
- **An Android app in Kotlin, under `apps/android/`**, with Jetpack Compose and the platform's standard look. Its logic is the shared core (ADR 0039); Kotlin holds screens and device access.
- **First version**: sign in, the timeline, add photographs from the gallery, and take a photograph that is saved to the gallery and added to om. Voice notes and annotations on the phone come after.
- **A photograph taken in om is written to the phone's shared pictures (MediaStore), like the camera app does**, and then added to om from there. The gallery copy is the original; om keeps nothing private that the gallery lacks.
- **Installed from a file built by CI.** Each merge that touches the app or the core builds an APK the owner downloads on the phone. No store account. The APK is signed with a key kept as a CI secret, so that each new build installs over the last.
- **Tests**: the logic is tested in the core. Screens get end-to-end tests on an Android emulator in CI, on Linux runners, with video, as rule 8 asks.

## Consequences
- New things to build with: the Android SDK and NDK, Gradle, and a Java runtime. They follow from Kotlin on Android, which the stack already named.
- Android asks the owner to allow installing from outside the store, once.
- A signing key becomes a secret to look after. Losing it means uninstalling and installing again, which also signs the app out.
- Emulator runs are slow. They run only when the app or the core changes.
