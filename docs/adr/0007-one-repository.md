# 0007. One repository

Date: 2026-12-27
Status: accepted

## Context
One person, several codebases (Rust backend, Swift app, Terraform, later Kotlin), mostly written by agents.

## Decision
Keep everything in one repository: `backend/`, `apps/macos/`, `infra/`, `docs/`.

## Consequences
- An API change and its client change land in one PR and are tested together.
- Agents see the whole system.
- CI must filter by path to avoid running everything on every change.
