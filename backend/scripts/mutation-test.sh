#!/bin/sh
# Mutation testing: changes the backend's code one detail at a time and runs
# the tests against each change. A change the tests do not notice ("missed")
# marks behaviour that nothing checks. See ADR 0031.
#
# Slow: about a minute and a half for each change, some hours for all of them.
# Needs `cargo-mutants` (`cargo install --locked cargo-mutants`), Docker
# running, and the test model (`scripts/fetch-test-model.sh`).
#
# Works on a copy of the repository in a temporary folder, because the tool
# rewrites source files while it runs. Results are printed at the end and
# kept in that folder.
#
# Arguments are passed on to `cargo mutants`. Examples:
#   scripts/mutation-test.sh                      everything
#   scripts/mutation-test.sh --file src/auth.rs   one file
#   scripts/mutation-test.sh --shard 0/2          the first half
# Heavy: hours of processor and Docker. The usual way to run mutation testing
# is the "Mutation testing" workflow, in CI, when asked (ADR 0037).
set -eu
cd "$(dirname "$0")/../.."

models="$PWD/backend/target/test-models"
copy="$(mktemp -d)"
echo "working copy and results: $copy"

# The backend's tests read files under docs/, so the whole repository is
# copied, without what is built or private.
rsync --archive \
    --exclude .git --exclude target --exclude .terraform --exclude apps --exclude infra \
    ./ "$copy/"

cd "$copy/backend"

# A change that makes the tests hang has them killed when their time is up,
# and a test killed that way cannot stop the server it started. One such
# server, stuck in a loop, kept a processor busy for hours. Stop whatever this
# run leaves behind, however it ends.
# Forcibly: the stuck one ignored a polite request to stop.
trap 'pkill -9 -f "$copy/backend/target/debug/om-backend" || true' EXIT

OM_TEST_MODELS="$models" cargo mutants --in-place --output "$copy" "$@"
