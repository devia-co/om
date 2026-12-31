# om

A personal, chronological, append-only log of facts (voice notes, annotated images, photographed drawings), each with a searchable derived text. The name comes from *omnipresente*.

- `CLAUDE.md`: rules and context for anyone, human or agent, working here.
- `docs/design.md`: reasoning behind the first decisions, the scope of the first version and the order of work.
- `docs/adr/`: decisions.
- `backend/`: Rust service.
- `core/`: Rust library shared by every client (ADR 0039): the client of the server's API, the state behind the screens, and keeping and sending what a person adds.
- `apps/macos/`: Swift app.
- `apps/android/`: Kotlin app (ADR 0040). Screens and the phone itself; its rules are the core's.
- `infra/`: Terraform.
- `tools/`: small Rust programs used by CI, held to the same test rules as the backend.

## Where the project stands

Updated by every pull request that finishes or adds a step (rule 14 in `CLAUDE.md`). The full order of work and its reasoning are in `docs/design.md`.

Last updated: 2026-12-31.

**Done, newest first (the last four):**

- [x] **Entries with a scope, and a copy of one scope on the Mac's disk** (ADR 0061). An entry is put in a scope by typing the scope's name on it, and taken out by emptying it; nothing is in a scope unless it was put there. In Settings, the Mac app is told one scope and a folder, and from then on writes the entries of that scope there as plain text files, for other tools on the Mac to read, and removes the ones taken out. Entries in no scope, or in another, are never written.
- [x] **The Mac reads pictures** (ADR 0058). While it is open, the app has Claude Code, without a window and under the owner's sign-in, read each picture that waits, and tells the server what it shows. No API and no key. A photograph from the phone is read the next time the Mac app is open.
- [x] **What a picture shows, on screen** (Mac and Android): the description under the picture, what the reader was unsure of, and a diagram drawn again from the data, in the arrangement it was drawn in.
- [x] **The server keeps what a picture shows** (ADR 0057). Every picture waits to be read, as recordings wait to be transcribed. A reading is prose plus, for a diagram, the diagram as data: every box, line and word, where it was drawn. Search finds a picture by a word written in it.

**Next, in order (the next six):**

- [ ] **Five real drawings**: the owner photographs five of his own, and the instructions given to the reader, and the model it uses, are tuned on what comes back.
- [ ] **Read a picture again**, on request, from the Mac: one picture, or all of them when a better reader arrives.
- [ ] **Say why a picture was not read**, on the Mac: Claude Code missing, not signed in, or out of its allowance.
- [ ] **Photographs from an iPhone or a recent Android** (HEIC) shown on every device.
- [ ] **A cheaper reader behind an API**, on the server, if reading only while the Mac is open gets in the way.
- [ ] **Scopes on the phone**: put an entry in a scope, and see which one it is in, from Android.

The owner decided the direction on 2026-12-29: photographs on his Android phone next, and one core in Rust shared by every client.
The owner decided the direction on 2026-12-29: photographs on his Android phone next, and one core in Rust shared by every client. Still planned after these: semantic search.

## Running the checks locally

Backend, and each tool under `tools/` in the same way (needs `cargo-llvm-cov`, for example `brew install cargo-llvm-cov`). The backend's database tests start a real Postgres in Docker, so Docker must be running. The backend also compiles Whisper, which is C++ and needs `cmake` (`brew install cmake`), and its tests need a small speech model that the first line below downloads once (32 MB):

```sh
cd backend
./scripts/fetch-test-model.sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo llvm-cov --fail-under-lines 100 --fail-under-functions 100 --show-missing-lines
```

The compiler checks the backend's SQL queries against records kept in `backend/.sqlx`. After changing a query or a migration, refresh them (needs Docker and `cargo install sqlx-cli`):

```sh
backend/scripts/prepare-queries.sh
```

The backend program has three commands, described at the top of `backend/src/main.rs` together with the settings each needs: no argument serves requests, `migrate` updates the database schema, `enrol` sets up the authenticator app.

