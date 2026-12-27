# 0006. No authentication, offline mode or end-to-end encryption yet

Date: 2026-12-27
Status: accepted; the authentication part is superseded by [0010](0010-authentication-and-public-endpoint.md)

## Context
There is one user and one device. Each of these features adds design work that is not needed to prove the product is useful.

## Decision
- No authentication for now.
- The app requires a network connection; no local queue or reconciliation.
- No end-to-end encryption. Data is protected in transit and by the providers' encryption at rest.

## Consequences
- The backend must not be reachable by anyone else while it has no authentication. Restrict it at the network level until authentication exists.
- Search and processing can run on the server without restriction.
- Adding offline capture later means designing sync; append-only entries with client-generated ids keep that tractable.
