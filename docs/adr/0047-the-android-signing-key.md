# 0047. The Android app is signed with a key of its own, made by Terraform

Date: 2026-12-30
Status: accepted

## Context
Android installs a build over an older one only when the same key signed both. Each CI run signed the app with a key it made for itself, so every new build had to be installed after removing the old one, which also throws away the session kept on the phone.

## Decision
- **Terraform makes the key** (`infra/signing.tf`): an RSA key and a certificate it signs for itself, which is what Android expects. Like the other secrets, it lives in the Terraform state, in the private bucket.
- **Terraform hands it to GitHub Actions** as two secrets, `ANDROID_SIGNING_KEY` and `ANDROID_SIGNING_CERTIFICATE`. This is the first use of the GitHub provider. It signs in with the token the `gh` command already holds for the account that drives the repository; `infra/tf` passes it on. No new credential is kept anywhere.
- **CI puts the two together** into a keystore for the length of one run, under a password made for that run, and the build signs with it. The run's summary says which certificate signed the app.
- **Without the secrets** the build signs with a throwaway key, as before: on a developer's machine, and for a pull request from a fork, which GitHub gives no secrets.

## Consequences
- From the first build signed this way, a new build installs over the old one and the phone stays signed in. Moving to it takes removing the app one last time.
- Whoever can change a workflow on a branch of this repository can use the key. That is the owner and the assistant.
- Losing the Terraform state loses the key, and the next key means removing the app once more. Nothing else depends on it while the app is not in a shop.
- The build that people install is still the debug kind. A release kind, smaller and not debuggable, is a later step.
