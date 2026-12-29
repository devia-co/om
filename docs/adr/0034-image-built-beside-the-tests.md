# 0034. The image is built beside the tests, and keeps its compiled libraries

Date: 2026-12-29
Status: accepted

## Context
A deploy took about 12 minutes, measured on 2026-12-29: 5 for the tests, 5 and a half to build the image, a minute and a half for the server to fetch and start it. The image was built only after the tests passed, and every build compiled Whisper and every other library from nothing.

## Decision
- **The image's recipe compiles in two steps**: the libraries, with an empty program in place of ours, then our code. Docker reuses the first step while `Cargo.toml`, `Cargo.lock` and what comes before them in the recipe stay the same.
- **CI keeps those steps between runs**, in a folder saved with GitHub's own cache action, under a key made from the recipe, the two Cargo files and the pinned Rust version.
- **The image is built while the tests run**, in its own job, and published under the commit's name only. The server looks for the name `main`. A last job, which needs both the tests and the image, gives the image that name and waits for the server to run it.

## Consequences
- An image of a commit whose tests fail does get published, under that commit's name. Nothing runs it: the name `main` moves only after the tests pass. Such images stay in the registry until cleaned up.
- A deploy is now bounded by the tests: about 5 minutes, plus the server's minute and a half. When a library changes, that one build is slow again.
- The kept steps are about 1 GB of the repository's 10 GB of cache; GitHub drops what has not been used for a week.
- The base images are named by tag. If one is republished under the same tag, the kept steps stop matching and every build is slow until the key changes; changing the recipe or a library refreshes it.
- Building the image is still not part of a pull request's checks: a broken recipe shows at deploy, where the server keeps the previous version.
