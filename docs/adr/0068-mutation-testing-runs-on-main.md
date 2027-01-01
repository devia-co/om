# 0068. Mutation testing of changed lines runs on main, after the merge

Date: 2027-01-01
Status: accepted

Changes part of [0049](0049-mutation-testing-on-changed-lines.md) and of [0059](0059-mutation-testing-does-not-hold-a-merge.md): the check no longer runs on pull requests at all.

## Context

Since ADR 0059 a pull request does not wait for mutation testing, but the check still ran on each one: half an hour to an hour of a red or pending mark beside checks that were green in minutes, repeated at every push. The owner found it made iterating slow, and asked for it to run on `main` only.

## Decision

- **It runs on `main`, after each merge** that changes `backend/src` or `core/src`, on the lines that merge changed (from where `main` was before it).
- **Pull requests do not run it.**
- **What it finds is fixed on `main` at once**, with the missing test, as ADR 0059 already says. The assistant reads the result of every merge.
- A later merge does not stop an earlier one's run: each is about its own lines.

## Consequences

- A pull request shows only the checks it waits for.
- A gap in the tests is found after the merge, never before. The tests and the 100% coverage gate have still passed.
- The run on `main` no longer compiles the tests just for pull requests to start from.
