# 0022. One machine behind Caddy; CI publishes an image and the server fetches it

Date: 2026-12-28
Status: accepted

## Context
ADR 0010 puts the backend on the internet at `https://om.devia.co` with certificates renewed automatically and an address that survives replacing the machine. ADR 0014 deploys on every merge to `main`. ADR 0017 gives CI the least that works: something that can ask the server to update itself, and nothing that reaches Terraform's state, the database or the files.

## Decision

**The machine.** One Hetzner Cloud `cx23` (2 shared vCPU, 4 GB) in Falkenstein, running Ubuntu 26.04. It costs the same as the smallest machine with 2 GB. Its IPv4 address is a Hetzner primary IP, a resource of its own that is kept when the machine is destroyed. A firewall lets in ports 80 and 443.

**HTTPS.** Caddy, run on the machine from its official image at a fixed version (Ubuntu's own package is years behind), obtains and renews the certificate from Let's Encrypt and passes requests to the backend, which listens only on the machine itself. The owner chose Caddy over nginx with certbot (two parts to wire together) and over doing it inside the backend (delicate code of our own, hard to test). The certificate and its key exist only on the machine.

**The backend** runs as a Docker container kept alive by systemd, as an ordinary user, with a read-only file system.

**Deploy.** On `main`, after the tests pass, CI builds the image and publishes it to GitHub's container registry. CI never connects to the server. Once a minute the server asks the registry whether the published image differs from the one running (`om-update`), and if so:

1. brings the schema up to date, as the database owner;
2. lets the application role sign in (`om-backend app-password`, ADR 0018);
3. restarts the service, checks `/health`, and goes back to the previous image if there is no answer.

An image that failed is not tried again. `/health` reports the commit the running build was made from, and CI waits until the server reports the commit it just published, so a deploy that did not take shows as a failed run.

The first version of this step had CI pipe the image to the server over SSH with a restricted key. The owner preferred the usual arrangement, in which CI publishes and servers fetch: no credential for the server is stored in GitHub and no port is open for deploys.

**SSH** is closed in the firewall. It is opened while Terraform creates or replaces the machine, because Terraform copies the settings in over SSH, and for the length of an `infra/ssh` session.

**Secrets.**
- Terraform generates the server's SSH identity, the administrator's key and the application role's database password.
- The server holds two settings files, copied in by Terraform. `app.env` is what the serving container gets: the application role and the storage key that cannot delete. `owner.env` has the database owner's address and is read only by `om-update`.
- The image is private, so the server signs in to the registry with a token that can read packages and nothing else. The owner makes it by hand on GitHub and keeps it in the Keychain (`github-packages-token-personal-log`).
- The owner's database address and the registry token reach Terraform as ephemeral values, so neither is written to its state.
- GitHub stores nothing for the deploy. CI publishes with the token GitHub gives every run.

**The owner's access.** `infra/ssh` opens SSH in the firewall, opens a shell on the server with the administrator's key (held by the SSH agent for a minute, never written to disk), and closes SSH again. `infra/enrol` runs the enrolment (ADR 0019) on the server, in the owner's terminal.

## Consequences
- Whoever can push to `main` can publish an image that the server will run with the application's settings: that is what automatic deploy means. Nothing in GitHub gives them the database owner's address or a way into the server.
- A program that takes over the serving container gets the application role and the no-delete storage key. Someone who becomes root on the machine also gets the database owner's address and the registry token.
- The registry token is made and renewed by hand. When it expires the server stops seeing new versions, and the next deploy's run fails after ten minutes.
- The machine's first-boot configuration, kept by Hetzner, contains the server's SSH identity. Containers are stopped from reading it.
- Each deploy compiles the backend from scratch in CI, some minutes of Linux time. Worth caching if it becomes a nuisance.
- Replacing the machine keeps the address and the SSH identity. The new machine fetches the published image by itself and asks for a new certificate.
- There is one machine: a deploy restarts the service, and requests in those few seconds fail.
- The DNS record is still made by hand (ADR 0010).
