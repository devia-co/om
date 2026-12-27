#!/bin/bash
# Runs a command and adds how long it took to the GitHub job summary.
# Usage: ci-timed.sh "Label" command [arguments...]
# CI minutes on macOS are scarce (ADR 0015), so every step is measured.
set -uo pipefail

label="$1"
shift
start=$(date +%s)
"$@"
status=$?
echo "| $label | $(($(date +%s) - start)) s |" >>"${GITHUB_STEP_SUMMARY:-/dev/stdout}"
exit $status
