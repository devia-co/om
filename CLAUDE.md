# om

The project is called **om** (from *omnipresente*). Use `om` as the prefix for resources and `co.devia.om` as the app identifier. Three things keep the earlier working name `personal-log` for now: the local folder, the Hetzner project and the Keychain entries below. See ADR 0009.

A personal, chronological, append-only log of **facts**: voice notes, annotated images, photographed hand drawings. Each fact gets a searchable text **derivation** (transcript, description, structured diagram). Synthesis ("second brain") is a later layer built on top of the facts, never instead of them.

Read `docs/design.md` before planning anything non-trivial. Decisions live in `docs/adr/`.

## Owner context

- One user for now: José. He does not review code line by line. Tests, types and CI are how correctness is established, so they are not optional.
- He reads SQL comfortably. He is new to Rust, Swift and desktop end-to-end testing. Explain choices in those areas in plain terms.
- He writes in European Portuguese; reply in the language he uses. Code, comments, commits and docs in this repo are in English.

## Stack

| Part | Choice |
|---|---|
| Desktop app (first) | Swift + SwiftUI, standard macOS look. Built with Xcode 27 (macOS 27 SDK); deployment target macOS 26, because the owner's Mac runs 26.7 |
| Mobile | Android, Kotlin + Jetpack Compose. See ADR 0040 |
| Shared core | Rust, called from Swift and Kotlin through UniFFI. Everything that is neither a screen nor a device lives here. See ADR 0039 |
| Backend | Rust |
| Database | Postgres on Neon, accessed with `sqlx`, migrations with `sqlx migrate` (plain SQL files) |
| Files | Backblaze B2 (S3-compatible), region `eu-central-003` |
| Compute | Hetzner Cloud, the cheapest always-on machine, running the backend container at `https://om.devia.co` behind Caddy (HTTPS) and a stable IP. See ADR 0022 |
| Sign-in | One user, authenticator-app codes (TOTP). See ADR 0010 |
| Infrastructure | Terraform, everything declared, including GitHub Actions secrets |

## Layout

```
backend/      Rust service
core/         Rust library shared by every client
apps/macos/   Swift app
apps/android/ Kotlin app
infra/        Terraform
tools/        small Rust programs used by CI (same test rules as the backend)
scripts/      shell scripts used by CI
docs/         design.md, adr/
```

One repository on purpose: an API change and its client change ship in one PR and are tested together.

## Rules

1. **Facts are immutable.** Entries and blobs are never updated or deleted. A correction is a new entry pointing at the old one. One thing is not a fact: what a document says, which is the owner's writing in progress and is replaced as he writes (ADR 0067).
2. **Derivations are disposable.** Transcripts, descriptions, diagrams and embeddings can be dropped and regenerated from the facts. Each records which model produced it.
3. **Keep the data model easy to change.** It is not settled. Prefer additive migrations; put uncertain fields in a JSON column until they stabilise.
4. **Every external service sits behind a trait/protocol** (transcriber, blob store, vision model) so it can be faked in tests and swapped later.
5. **Tests ship with the code.** Target is 100% coverage on the backend, on the shared core and on app logic (models, state, networking). SwiftUI views are covered by end-to-end tests, not by coverage numbers. A test that executes lines without asserting behaviour does not count.
6. **Backend integration tests use testcontainers** (Postgres, an S3-compatible store). No mocks for the database. **Tests never write to Backblaze**, locally or in CI.
7. **Any change to `apps/macos/` runs the app's end-to-end tests** (XCUITest) in CI, on `main` right after it is merged (ADR 0056). Before the pull request is opened, the logic tests with their coverage check and a build of the app and its tests are run locally. A failure on `main` is fixed before any other Mac work. In test mode the app takes audio from a fixture file, never the microphone.
8. **End-to-end runs always record video**, on success as well as on failure, and CI attaches it to the PR (uploaded as an artifact, linked from a PR comment; for the Mac app, after the merge). José does not read the code; the video is how he reviews what was built. See ADR 0008.
9. **CI filters by path** so backend-only PRs do not spend macOS minutes.
10. **Record decisions as ADRs.** A new decision that replaces an old one marks the old ADR as superseded and links to it. Do not edit the substance of an accepted ADR.
11. **Logic goes in the shared core.** A rule that is neither a screen nor a device is written once, in Rust, in `core/`, and never again in Swift or Kotlin (ADR 0039). Beyond that, keep it simple and conventional for each language.
12. **Do not copy code or concrete values from other codebases** into this one. Borrowing ideas and structure is fine.
13. **No new languages or tools without asking the owner.** The languages here are Rust, Swift, Kotlin, SQL, Terraform and shell (with `jq` for JSON). Kotlin is for the Android app only. Helper programs are written in Rust under `tools/`, with tests; a few lines of shell are fine for glue. Convenience is not a reason to add another language. One exception the owner agreed to: `docs/api/scalar.js`, a third-party script kept at a fixed version, draws the API page (ADR 0024). A second: the page that plays a video inside the apps (`core/src/player.html` and the `player_*.js` beside it) is JavaScript, because a web player is asked nothing any other way; it stays those few lines (ADR 0065). A third: the page a note is written in (`core/src/editor.html`) and the editor it starts, `core/src/editor_milkdown.js`, a third-party script kept at a fixed version (ADR 0066).

