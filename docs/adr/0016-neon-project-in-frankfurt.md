# 0016. Neon project in Frankfurt, named om-log

Date: 2026-12-27
Status: accepted

## Context
A Neon project's region cannot be changed after it is created. The server will run at Hetzner in Germany and the files are at Backblaze in Amsterdam. The owner's Neon account already held an unrelated project called `om`, created by hand in 2025 in London and unused since.

## Decision
- Terraform creates a new project, `om-log`, in `aws-eu-central-1` (Frankfurt), on Postgres 18.
- The database is `om`, owned by the role `om_owner`, which runs migrations. The backend connects as a second role, `om_app`.
- The older `om` project is left alone. Terraform does not manage it; removing it is the owner's call.

## Consequences
- The project is called `om-log` and not `om` (ADR 0009) only to tell the two apart in Neon's console.
- Database passwords are not kept in Terraform's state: the provider hands them out only at the moment they are needed.
- On Neon's free plan the point-in-time history is 6 hours. That is the only database backup for now.
