# 0001. Record architecture decisions

Date: 2026-12-27
Status: accepted

## Context
Most code here is written by AI agents across many sessions. A session does not remember why an earlier one chose something.

## Decision
Decisions that shape the system are written as ADRs in `docs/adr/`. An ADR is replaced by a newer one, never edited in substance.

## Consequences
Agents read the ADRs before proposing structural changes, and add one when they make such a change.
