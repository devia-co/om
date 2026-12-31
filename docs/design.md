# Design notes

Status: written 2026-12-27 before any code as a starting point, and brought up to date on 2026-12-29, when the first version was built (steps 1 to 10 of the order of work below). It records the reasoning behind the first decisions, what was built, and the questions still open. When this document and an ADR disagree, the ADR wins. The short view of what is done and what comes next is in `README.md`.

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

## First version of the Mac app

One window, two columns: the timeline on the left, the selected entry on the right.

- **Timeline.** Entries grouped by day, newest first. Each row shows the kind, the time, the duration and the first line of the transcript, or "transcribing" or "transcription failed".
- **Detail.** Audio player, full transcript, detected language, the model that produced it, when it happened and when it was recorded.
- **Recording.** A Record button in the toolbar. While recording: elapsed time, input level, Stop and Cancel.
- **Sign-in.** A screen asking for the authenticator code, shown when the app has no valid session (ADR 0010, ADR 0019).
- **Exception states.** Empty timeline, server unreachable, microphone permission refused.

Flows:

1. **Record.** Record, Stop, upload; the entry appears at once as "transcribing" and the transcript replaces that without a reload.
2. **Cancel.** Discards the recording before upload. Nothing has become a fact yet.
3. **Failed upload.** The file is kept on disk and the app offers to try again. This is not an offline queue; it only avoids losing audio. The app generates the entry id, so retrying cannot create a duplicate.
4. **Open the app.** Loads the most recent days and fetches older ones on scroll.
5. **Read and listen.** Selecting an entry opens its detail.

Not in the first version: threads in the UI (the column exists and stays empty), menu bar item, global shortcut, images, calendar, corrections and annotations, settings. Search was added right after it (ADR 0030); images, annotations, the menu bar item and the global shortcut have been added since.

Built differently from the description above, as of 2026-12-29:

- The timeline is one list with the date on each row, not grouped by day. Older entries come with a "Load older entries" button, not on scroll.
- A recording the server refuses says why and can be discarded (ADR 0033). Nothing warns during recording that the 64 MB limit is near.

### Order of work

Each step is one pull request with green CI.

1. Skeleton and CI: minimal Rust project, minimal Xcode project, an end-to-end test that opens the window, path-filtered workflows, coverage gates.
2. Proof that end-to-end video works (ADR 0008), done on the empty window because it is the largest technical risk.
3. Terraform base: state bucket, Neon project, B2 buckets and scoped keys, GitHub Actions secrets.
4. Backend data: migrations, immutability by privileges and trigger, integration tests.
5. Backend API and sign-in: create an entry with audio, list the timeline, serve audio, TOTP sign-in.
6. Terraform compute and deploy: Hetzner machine, stable address, firewall, HTTPS, automatic deploy.
7. Backend transcription: `Transcriber` trait, `whisper-rs`, background jobs, measurement on the real machine.
8. App: sign-in, timeline and detail.
9. App: recording, test mode with a fixture, upload and retry.
10. Keyword search.
11. Mutation testing on the backend; bring this document up to date.

Steps 1 to 11 are done. The first mutation run found six gaps in 192 changes; five got tests and one cannot be noticed (ADR 0031).

Steps 6 and 7 were swapped on 2026-12-28: transcription has to be measured on the real machine, so the machine comes first.

The API is documented in `docs/api/openapi.json`, generated from the code and checked by the tests (ADR 0021). It is read as a page, `docs/api/index.html`, opened from the repository in a browser. The owner does not want the documentation public, so the server serves none of it (ADR 0024).

## Data model

The first migration, `backend/migrations/0001_facts_and_derivations.sql`, is the reference; it is commented and meant to be read. In short:

```sql
owners(id, created_at)                                  -- fact: who entries belong to
blobs(hash, mime, bytes, duration_ms, created_at)       -- fact: a stored file, named by its SHA-256
entries(id, owner_id, occurred_at, recorded_at, thread, kind, source,
        body, blob_hash, parent_id, meta)               -- fact
derivations(id, entry_id, kind, model, created_at, content, detail)   -- disposable
jobs(id, entry_id, kind, status, attempts, last_error, created_at, updated_at)  -- working state, ADR 0011
totp_credentials(owner_id, secret, created_at, last_used_step,
                 failed_attempts, locked_until)         -- working state, ADR 0019
sessions(id, owner_id, token_hash, created_at, last_used_at, revoked_at)  -- working state, ADR 0019
```

Points that matter more than the column list:

