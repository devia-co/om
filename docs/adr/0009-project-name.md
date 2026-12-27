# 0009. Project name: om

Date: 2026-12-27
Status: accepted

## Context
The repository started under the working name `personal-log`. Names end up in places that are hard or impossible to change later: bucket names, the app identifier, the server address.

## Decision
- The project is called **om**, from *omnipresente*. The repository is `devia-co/om`.
- New resources use the prefix `om`.
- The Mac app identifier is `co.devia.om`.
- The server answers at `om.devia.co`.

## Consequences
- The local folder, the Hetzner Cloud project and the Keychain entries keep the name `personal-log` for now. Renaming them is not worth the disruption yet.
- Anything that reads those three must use the old name; everything else uses `om`.
