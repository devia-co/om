# 0027. The server's files are copied in by Terraform; the server fetches the speech model

Date: 2026-12-28
Status: accepted. Changes how ADR 0022 puts files on the machine; the rest of ADR 0022 stands.

## Context
ADR 0022 wrote the server's own files (the update script, the services, Caddy's configuration) at first boot, through cloud-init. Hetzner can only change what cloud-init is given by destroying the machine, so editing a service file meant a new server. That was a limitation of the first design, found when transcription needed one more line in the backend's service.

Transcription (ADR 0026) also needs a 539 MB model file on the machine. It does not belong in the backend's image: every deploy would carry it, and the registry's free allowance for private images is small.

## Decision
**Files.** First boot now only installs packages and sets the SSH identity. The server's files are copied by the same Terraform step that already copies the settings over SSH (`terraform_data.server_settings`), and copied again whenever one of them changes. `user_data` is ignored after creation, so the machine is not replaced when the first-boot text changes; a new machine gets the current text.

**Model.** `om-update`, which already runs every minute, also makes sure the model is on disk: it downloads `ggml-medium-q5_0.bin` from the whisper.cpp repository on Hugging Face, checks it against a SHA-256 written in the script, and only then puts it in place. The backend's container sees the folder read-only.

**Turning transcription on.** The backend's service reads `/etc/om/whisper.env`, which starts empty. `om-update` writes the model's path into it once the model is on disk, and restarts the backend. The backend therefore never starts pointing at a file that is not there.

A failed download does not hold back a deploy: it is reported and tried again a minute later.

## Consequences
- Changing a server file is an `apply` that opens SSH for about a minute, not a new machine.
- After the files are copied the backend is restarted if it was running: a few seconds without answers.
- A change to Caddy's service or configuration is copied but Caddy is not restarted for it; that is done by hand with `infra/ssh` when needed, to avoid interrupting HTTPS on every unrelated change.
- The model comes from a third party at deploy time. The checksum fixes its contents; if Hugging Face is unreachable when a new machine is created, transcription stays off until it is back.
- Changing model is two lines in `om-update` and an `apply`. The old file stays on disk until removed by hand.
