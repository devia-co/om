# 0005. Testing and CI

Date: 2026-12-27
Status: accepted

## Context
The owner does not review code line by line. Agents should be able to work without supervision, which only works if CI is a reliable judge.

## Decision
- CI on GitHub Actions from the first commit that has code.
- Backend: 100% coverage gate; integration tests on testcontainers with real Postgres and an S3-compatible store.
- Mac app: 100% coverage on logic (models, state, networking). Views are covered by end-to-end tests.
- Mac app end-to-end tests use XCUITest and run on every PR that touches `apps/macos/`.
- Workflows are path-filtered.

## Consequences
- The app needs a test mode that replaces the microphone with a fixture, because CI cannot grant microphone permission.
- End-to-end jobs need a backend on a macOS runner; plan for a native binary against a per-PR Neon branch.
- A hard coverage gate invites tests that assert nothing. Mutation testing on the backend is the planned counterweight.
- Appium was considered for desktop end-to-end tests; its macOS driver wraps XCUITest, so XCUITest is used directly.
