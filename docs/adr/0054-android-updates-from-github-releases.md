# 0054. The Android app is updated from GitHub releases

Date: 2026-12-30
Status: accepted

## Context
Each new build of the Android app had to be found in a CI run, downloaded, unzipped and installed by hand. The owner wants his phone to update without that. A store would do it, but Google Play costs a developer account, identity checks and forms, and takes days before the first build can go through.

## Decision
- **Every build of `main` that passed its end-to-end tests is published as a GitHub release**, tagged `android-<build number>`, with the signed app as its one file.
- **The phone follows the releases with Obtainium**, an open-source app that watches a repository's releases, says when there is a newer one and installs it.
- **Build numbers rise with every CI run**, so that each release replaces the one before.
- Only builds signed with the app's own key (ADR 0047) are published. A release is made by the workflow's own short-lived token, with write access to the repository's contents in that one job.

## Consequences
- Installing asks for one touch of confirmation; it is not silent as a store's would be.
- The app file is public, as the repository is (ADR 0046). It is of no use without the owner's sign-in code.
- Releases accumulate, one per merge that touches the app. Old ones can be removed if they get in the way.
- Google Play stays possible later: the build numbers and the signing are what it would need too.
