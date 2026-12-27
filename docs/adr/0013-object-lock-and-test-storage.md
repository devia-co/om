# 0013. Object Lock on the production bucket only; tests never touch Backblaze

Date: 2026-12-27
Status: accepted

## Context
Object Lock is the storage-level guard that matches database-enforced immutability (ADR 0004). Turned on with a retention period it also makes mistakes permanent, which is unwelcome while the system is young and in any bucket used for development.

## Decision
- The production blob bucket is created with the Object Lock capability enabled and **no default retention**. Nothing is locked yet; the option stays open.
- Development buckets have no Object Lock.
- Tests never write to Backblaze, locally or in CI. They use an S3-compatible store started for the test run.

## Consequences
- Turning on retention later is a configuration change, to be recorded in its own ADR.
- CI needs no Backblaze credentials for tests.
- End-to-end runs on macOS runners need an S3-compatible store that runs there without Docker.
