# 0059. Mutation testing does not hold a merge

Date: 2026-12-31
Status: accepted. Changed in part by [0068](0068-mutation-testing-runs-on-main.md): it runs on `main` after the merge, not on pull requests.

Changes part of [0049](0049-mutation-testing-on-changed-lines.md): the check still runs on every pull request that changes the backend or the core, but a pull request no longer waits for it.

## Context
ADR 0049 runs mutation testing on the lines a pull request changes. On 30 December a change of ordinary size to the backend gave 56 changes to try, each needing the whole suite, and the job took an hour and seventeen minutes. Five pull requests stacked on one another each repeated it over the same lines. Everything else on them had been green for more than an hour. The job also ended as failed although no change went unnoticed: one change made the tests hang until they were stopped, which the tool reports with an exit code of its own.

The owner wants the work to move faster without dropping its guards, and had already decided the same for the Mac app's end-to-end tests (ADR 0056).

## Decision
- **A pull request is merged when every other check is green.** Mutation testing goes on running and its result is read when it ends.
- **A change it reports as not noticed by any test is fixed on `main` at once**, before other work on that part, with the missing test.
- **A change that makes the tests hang counts as noticed**, and no longer fails the job.

## Consequences
- A line that no test really checks can be on `main`, and deployed, for an hour or two before it is fixed. The tests and the 100% coverage gate have still passed.
- Stacked pull requests no longer wait on one another for it.
- Its result arrives after the merge, so somebody has to look: the assistant reads it for every pull request it merged.
