# 0046. The repository is public

Date: 2026-12-30
Status: accepted. Replaces the reason behind [0015](0015-ci-macos-minutes.md).

## Context
On the free plan a private repository gets a small monthly amount of Actions time, and macOS runners use it up at a multiple of the Linux rate. Three days of work used all of December's. Standard runners are free for public repositories, macOS included.

Before the change the whole history, the text of every pull request and the logs of every CI run were searched for keys, tokens, passwords and production addresses. None were found. CI holds no credentials of the project's: the workflows use only the token GitHub makes for each run (ADR 0017).

## Decision
The owner made `devia-co/om` public on 2026-12-30.

- **Nothing secret goes in the repository, a pull request, or a CI log**, as before; now anyone can read all three. That includes the server's address and the database's identifiers.
- **CI time is no longer rationed.** Path filters stay, because a run that can learn nothing is still waste, and because they keep pull requests quick.
- **The backend's image stays private** in GitHub's registry; its visibility is set apart from the repository's.

## Consequences
- The code, the decisions, the end-to-end videos and the test builds of the apps can be read and downloaded by anyone. The data cannot: it is on the server, behind sign-in.
- Strangers can open pull requests. Their workflows get no secrets, and GitHub asks the owner before running them for a first-time contributor.
- Rules that protect `main` are now available on the free plan. None are set yet.
