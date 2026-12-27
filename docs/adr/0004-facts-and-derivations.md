# 0004. Facts and derivations

Date: 2026-12-27
Status: accepted

## Context
The purpose of the system is a trustworthy record. Transcription and vision models will keep improving, and the data model is not settled.

## Decision
- Facts (entries and their files) are append-only. No update, no delete. A correction or annotation is a new entry referencing the original.
- Anything computed from a fact (transcript, description, diagram, embedding) is a derivation, stored separately with the model that produced it, and may be dropped and regenerated.
- Files are stored under a key derived from their content hash.

## Consequences
- Schema changes can usually be handled by reprocessing instead of migrating derived data.
- Immutability is enforced in the database (privileges and a trigger), not left to application code.
- Storage only grows. Deleting something for real, if ever needed, is an explicit, separate operation to be designed then.
