# 0017. CI validates Terraform but does not plan

Date: 2026-12-27
Status: accepted

## Context
ADR 0014 said CI would validate the Terraform configuration and produce a plan, while holding no credentials able to change infrastructure. Those two cannot both hold here:

- A plan has to read Terraform's state, and the state contains secrets: the production storage key today, more later.
- A plan has to call Neon, and Neon has no read-only API keys.

So a plan in CI means production credentials stored in GitHub, reachable through a changed workflow, a compromised dependency or a compromised account. Today nothing stored in GitHub gives access to the owner's files or database.

## Decision
- CI checks that the Terraform configuration is correctly formatted and valid. It holds no infrastructure credentials and does not plan.
- The plan is run on the owner's Mac before every apply, and its summary (what would be added, changed and destroyed) is reported to the owner before applying.

This supersedes the part of [ADR 0014](0014-operations.md) that has CI produce a plan. The rest of ADR 0014 stands.

## Consequences
- A pull request that changes `infra/` does not show, in the pull request, what would change.
- A change made by hand in a provider's console goes unnoticed until the next plan on the owner's Mac.
- Automatic deploy (ADR 0014) will need CI to reach the server. It gets the least that works: a credential that can only ask the server to update itself, with no access to Terraform's state, Backblaze or Neon.
- Worth revisiting if more than one person operates the system.
