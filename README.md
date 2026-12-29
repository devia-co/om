# om

A personal, chronological, append-only log of facts (voice notes, annotated images, photographed drawings), each with a searchable derived text. The name comes from *omnipresente*.

- `CLAUDE.md`: rules and context for anyone, human or agent, working here.
- `docs/design.md`: reasoning behind the first decisions, the scope of the first version and the order of work.
- `docs/adr/`: decisions.
- `backend/`: Rust service.
- `apps/macos/`: Swift app.
- `infra/`: Terraform.
- `tools/`: small Rust programs used by CI, held to the same test rules as the backend.

## Where the project stands

Updated by every pull request that finishes or adds a step (rule 14 in `CLAUDE.md`). The full order of work and its reasoning are in `docs/design.md`.

Last updated: 2026-12-29.

**Done, newest first (the last four):**

- [x] **Mutation testing on the backend, and `docs/design.md` brought up to date** (step 11, PR 20). Six gaps found in the tests; five closed, one cannot be noticed. The last step of the first version.
- [x] **First real recording against `om.devia.co`** (2026-12-29). The owner signed in, recorded, and read the transcripts in Portuguese and English: the first proof that the app, the microphone, the upload and the transcription work together in production.
- [x] **Keyword search** (step 10, PR 17). `GET /entries?q=` and a search field in the app; accents and capitals do not matter.
- [x] **App: record, send, try again, listen** (step 9, PR 16). Record, Stop and Cancel; a failed upload keeps the recording; Play in the detail.

**Next, in order (the next six):**

- [ ] **Loose ends of the first version.** Done: a test that the stand-in server the app is tested against answers as the API description says (ADR 0032); an unsent recording says why the server refused it and can be discarded (ADR 0033). a deploy builds the image beside the tests and keeps the compiled libraries (ADR 0034). Still to do: show the detected language and the time of arrival in the detail.
- [ ] **Install the app with one command.** Today it is built by hand into a temporary folder. A command that builds it and puts it in Applications.
- [ ] **Mutation testing in CI, on the lines a pull request changes.** Today it is run by hand (ADR 0031).
- [ ] **Image with annotation** (second use case in `docs/design.md`). Upload a screenshot or photo and annotate it by text or voice.
- [ ] **Hand-drawn diagram** (third use case). Photograph a sketch; a vision model turns it into a described, searchable diagram.
- [ ] **Record without opening the window.** A menu bar item and a global shortcut, left out of the first version.

Everything here is the assistant's proposal for what follows and is the owner's to reorder.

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

Mac app logic:

```sh
cd apps/macos/OmCore
swift test --enable-code-coverage
jq '[.data[0].files[] | select(.filename | contains("/Sources/OmCore/")) | .summary.lines]' "$(swift test --show-codecov-path)"
```

Mac app end to end. The app talks to a stand-in server started by the tests, never to the real one, and "records" a prepared file instead of the microphone (ADR 0029). This opens the app on screen for about half a minute, takes over the mouse and keyboard meanwhile, and records the **whole screen** into the result bundle, so close anything private first and do not share a local result bundle. CI runs these on every pull request that touches the app:

```sh
cd apps/macos
xcodebuild test -project Om.xcodeproj -scheme Om -destination "platform=macOS,arch=arm64"
```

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
