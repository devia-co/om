# 0022. One machine behind Caddy; CI deploys by handing it an image over SSH

Date: 2026-12-28
Status: accepted

## Context
ADR 0010 puts the backend on the internet at `https://om.devia.co` with certificates renewed automatically and an address that survives replacing the machine. ADR 0014 deploys on every merge to `main`. ADR 0017 gives CI the least that works: something that can ask the server to update itself, and nothing that reaches Terraform's state, the database or the files.

## Decision

**The machine.** One Hetzner Cloud `cx23` (2 shared vCPU, 4 GB) in Falkenstein, running Ubuntu 26.04. It costs the same as the smallest machine with 2 GB. Its IPv4 address is a Hetzner primary IP, a resource of its own that is kept when the machine is destroyed. A firewall lets in ports 80, 443 and 22 only.

**HTTPS.** Caddy, installed on the machine, obtains and renews the certificate from Let's Encrypt and passes requests to the backend, which listens only on the machine itself. The owner chose Caddy over nginx with certbot (two parts to wire together) and over doing it inside the backend (delicate code of our own, hard to test). The certificate and its key exist only on the machine.

**The backend** runs as a Docker container kept alive by systemd, as an ordinary user, with a read-only file system.

**Deploy.** On `main`, after the tests pass, CI builds the image and pipes it over SSH to the server. The key CI holds is restricted on the server to one program, `om-deploy`, which:

1. loads the image;
2. brings the schema up to date, as the database owner;
3. lets the application role sign in (`om-backend app-password`, ADR 0018);
4. restarts the service, checks `/health`, and goes back to the previous image if there is no answer.

No image registry is involved, so there is no registry credential to keep.

**Secrets.**
- Terraform generates the server's SSH identity, the administrator's key, the deploy key and the application role's database password.
- The server holds two settings files, copied in by Terraform over SSH. `app.env` is what the serving container gets: the application role and the storage key that cannot delete. `owner.env` has the database owner's address and is read only by `om-deploy`.
- The owner's address is read from Neon as an ephemeral value, so it is not written to Terraform's state.
- GitHub holds the deploy key, the server's address and the server's SSH identity. CI checks that identity, so it will not hand an image to any other machine.

**The owner's access.** `infra/ssh` opens a shell on the server with the administrator's key, held by the SSH agent for a minute and never written to disk. `infra/enrol` runs the enrolment (ADR 0019) on the server, in the owner's terminal.

## Consequences
- Whoever can push to `main`, or steal the deploy key, can run a program of their choosing on the server with the application's settings: that is what automatic deploy means. They do not get the database owner's address or the administrator's key from GitHub.
- A program that takes over the serving container gets the application role and the no-delete storage key. Someone who becomes root on the machine also gets the database owner's address.
- Port 22 is open to the internet, because GitHub's runners have no fixed addresses. Only keys are accepted.
- The machine's first-boot configuration, kept by Hetzner, contains the server's SSH identity. Containers are stopped from reading it.
- Each deploy compiles the backend from scratch in CI, some minutes of Linux time. Worth caching if it becomes a nuisance.
- Replacing the machine keeps the address and the SSH identity. The new machine has no image until the next deploy (the "Run workflow" button on the Backend workflow deploys `main` again) and asks for a new certificate.
- There is one machine: a deploy restarts the service, and requests in those few seconds fail.
- The DNS record is still made by hand (ADR 0010).
