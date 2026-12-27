# 0002. Stack and hosting

Date: 2026-12-27
Status: accepted

## Context
The first client is a macOS desktop app that must look like a standard Mac app. An Android app follows. The owner uses Android and a Mac. The backend stores small rows and large files, and runs CPU-heavy transcription for now.

## Decision
- macOS app: Swift and SwiftUI.
- Android app, later: Kotlin.
- Backend: Rust.
- Database: Postgres on Neon.
- Files: Backblaze B2 through its S3-compatible API.
- Compute: one small always-on Hetzner Cloud machine running the backend as a container.
- Infrastructure: Terraform, including GitHub Actions secrets.

## Consequences
- Two client codebases with no shared code. The contract between them and the backend is the API, covered by end-to-end tests.
- The local transcription model needs CPU and memory, which rules out short-lived functions for now. Once transcription moves to an API the backend becomes light and hosting can be revisited.
- The backend holds no state, so changing compute provider only touches the compute part of the Terraform.
- Hetzner was chosen over AWS, the alternative considered, for lower cost and fewer moving parts. The owner confirmed it on 2026-12-27 as the decision for now.