- **Two timestamps.** Something imported today may have happened yesterday.
- **Blobs are content-addressed.** The object key is derived from the file's hash, so a file is stored once and can be verified.
- **Corrections and annotations are new entries** with `parent_id`. Nothing is edited.
- **The client chooses the entry id** (a time-ordered UUID), so sending the same entry twice cannot create two.
- **Every entry has an owner**, although there is one person for now. Adding ownership later to tables that cannot be updated would be awkward.
- **Threads are sticky in the UI**, not in the data: a new entry defaults to the thread of the previous one until the user changes it. Threads have no UI in the first version.
- **Derivations carry the model name.** When a better transcriber appears, generate a new derivation and show the newest; keep or drop the old one. The searchable text is its own column; language and timed segments go in `detail`.
- **Immutability is enforced in the database**, by two guards. The application's role may only insert and read facts. A trigger refuses UPDATE, DELETE and TRUNCATE on facts for every role, the owner included. Removing something for real means the owner disabling that trigger on purpose. Object Lock on the bucket is the equivalent for files: the production bucket has the capability enabled with no retention yet (ADR 0013).
- **`kind`, `source` and job `kind` are free text**, checked only for being non-empty, so a new kind of entry does not need a migration. Job `status` is a fixed list.

### Signing in

Decided in ADR 0010 and ADR 0019. In short:

- The owner runs `om-backend enrol` once and scans the QR code it prints with an authenticator app. Running it again replaces the secret; that is what to do after losing the phone.
- The app sends the six digits to `POST /session` and gets a token, which it keeps in the Keychain and sends as `Authorization: Bearer <token>`.
- A session ends after 30 days without use, or on `DELETE /session`.
- Three wrong codes lock sign-in for a minute; each wrong code after that doubles the lock, up to a day (ADR 0043).

### The API

Every request except `GET /health` and `POST /session` needs a session. Decided in ADR 0019 and ADR 0020. The full description, with every field and every answer, is `docs/api/openapi.json` (ADR 0021).

| Request | Does |
|---|---|
| `GET /health` | says the service is up |
| `POST /session`, `GET /session`, `DELETE /session` | sign in with a code, check a session, sign out |
| `PUT /blobs/{sha256}` | stores a recording (FLAC) or a picture (JPEG, PNG, HEIC, WebP); refused if the contents do not match the hash or are not what the type says |
| `GET /blobs/{sha256}` | returns a file that one of the owner's entries uses |
| `POST /entries` | creates a `voice`, `image` or `text` entry, optionally annotating an earlier one; a voice entry gets its transcription queued (ADR 0035) |
| `GET /entries` | the timeline, newest first, in pages, each entry with its file, newest transcript and transcription state; with `q`, only the entries that match those words (ADR 0030) |

The app records, uploads the file, then creates the entry. Both requests can be repeated safely after a failure.

### Staying easy to change

The bucket of original files plus the minimal entry rows are the source of truth. Everything else can be rebuilt. That makes a model change a reprocessing job rather than a fragile data migration. Prefer expand-then-contract migrations: add the new shape, backfill, switch reads, remove the old shape later.

## Transcription

Start with `whisper-rs` (Rust bindings to whisper.cpp, an open speech-recognition model that runs locally) behind a `Transcriber` trait. It is a placeholder; an AI API is expected to replace it. The model is `medium`, quantised, chosen by measuring on the server: about four and a half minutes for a minute of audio (ADR 0026). Jobs are tried three times (ADR 0025).

- It runs as a **background job** (ADR 0011), on the cheapest Hetzner machine to begin with (ADR 0014). The model was chosen by measuring there (ADR 0026).
- The app records **FLAC mono** (ADR 0012); the backend decodes it for the transcriber.
- Notes are in **Portuguese and English**, sometimes one, sometimes the other. Use a multilingual model and store the detected language with the transcript.
- Keep **segment timestamps** so a search hit can open the audio at the right second.
- Mixed languages inside one recording are a known weak spot.

## Search

First version, built right after the first version of the app: Postgres full-text search over typed text and the latest transcript, with a language-neutral, accent-insensitive configuration so both languages work together. Built as `GET /entries?q=` and a search field in the app (ADR 0030).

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