14. **Keep the plan in the README current.** The section "Where the project stands" in `README.md` shows the last four steps done and the next six planned, as a checklist (ticked for done, unticked for planned). A pull request that finishes a step, or changes what is planned, updates it.

## Out of scope for now

Do not build these unless asked: threads in the UI, offline capture and sync, end-to-end encryption, encrypted search, collectors for WhatsApp/Signal/Slack, semantic search. Authentication is in scope (ADR 0010). Keyword search comes right after the first version of the app.

## Credentials

Never print, log or commit secret values. Do not paste them into chat.

Bootstrap credentials are in the macOS Keychain (account = the macOS user). The service names keep the old working name:

| Keychain service | What |
|---|---|
| `neon-api-key-personal-log` | Neon personal API key |
| `hetzner-api-token-personal-log` | Hetzner Cloud token, read/write, project `personal-log` |
| `backblaze-key-id-personal-log` | Backblaze B2 key ID |
| `backblaze-app-key-personal-log` | Backblaze B2 application key (all buckets) |
| `github-packages-token-personal-log` | GitHub token that can only read packages; the server uses it to fetch the backend's image |

Read one with `security find-generic-password -a "$USER" -s <service> -w`, into an environment variable, never to the terminal.

## GitHub

This repo is `devia-co/om`. It belongs to the `devia-co` organisation and is driven by the personal account `zesantos`. The machine's default `gh` account is a different one and must stay the default.

- Run `gh` for this repo as `GH_TOKEN="$(gh auth token --user zesantos)" gh ...`.
- Do not run `gh auth switch` and do not change global git or `gh` configuration.
- Git identity and the push credential are set locally in this repo's `.git/config`.
- The repository is public (ADR 0046): anyone can read the code, the pull requests and the CI logs, so nothing secret, and neither the server's address nor the database's identifiers, goes in any of them. CI time is free; keep jobs path-filtered so that pull requests stay quick.

## Operations

- `terraform apply` runs from the owner's Mac, with the Keychain credentials (`infra/tf`). Run `plan` first and tell the owner what it would add, change and destroy before applying. CI only checks formatting and validity and holds no infrastructure credentials (ADR 0017).
- The backend deploys automatically on every merge to `main`, after the tests pass: CI publishes the image and the server fetches it within a minute. The deploy also migrates the production database.
- `infra/ssh` opens a shell on the server. `infra/enrol` is for the owner to run himself, never the assistant: it shows the authenticator secret.
- The DNS record for `om.devia.co` is created by hand at Gandi (see `docs/design.md`).