To read the API, open `docs/api/index.html` in a browser (double-click it in Finder). Nothing is served and the page makes no network requests.

That page and the description behind it, `docs/api/openapi.json`, are generated from the backend's code, and the tests fail when either is out of date. After changing a route, refresh both:

```sh
cd backend
cargo run -- openapi > ../docs/api/openapi.json
cargo run -- api-page > ../docs/api/index.html
```

The backend's tests also start a local S3-compatible server in Docker for files. They never use Backblaze.

Mutation testing of the backend (ADR 0031): changes the code one detail at a time and reports the changes no test notices. Slow, about a minute and a half for each change, so it is run by hand and not in CI. Needs `cargo install --locked cargo-mutants`.

```sh
backend/scripts/mutation-test.sh --file src/auth.rs   # one file
backend/scripts/mutation-test.sh                      # everything, some hours
```

Mac app logic. The app is built on the shared core, so build that first, and again whenever the core changes (ADR 0048):

```sh
apps/macos/build-core.sh
cd apps/macos/OmCore
swift test --no-parallel --enable-code-coverage
jq '[.data[0].files[] | select(.filename | contains("/Sources/OmCore/")) | .summary.lines]' "$(swift test --show-codecov-path)"
```

To put the app in Applications, built from this folder (quit om first):

```sh
apps/macos/install.sh
```

It is signed for this Mac only, so after each install macOS asks again for the microphone and may ask for the login password.

Mac app end to end. The app talks to a stand-in server started by the tests, never to the real one, and "records" a prepared file instead of the microphone (ADR 0029). This opens the app on screen for about half a minute, takes over the mouse and keyboard meanwhile, and records the **whole screen** into the result bundle, so close anything private first and do not share a local result bundle. CI runs these on every pull request that touches the app:

```sh
apps/macos/build-core.sh
cd apps/macos
xcodebuild test -project Om.xcodeproj -scheme Om -destination "platform=macOS,arch=arm64"
```

Android app (ADR 0040). Needs a Java development kit (21), the Android SDK with its NDK, and Rust's two Android targets (`rustup target add aarch64-linux-android x86_64-linux-android`, run inside `core/`). The build compiles the shared core for Android first, with `apps/android/build-core.sh`, then the app. It opens nothing on screen:

```sh
cd apps/android
./gradlew lintRelease assembleRelease
```

The result is `apps/android/app/build/outputs/apk/release/app-release.apk`, the build for everyday use (ADR 0050): shrunk, and not open to a debugger. CI builds the same file on every pull request that touches the app or the core, and keeps it as the artifact `om-android` of the run "Android app": download it on the phone and open it to install. Until the app is signed with a key of its own, each build is signed differently, so a new one installs only after the old one is removed.

Android app end to end (ADR 0041). These run in CI, on an emulator, against the real server program started by `cargo run --example test-server` in `core/`; `apps/android/end-to-end.sh` is what CI runs. Do not run an emulator on the owner's Mac while he works.

## Infrastructure

Terraform, in `infra/`. Everything is applied from the owner's Mac with credentials from the Keychain; `infra/tf` is `terraform` with those credentials loaded.

```sh
cd infra
./tf init        # once per checkout
./tf plan        # shows what would change; changes nothing
./tf apply       # asks before changing anything
```

The server (ADR 0022):

```sh
./ssh                                  # a shell on the server (opens SSH in the firewall, closes it after)
./ssh journalctl -u om-backend -n 50   # or one command: here, the backend's latest log lines
./enrol                                # connect your authenticator app (shows a QR code)
```

Every merge to `main` that touches the backend is deployed once its tests pass: CI publishes the image to GitHub's registry, the server fetches it within a minute, and the run waits until `https://om.devia.co/health` reports the new commit. To deploy `main` again without a merge, use "Run workflow" on the Backend workflow in the Actions tab.

To build and try the server's image locally:

```sh
docker build --tag om-backend:local backend
docker run --rm om-backend:local openapi
```

`infra/bootstrap/` was applied once to create the bucket that holds Terraform's state. It does not need running again.
