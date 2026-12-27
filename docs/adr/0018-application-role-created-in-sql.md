# 0018. The application's database role is created in SQL

Date: 2026-12-27
Status: accepted

## Context
ADR 0004 enforces immutability in the database: the role the backend connects as may add facts but not change or delete them. Step 3 created that role, `om_app`, through Terraform and Neon's API.

A role created through Neon's console or API is made a member of `neon_superuser`. That membership lets it write to every table whatever the grants say, create roles and bypass row security, and the project owner role cannot take it away. With such a role the privilege guard would have been in name only, leaving the trigger as the single guard.

## Decision
- `om_app` is created by the first migration, in plain SQL. A role created that way has no privileges beyond what the migration grants.
- Terraform no longer declares the role.
- The migration refuses to run if it finds an `om_app` with more power than intended (superuser, able to create roles or databases, able to bypass row security, or able to write to all tables), however that role came to exist.
- The role is created unable to log in. Its password is set outside migrations, so that no secret is stored in them. How the server receives it is decided with the deploy (step 7).

This refines [ADR 0016](0016-neon-project-in-frankfurt.md), which named the two roles without saying how the second is created.

## Consequences
- Checked on a throwaway branch of the real Neon project: as `om_app`, UPDATE, DELETE and TRUNCATE on `entries` are refused for lack of privilege, as is disabling the trigger; as the owner they are refused by the trigger.
- Neon does not know the role's password, so the connection string for `om_app` cannot be read from Neon's API or console. It has to be assembled from the host and the password we set.
- The owner role `om_owner` stays a member of `neon_superuser`. It is used for migrations only.
