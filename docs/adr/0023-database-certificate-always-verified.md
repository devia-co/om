# 0023. The backend always verifies the database's certificate

Date: 2026-12-28
Status: accepted

## Context
The backend on Hetzner reaches the database at Neon across the internet. The first deploy (ADR 0022) gave it addresses ending in `sslmode=require`: the application's, written in Terraform, and the owner's, which Neon's Terraform provider hands over whole and Terraform never sees in the clear.

In `sqlx`, as in Postgres' own client, `require` encrypts the connection but accepts any certificate. Someone able to sit between the server and Neon could pose as the database and read or change everything, starting with the password. It was found by reading the library after the owner asked how the backend talks to Neon; no test had caught it, because tests use a local database without encryption.

## Decision
The rule lives in the program, not in the address. `db::connect_options` turns any address whose host is not this machine (`localhost`, `127.0.0.1`, `::1`) into `verify-full`: the certificate must be signed by a known authority and must name the host asked for. Every connection the backend makes goes through it: serving, migrating, enrolling and setting the application role's password.

The address in Terraform also says `sslmode=verify-full`, so the setting reads as what happens.

The authorities are the Mozilla list compiled into the program by `sqlx` (`tls-rustls-ring-webpki`), not the one installed in the image.

## Consequences
- An address cannot weaken this by mistake, including the owner's, which nobody writes by hand.
- A database on another machine without a valid public certificate cannot be used. A local or test database on this machine is unaffected.
- If Neon's certificate ever fails verification, the deploy's migration step fails, the server keeps the version it was running, and CI goes red.
- A new authority only becomes trusted by upgrading `sqlx`'s list of roots, which is a dependency upgrade.
- The file store was not affected: its client always verified certificates.
