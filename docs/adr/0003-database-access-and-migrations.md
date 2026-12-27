# 0003. Database access and migrations

Date: 2026-12-27
Status: accepted

## Context
The owner wants something well established and easy to understand. He reads SQL; he does not know Rust. The data model is expected to change.

## Decision
Use `sqlx` with hand-written SQL checked at compile time, and `sqlx migrate` with numbered plain-SQL migration files.

## Consequences
- Queries are readable as SQL, with no ORM layer to learn.
- Compile-time checking needs a database, or the offline query cache, available at build time. CI must provide one.
- Atlas was considered and set aside: its free tier does not manage extensions or triggers, both needed here. Migrations being plain SQL keeps a later move possible.
