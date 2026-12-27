# Design notes

Status: starting point, written 2026-12-27 before any code. It records the reasoning behind the first decisions and the questions still open. When this document and an ADR disagree, the ADR wins.

## Why this exists

José wants a faithful record of what he thought, said and captured during a day, so that he (and any AI he uses) can work from what actually happened instead of from memory. A working day is fragmented: writing interrupted by meetings, a thought continued by voice in the car, a page of a book photographed with a comment. The log keeps all of it in one timeline and lets it be read back by thread.

Two layers, kept strictly apart:

1. **Facts.** "At 10:12 I recorded this audio." "At 14:03 I uploaded this photo and wrote X." Immutable.
2. **Everything built from facts.** Transcripts, summaries, articles, a second brain. Replaceable.

AI models are good at finding, connecting and summarising, and poor at being the store of record. The log is the store of record.

## First use cases, in order

1. **Voice note.** Press a button in the Mac app, record, stop. The audio is the fact. A transcript is produced automatically so the note is searchable and usable as context.
2. **Image with annotation.** Upload a screenshot or photo and annotate it with text or with voice. The image and the annotation are facts; the transcript of a voice annotation and any text read from the image are derivations.
3. **Hand-drawn diagram.** Photograph a sketch. The photo is the fact. The derivation is a structured diagram plus a text description, both searchable. Needs a vision model.

All three have the same shape: one or more files as the fact, plus derived text. One processing interface with several implementations should cover them.

Every entry appears in a chronological timeline.

## Data model sketch

Not settled. This is the shape to start from, not a schema to implement verbatim.

```sql
entries(
  id            -- time-sortable id (ULID or UUIDv7)
  occurred_at   -- when it happened
  recorded_at   -- when it entered the log
  thread        -- e.g. 'work:researchx'
  kind          -- voice | text | image | ...
  source        -- manual | ...
  body          -- text typed by the user, if any
  blob_hash     -- file, if any
  parent_id     -- this entry annotates or corrects another
  meta          -- JSON for anything not yet stable
)

blobs(hash, mime, bytes, duration)

derivations(id, entry_id, kind, model, created_at, content)
```

Points that matter more than the column list:

- **Two timestamps.** Something imported today may have happened yesterday.
- **Blobs are content-addressed.** The object key is derived from the file's hash, so a file is stored once and can be verified.
- **Corrections and annotations are new entries** with `parent_id`. Nothing is edited.
- **Threads are sticky in the UI**, not in the data: a new entry defaults to the thread of the previous one until the user changes it.
- **Derivations carry the model name.** When a better transcriber appears, generate a new derivation and show the newest; keep or drop the old one.
- **Immutability is enforced in the database**, not only by convention: no UPDATE/DELETE privilege on fact tables for the application role, plus a trigger as a second guard. Object Lock on the bucket is the equivalent for files and should be evaluated.

### Staying easy to change

The bucket of original files plus the minimal entry rows are the source of truth. Everything else can be rebuilt. That makes a model change a reprocessing job rather than a fragile data migration. Prefer expand-then-contract migrations: add the new shape, backfill, switch reads, remove the old shape later.

## Transcription

Start with `whisper-rs` (Rust bindings to whisper.cpp, an open speech-recognition model that runs locally) behind a `Transcriber` trait. It is a placeholder; an AI API is expected to replace it.

- Notes are in **Portuguese and English**, sometimes one, sometimes the other. Use a multilingual model and store the detected language with the transcript.
- Keep **segment timestamps** so a search hit can open the audio at the right second.
- Mixed languages inside one recording are a known weak spot.

## Search

First version: Postgres full-text search over typed text and the latest transcript, with a language-neutral, accent-insensitive configuration so both languages work in one index.

Later, when needed:

- **Cross-language search** through multilingual embeddings (pgvector). A query in English finds a note in Portuguese without translation.
- **An English index** by storing an English translation as one more derivation. Whisper can translate to English directly from audio.
- Hybrid ranking of keyword and semantic results.

A dedicated search engine is not needed at one person's scale (a few million rows over ten years).

## Timeline UI

