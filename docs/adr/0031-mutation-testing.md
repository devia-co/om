# 0031. Mutation testing of the backend, run by hand

Date: 2026-12-29
Status: accepted. Where it runs is replaced by [0037](0037-mutation-testing-on-demand-in-ci.md).

## Context
The owner does not read the code; the tests are how correctness is established (rule 5). Coverage of 100% says that every line ran during the tests, not that a test would notice if the line were wrong. Mutation testing measures the second thing: a tool changes the code one detail at a time (a `>=` becomes `>`, a function returns a fixed value) and runs the tests against each change. A change the tests do not notice marks behaviour that nothing checks.

## Decision
- **Tool.** `cargo-mutants`, the usual one for Rust. The owner agreed to it (rule 13).
- **How it runs.** `backend/scripts/mutation-test.sh`, by hand, on a copy of the repository in a temporary folder. It is not part of CI for now: a full run takes hours, because every change means running all the tests, which start real databases.
- **When.** After a change to the backend that adds or reshapes logic, on the files touched (`--file`), and in full now and then.
- **A change no test can notice** because it does not alter what the program does is listed in `backend/.cargo/mutants.toml` with the reason. Anything else that is missed gets a test.

## First run, 2026-12-29
192 changes: 149 noticed by a test, 3 made the tests hang until their time limit (which also counts as noticed), 34 did not compile, and 6 were missed.

- Four were in the conversion of audio before transcription (`audio.rs`). The tests only checked that the loudness fell in a wide range, so audio at twice the volume, or upside down, passed. Fixed with a test that compares the result sample by sample with the file's own numbers.
- One was the conversion of Whisper's timings to milliseconds (`whisper.rs`), unnoticed because the test recording has a single piece that starts at zero. Fixed by giving the conversion its own function and test.
- One cannot be noticed: `patience: -1.0` asks whisper.cpp for its default, and the changed value is that default. Listed in the settings file.

## Consequences
- Nothing forces the run: a gap can come back between runs. Running it in CI only on the lines a pull request changes (`--in-diff`) would close that at a small cost, and is the natural next step.
- The Mac app's logic is not mutation tested. No comparable tool for Swift is in use here.
- Three of the changes are noticed only by a five-minute hang, in the loop that runs transcription jobs. Slow, but correct.
- The tests can be pointed at the speech model in another folder (`OM_TEST_MODELS`), which the copy needs.
