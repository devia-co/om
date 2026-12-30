# 0056. The Mac app's tests run on main, after the merge

Date: 2026-12-30
Status: accepted. Replaces the part of rule 7 and of ADR 0015 that had them run on every pull request.

## Context
On 2026-12-30 the Mac app's job waited between 15 and 60 minutes for a macOS runner each time, and 14 of 22 runs were cancelled by GitHub before one was free. Six pull requests piled up behind the first, each a layer on the one before, and every merge elsewhere put them in conflict and sent them round again. The same day, Linux jobs started within seconds. The owner asked for the work to move faster without dropping every guard.

## Decision
- **The Mac app's job (logic tests with full coverage, the end-to-end tests, the video) runs on `main` after a change is merged**, not on the pull request. It can be started by hand on a branch.
- **Before a Mac change is opened as a pull request, its author runs the logic tests with the coverage check and builds the app and its tests**, on the owner's Mac. The end-to-end tests are not run there: they take over the screen.
- **The video is linked from the pull request the change came in**, as before, a little after the merge instead of before it.
- **A failure on `main` is put right in the next change**, before anything else for the Mac.
- **Everything on Linux stays on the pull request**: the backend, the shared core, the Android app on its emulator, mutation testing on changed lines.

## Consequences
- `main` can be red for the Mac for a while. Nothing is delivered from that job: the Mac app is installed by hand, with `apps/macos/install.sh`, and should be installed from a commit whose run passed.
- A change to the shared core that breaks the Mac app is found after the merge. The core's own tests, and the Android app's on its emulator, still run before it.
- One Mac change at a time: the next is started from `main` once the one before is in.