The risk is a timeline that becomes unusable after a few weeks. Ideas to start from:

- **Three columns**, the standard macOS layout: threads and periods on the left, entries in the middle, detail on the right.
- **Group by day** with sticky headers. Within a day, consecutive entries on the same thread collapse into one expandable block.
- **Compact rows:** kind icon, time, first line of text or transcript, duration.
- **Jump in time** with a calendar that shows how dense each day is.
- **Old days collapsed** to a count and the threads touched. Later, a generated summary per day and week.
- **Search as the main way to navigate**, with filters for thread, kind and period.
- **Capture** from a button in the window, a menu bar item and a global shortcut.

## Testing

- **Backend:** unit tests plus integration tests on testcontainers (Postgres and an S3-compatible store), run on Linux runners. Coverage gate at 100%. Consider mutation testing to catch tests that assert nothing.
- **Mac app logic:** 100% on models, state and networking.
- **Mac app end to end:** XCUITest, Apple's own UI testing tool. Appium's macOS driver is a layer on top of it, so using it directly means fewer moving parts.
  - The CI runner cannot grant microphone permission. In test mode the app reads audio from a fixture.
  - macOS runners may not run Docker. Plan for the backend to run there as a native binary against a per-PR Neon branch.
  - macOS minutes on private repositories are billed at a multiple of Linux minutes. Keep these jobs path-filtered.
  - **Every run records video**, pass or fail, and CI attaches it to the PR. Two ways to get it, to be verified in this order: the recording Xcode stores in the test result bundle (known to work for iOS UI tests; unverified for macOS apps), or a screen recording of the runner started by the workflow (needs screen-recording permission on the runner; unverified). Use a short artifact retention, around 14 days, to stay within storage limits.

## Infrastructure

Terraform declares the Neon project and database, the B2 buckets and scoped application keys, the Hetzner machine and firewall, and writes the resulting credentials into GitHub Actions secrets so nobody copies keys by hand.

- The Neon provider is `neondatabase/neon`, official and in beta: pin the exact version and review the changelog before upgrading.
- Terraform state contains secrets. Store it in a private B2 bucket through the S3 backend. That bucket has to exist before the first apply.
- The backend is stateless: data is in Neon, files are in B2. Moving compute to another provider means rewriting only the compute part of the Terraform.
- Neon branches are useful for rehearsing migrations and for per-PR databases in end-to-end tests.

## Local toolchain

As of 2026-12-27 the owner's Mac has macOS 26.7.5, Xcode 27.3 (macOS 27.3 SDK, Swift 6.4), Rust 1.101 via Homebrew's `rustup`, Terraform 1.17, `sqlx-cli` 0.9 and Docker Desktop. The app must set its deployment target to macOS 26 so it runs on that machine. Pin the same Xcode major version in CI.

## Deliberately left out

| Left out | Why |
|---|---|
| Authentication | Single user; add when there is a second device or user |
| Offline capture | Avoids designing reconciliation now; the app requires a connection |
| End-to-end encryption | Decided against for now; it pushes search and processing to the device |
| Collectors (WhatsApp, Signal, Slack, email) | Later; work tools need employer authorisation |
| Android app | After the Mac app |
| Atlas for migrations | Its free tier does not manage extensions or triggers, which this project needs |

## Done by hand for now, to automate later

- **DNS record `om.devia.co`.** DNS for `devia.co` is served by Gandi. The owner creates the record pointing at the server by hand in Gandi's panel once the server exists (decided 2026-12-27, to move faster). To resolve later: manage it in Terraform with a Gandi personal access token restricted to `devia.co` and DNS records only. Declare that single record, never the whole zone, because the domain has live email (MX) records that must not be touched. Until then, give the server a stable address so the record does not need changing when the machine is replaced.

## Open questions

1. Scope of the first version of the Mac app: exactly which screens and flows.
2. Final project name.
3. Which transcription API replaces the placeholder, and when.
4. Whether to run transcription synchronously on upload or as a background job with status.
5. Whether to enable Object Lock on the blob bucket from the start.
6. GitHub Actions macOS minutes available to the organisation's plan.