- **Backend:** unit tests plus integration tests on testcontainers (Postgres and an S3-compatible store), run on Linux runners. Coverage gate at 100%. Mutation testing, run by hand, catches tests that assert nothing (ADR 0031).
- **Mac app logic:** 100% on models, state and networking.
- **Mac app end to end:** XCUITest, Apple's own UI testing tool. Appium's macOS driver is a layer on top of it, so using it directly means fewer moving parts.
  - The CI runner cannot grant microphone permission. In test mode the app reads audio from a fixture.
  - macOS runners do not run Docker, so the real backend cannot run there. The app is tested against a stand-in server started inside the test process (ADR 0028); the backend is tested on Linux. Nothing checks mechanically that the two agree: the first use against the real server is that check. Tests never write to Backblaze (ADR 0013).
  - macOS minutes on private repositories are billed at a multiple of Linux minutes, the organisation is on the free plan and no extra minutes are bought (ADR 0015). Keep these jobs path-filtered and report how long each one takes.
  - **Every run records video**, pass or fail, and CI attaches it to the PR. Two ways to get it, to be verified in this order: the recording Xcode stores in the test result bundle (known to work for iOS UI tests; unverified for macOS apps), or a screen recording of the runner started by the workflow (needs screen-recording permission on the runner; unverified). Use a short artifact retention, around 14 days, to stay within storage limits.

## Infrastructure

Terraform declares the Neon project and database, the B2 buckets and scoped application keys, the Hetzner machine and firewall, and writes the resulting credentials into GitHub Actions secrets so nobody copies keys by hand.

- The Neon provider is `neondatabase/neon`, official and in beta: pin the exact version and review the changelog before upgrading.
- Terraform state contains secrets. Store it in a private B2 bucket through the S3 backend. That bucket has to exist before the first apply.
- `terraform apply` runs from the owner's Mac; CI only validates (ADR 0017). The backend deploys on every merge to `main` (ADR 0014).
- The server is public at `https://om.devia.co` with automatic certificates, and every request is authenticated (ADR 0010). It keeps a stable address when the machine is replaced.
- The backend is stateless: data is in Neon, files are in B2. Moving compute to another provider means rewriting only the compute part of the Terraform.
- Neon branches are useful for rehearsing migrations and for per-PR databases in end-to-end tests.

What exists (created 2026-12-27 by `infra/`):

