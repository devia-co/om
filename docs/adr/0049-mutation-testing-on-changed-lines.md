# 0049. Mutation testing on the lines a pull request changes

Date: 2026-12-30
Status: accepted. Adds to [0037](0037-mutation-testing-on-demand-in-ci.md), which stays for the whole backend. Changed in part by [0068](0068-mutation-testing-runs-on-main.md): it runs on `main` after the merge, not on pull requests.

## Context
Coverage says a line ran, not that a test would notice if it were wrong. Mutation testing answers the second question (ADR 0031), but a whole run takes hours, so ADR 0037 made it something somebody has to ask for. Nothing made anybody ask, and it was only ever set up for the backend.

The owner does not read the code. The tests are how he knows it is right, so a gap in them should be found when the code is written, not weeks later.

## Decision
- **A workflow, `Mutation testing, changed lines`, on every pull request that changes `backend/src` or `core/src`.** It changes only the lines the pull request touches, one detail at a time, and runs that package's tests against each change.
- **The backend and the shared core, each on a machine of its own.** This is the first mutation testing the core gets.
- **A change no test notices fails the check**, and the summary names it. The assistant merges on green checks, so the gap is closed, or the change is shown to be one that cannot alter what the program does and is listed in that package's `.cargo/mutants.toml` with the reason.
- **`core/src/foreign.rs` is left out**: it is what Swift and Kotlin implement, and no Rust test can make their answers happen.
- **On main the workflow only compiles**, to keep the compiled libraries the pull requests start from.
- **Linux only, never on the owner's Mac**, as in ADR 0037.

## Consequences
- A pull request that changes many lines of Rust waits longer for this check than for the others: each change is a build and a run of the tests. The job stops after 90 minutes.
- Lines that nobody changes are never tested this way. The whole backend is still tested when asked (ADR 0037); the whole core has no such run yet.
- The Swift and Kotlin code is outside this: there is no mutation testing for it.
