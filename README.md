# om

A personal, chronological, append-only log of facts (voice notes, annotated images, photographed drawings), each with a searchable derived text. The name comes from *omnipresente*.

- `CLAUDE.md`: rules and context for anyone, human or agent, working here.
- `docs/design.md`: reasoning behind the first decisions, the scope of the first version and the order of work.
- `docs/adr/`: decisions.
- `backend/`: Rust service.
- `apps/macos/`: Swift app.
- `infra/`: Terraform.

## Running the checks locally

Backend (needs `cargo-llvm-cov`, for example `brew install cargo-llvm-cov`):

```sh
cd backend
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo llvm-cov --fail-under-lines 100 --fail-under-functions 100 --show-missing-lines
```

Mac app logic:

```sh
cd apps/macos/OmCore
swift test --enable-code-coverage
python3 ../scripts/check-coverage.py "$(swift test --show-codecov-path)"
```

Mac app end to end. This opens the app on screen for a few seconds and records the **whole screen** into the result bundle, so close anything private first and do not share a local result bundle:

```sh
cd apps/macos
xcodebuild test -project Om.xcodeproj -scheme Om -destination "platform=macOS,arch=arm64"
```