- Backblaze B2: `om-terraform-state` (Terraform's state), `om-blobs-prod` (Object Lock capability on, no retention) and `om-blobs-dev`. Two application keys, one per blob bucket. The production key can list, read and write, and cannot delete.
- Neon: project `om-log` in Frankfurt, Postgres 18, database `om`, role `om_owner` (ADR 0016). The application's role, `om_app`, is created by the first migration and not by Terraform (ADR 0018).
- Hetzner: one `cx23` machine in Falkenstein behind a firewall, with a primary IPv4 address that outlives the machine (ADR 0022). Caddy handles HTTPS; the backend runs as a container.
- GitHub: the backend's image, published by CI to the container registry (`ghcr.io/devia-co/om-backend`) and fetched by the server. No secrets are stored in GitHub Actions: nothing there reaches the server, Terraform's state, Backblaze or Neon.

Deleting for real stays possible on purpose. The application cannot delete: its database role and its storage key do not allow it. The owner can, with the administrator role and the master key. People will eventually have to be able to ask for their data to be removed, which is one reason the production bucket has no retention period.

CI does not produce a Terraform plan; it only checks formatting and validity, with no credentials. The plan is read on the owner's Mac before each apply (ADR 0017).

## Local toolchain

As of 2026-12-27 the owner's Mac has macOS 26.7.5, Xcode 27.3 (macOS 27.3 SDK, Swift 6.4), Rust 1.101 via Homebrew's `rustup`, Terraform 1.17, `sqlx-cli` 0.9 and Docker Desktop. Added since: `cmake` (builds Whisper, ADR 0026), `cargo-llvm-cov` (coverage) and `cargo-mutants` (mutation testing). The app must set its deployment target to macOS 26 so it runs on that machine. Pin the same Xcode major version in CI.

## Clients and the shared core

Decided on 2026-12-29 (ADRs 0039 and 0040). Everything a client does that is neither a screen nor a device lives in one Rust library, `core/`: the server's client, the entries, the queue of what is not yet sent, and the state behind the screens. Swift and Kotlin call it through code that UniFFI generates. The Android app is built on it from the start; the Mac app, whose logic is still in Swift (`OmCore`), moves onto it in steps.

The Android app exists first for photographs: from the phone's gallery, and taken in om, in which case the photograph is saved to the gallery like any other, so the owner's camera uploads keep working.

## Deliberately left out

| Left out | Why |
|---|---|
| Offline capture | Avoids designing reconciliation now; the app requires a connection |
| End-to-end encryption | Decided against for now; it pushes search and processing to the device |
| Collectors (WhatsApp, Signal, Slack, email) | Later |
| Atlas for migrations | Its free tier does not manage extensions or triggers, which this project needs |

## Done by hand for now, to automate later

- **DNS record `om.devia.co`.** DNS for `devia.co` is served by Gandi. The owner creates the record pointing at the server by hand in Gandi's panel once the server exists (decided 2026-12-27, to move faster). To resolve later: manage it in Terraform with a Gandi personal access token restricted to `devia.co` and DNS records only. Declare that single record, never the whole zone, because the domain has live email (MX) records that must not be touched. Until then, give the server a stable address so the record does not need changing when the machine is replaced.

## Where this is heading: a layer for writing, above the log

Notes from the owner, 31 December 2026. A direction, not a decision: nothing here is built or scheduled, and it is expected to grow a little at a time.

- **A simplified Notion inside om.** Documents the owner creates and edits in om itself. He needs this anyway: it is the layer for *making* things, above the append-only base. How a document that changes sits on facts that never do is not worked out (each edit a new fact, and the document what they add up to, is the obvious reading).
- **om is the source.** What the owner writes lives in om first. From there it can be *projected* into Notion, through Notion's MCP server with Claude Code running without a window, as the Mac already does to read pictures (ADR 0058).
- **Notion's format is its own**, so some of what can be edited in om will not carry over, and the other way round. Accepted.
- **Later, documents made by others.** Seen in om, with the owner's edits made in om and sent on to Notion.
- **The same shape is expected for Slack**: om as the place where the owner reads and writes, the other service as where it is projected.
- **Before any of that, smaller steps discussed the same day:** entries given a scope, with those of a chosen scope copied to the Mac's disk for other tools (in the plan); recording that he did something in Notion (a comment, an edit) as an entry in his day, possibly from a browser extension that only watches what he does there. The extension needs JavaScript, which the owner has not yet agreed to (rule 13).

## Where this is heading: what is made of a picture

Direction the owner set out on 31 December 2026. Only the first point is being built now; the rest is noted so that it is not lost.

- **The picture is what is looked at.** On coming back to an entry, the original is shown, as it is. A diagram drawn again from its description is not shown beside it: where the original is good, the second drawing adds nothing.
- **The description in words is the part that matters**, down to the colours. It is what search finds, and what stays when the original is a poor photograph.
- **Drawing it again is a check, not a view.** The diagram is drawn from the description and compared with the original, to confirm that the description is right. How the comparison is made (by eye, on request; or by a reader shown both) is not decided.
- **Later, simpler versions.** A drawing made from the description could show the same thing with less detail, in the colours of the original.
- **Later still, a style of om's own.** Diagrams come from many hands and tools, and each of those changes over time. Showing the quick version always in one familiar style would spare the effort of adapting to each author's. Not worth the time yet.
- **Describing every picture, not only diagrams**: a road map, a photograph. It would help search. It also means pictures of people and places are described in words and kept, which raises questions of personal data even in a log for one person, and needs care before it is relied on. Today every picture added is already sent to the reader and described; that is to be looked at again with this in mind.

## Open questions

1. Which transcription API replaces the placeholder, and when.
2. How the chosen Whisper model does on long recordings of the owner's voice. On the first short ones, in Portuguese and in English, he found the transcripts perfect (below).
3. The app and the real server are still not tested against each other automatically, and the microphone path cannot be (ADRs 0028 and 0029). A test holds the stand-in server and the app's client to the API description (ADR 0032), which covers shapes, not behaviour.
4. The bit depth a real recording ends up with (ADR 0029 chose 48 kHz and asks for 16 bits).
5. What to do with a recording the server refuses for good, such as one over 64 MiB (ADR 0029).

Answered on 2026-12-29 by the owner's first real recordings against `om.devia.co`: sign-in, the microphone, the upload and the transcription work together; Portuguese came out in European spelling, unlike the synthetic voice used to choose the model. Sound that is not speech gets invented text, which is how Whisper behaves.

Answered on 2026-12-29: an end-to-end run with nine tests takes about two and a half minutes of macOS runner time (ADR 0015).

Answered on 2026-12-27: scope of the first version (above), project name (ADR 0009), background transcription (ADR 0011), Object Lock (ADR 0013), session mechanism and enrolment (ADR 0019).
