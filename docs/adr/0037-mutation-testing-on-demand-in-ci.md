# 0037. Mutation testing runs in CI, when asked

Date: 2026-12-29
Status: accepted. Replaces the part of [0031](0031-mutation-testing.md) that says where it runs.

## Context
ADR 0031 had mutation testing run by hand, with a script, which in practice meant on the owner's Mac. A run takes hours and keeps Docker and the processor busy throughout; it disturbed the owner's work twice in one day, and once left a stuck copy of the server using a whole processor for two hours.

## Decision
- **A workflow, `Mutation testing`, that runs only when somebody asks**: the "Run workflow" button in the Actions tab, or `gh workflow run`. It takes an optional list of files; empty means the whole backend.
- **Four Linux machines side by side**, each taking a quarter of the changes. Each says in its summary what no test noticed, and keeps the full results for 14 days.
- **A run that finds a change no test noticed fails**, so the result is visible at a glance.
- **Not on the owner's Mac.** `backend/scripts/mutation-test.sh` stays for anyone who wants it on a machine of their own, but the assistant does not run it there.

## Consequences
- Nothing makes anybody ask, so gaps can still return between runs. Running it automatically on the lines a pull request changes remains in the plan.
- A whole run uses a few hundred of the organisation's free Linux minutes. Not something for every week.
- It does not block a merge.
