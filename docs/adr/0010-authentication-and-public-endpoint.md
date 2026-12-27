# 0010. Authentication with an authenticator app, public HTTPS endpoint

Date: 2026-12-27
Status: accepted

## Context
ADR 0006 deferred authentication and, as a consequence, required the backend to be unreachable from the internet. The two ways to do that were a private network (one more service to run on every device) or a firewall rule tied to an IP address that changes. The owner prefers to sign in.

## Decision
- The backend is reachable from the internet at `https://om.devia.co`, with certificates obtained and renewed automatically.
- Every request except sign-in must be authenticated, from the first deployed version.
- Sign-in uses time-based one-time codes (TOTP), the six-digit codes produced by an authenticator app. There is one user.
- The server has a stable public address that survives replacing the machine.
- The DNS record is created by hand at Gandi for now (see `docs/design.md`).

This supersedes the authentication part of [ADR 0006](0006-deferred-auth-offline-e2ee.md). Its decisions on offline mode and end-to-end encryption stand.

## Consequences
- A six-digit code can be guessed by brute force, so sign-in attempts must be rate limited and a code must not be accepted twice.
- A code is typed once per device; after that the app holds a session credential in the Keychain. The exact session mechanism and the enrolment of the authenticator are designed when the feature is built, and recorded then.
- End-to-end tests need a way to sign in without a human: the test environment uses a known TOTP secret and computes the code.
- The TOTP secret is one more secret for Terraform to generate and place.
