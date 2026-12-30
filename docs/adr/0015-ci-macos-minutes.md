# 0015. No paid CI minutes; measure macOS usage

Date: 2026-12-27
Status: accepted. The repository became public on 2026-12-30 and CI time is no longer rationed: see [0046](0046-the-repository-is-public.md). Partly superseded by [0056](0056-mac-tests-run-after-the-merge.md): the Mac job now runs on main after the merge.

## Context
The repository is private and the organisation is on GitHub's free plan. Included Actions minutes are limited and macOS runners consume them at a multiple of the Linux rate. ADR 0005 requires end-to-end tests on every PR that touches the Mac app.

## Decision
- No paid minutes for now.
- Every macOS job reports how long it took, so real usage is known before deciding anything else.
- macOS jobs are kept as short as possible: path filters, caching, and no work on macOS that can be done on Linux.

## Consequences
- If the included minutes run out, end-to-end tests stop running in CI until the next month. That is raised with the owner, not worked around by skipping tests.
- The alternatives kept in reserve are a self-hosted runner on the owner's Mac, paying with a spending limit, or making the repository public.
