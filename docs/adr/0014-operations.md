# 0014. Apply from the owner's Mac, deploy on merge, cheapest machine

Date: 2026-12-27
Status: accepted; the part about CI producing a plan is superseded by [0017](0017-no-terraform-plan-in-ci.md)

## Context
One person operates the system. The bootstrap credentials live in the owner's Keychain.

## Decision
- `terraform apply` is run from the owner's Mac. CI validates the configuration and produces a plan; it never applies.
- The backend is deployed automatically on every merge to `main`.
- Compute starts on the cheapest Hetzner Cloud machine and is resized when measurements say so.

## Consequences
- CI needs read access for planning but no credentials able to change infrastructure.
- The cheapest machine limits which transcription model fits in memory and how fast it runs. Background jobs (ADR 0011) make slowness tolerable; the model is chosen by measuring on that machine.
- A merge to `main` reaches production without a manual step, so `main` must always be deployable and migrations must be safe to run automatically.
