# Architecture decision records

One file per decision, numbered, never renumbered.

- **Status** is one of: `proposed`, `accepted`, `superseded by NNNN`. When only part of a decision is replaced, the status says which part.
- A decision is not rewritten after it is accepted. To change it, write a new ADR and mark the old one `superseded by NNNN`.
- Keep each ADR short: context, decision, consequences.

| # | Title | Status |
|---|---|---|
| 0001 | Record architecture decisions | accepted |
| 0002 | Stack and hosting | accepted |
| 0003 | Database access and migrations | accepted |
| 0004 | Facts and derivations | accepted |
| 0005 | Testing and CI | accepted |
| 0006 | No authentication, offline mode or end-to-end encryption yet | accepted; authentication part superseded by 0010 |
| 0007 | One repository | accepted |
| 0008 | End-to-end tests always record video | accepted |
| 0009 | Project name: om | accepted |
| 0010 | Authentication with an authenticator app, public HTTPS endpoint | accepted; details in 0019 |
| 0011 | Transcription runs as a background job | accepted |
| 0012 | Voice notes are recorded as FLAC mono | accepted |
| 0013 | Object Lock on the production bucket only; tests never touch Backblaze | accepted |
| 0014 | Apply from the owner's Mac, deploy on merge, cheapest machine | accepted; plan in CI superseded by 0017 |
| 0015 | No paid CI minutes; measure macOS usage | accepted |
| 0016 | Neon project in Frankfurt, named om-log | accepted |
| 0017 | CI validates Terraform but does not plan | accepted |
| 0018 | The application's database role is created in SQL | accepted |
| 0019 | Sign-in: enrolment by command, 30-day sessions, lockout | accepted |
| 0020 | Files are uploaded by hash, then referenced by entries | accepted |
| 0021 | The API is described with OpenAPI, generated from the code | accepted |
| 0022 | One machine behind Caddy; CI publishes an image and the server fetches it | accepted |
| 0023 | The backend always verifies the database's certificate | accepted |
| 0024 | The API is read as a local page drawn by Scalar; nothing is served | accepted |
| 0025 | A transcription job is tried three times, and a restart counts | accepted |
| 0026 | Whisper `medium`, quantised, transcribes on the server | accepted |
| 0027 | The server's files are copied in by Terraform; the server fetches the speech model | accepted |
| 0028 | The Mac app is tested end to end against a stand-in server, and its API client is written by hand | accepted |
| 0029 | How the Mac app records, keeps and sends a voice note | accepted |
| 0030 | Keyword search: whole words, no accents, no index yet | accepted |
| 0031 | Mutation testing of the backend, run by hand | accepted |
| 0032 | The stand-in server is checked against the API description | accepted |
| 0033 | An unsent recording says why, and can be discarded | accepted |
| 0034 | The image is built beside the tests, and keeps its compiled libraries | accepted |
| 0035 | Pictures, typed text and annotations in the server | accepted |
| 0036 | Pictures in the Mac app | accepted |
| 0037 | Mutation testing runs in CI, when asked | accepted |
| 0038 | Typed notes and annotations in the Mac app | accepted |
| 0039 | A core in Rust, shared by every client | accepted |
| 0040 | The Android app | accepted |
| 0041 | The Android app's end-to-end tests run against the real server | accepted |
| 0042 | The core keeps and sends what a person adds; photographs on Android | accepted |
| 0043 | Three wrong codes cost a minute, not an hour | accepted |
| 0044 | The core makes the recording; voice notes on Android | accepted |
| 0045 | Android: an entry by itself, to hear it and to add notes about it | accepted |
| 0046 | The repository is public | accepted |
| 0047 | The Android app is signed with a key of its own, made by Terraform | accepted |
| 0048 | How the Mac app is built on the shared core, and the order it moves in | accepted |
| 0049 | Mutation testing runs on the lines each pull request changes, for the backend and the core | accepted |
| 0050 | The Android app people install is a release build, and the end-to-end tests run against it | accepted |
| 0051 | On Android, a voice note goes on with om off the screen, kept alive by a foreground service | accepted |
| 0052 | A recording is written down as it is heard, and found again if the app was closed meanwhile | accepted |
| 0053 | What is captured is looked at, or listened to, before it is added to the log | accepted |
| 0054 | The Android app is updated from GitHub releases, followed on the phone with Obtainium | accepted |
| 0055 | Transcripts are in Portuguese or English, and a recording without speech has no words | accepted |
| 0056 | The Mac app's tests run on main after the merge, not on the pull request | accepted |
| 0057 | What a picture shows is kept as prose and as data, with positions; no diagram language is stored | accepted |
| 0058 | Pictures are read by the Mac app, with Claude Code under the owner's sign-in; the server only keeps the queue and the result | accepted |
| 0059 | Mutation testing does not hold a merge; what it finds is fixed on main | accepted |
| 0060 | A diagram is drawn on white paper, with words sized to fit where they were | accepted |
| 0061 | An entry is put in a scope by a mark; the Mac copies one scope to disk | accepted |
| 0062 | A picture is described only when the owner asks; the picture itself is what is shown | accepted |
| 0063 | A description of a diagram is checked by drawing it and comparing the drawing with the picture | accepted |
| 0064 | The Android end-to-end tests run in an unshrunk build; the shrunk one is opened | accepted |
| 0065 | A link is an entry; a note can be about a stretch of what it annotates | accepted |
| 0066 | A note is written in an editor, as Markdown, in a page of the core's | accepted |
| 0067 | A document is text that changes, started as an entry | accepted |
| 0068 | Mutation testing of changed lines runs on main, after the merge | accepted |
| 0069 | Notes and documents are written and read in Cormorant | accepted |
| 0070 | The widths of a table's columns are kept in the text | accepted |
