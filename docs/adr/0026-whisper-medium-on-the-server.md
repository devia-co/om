# 0026. Whisper `medium`, quantised, transcribes on the server

Date: 2026-12-28
Status: accepted

## Context
The first transcriber is Whisper run locally by whisper.cpp, through the `whisper-rs` crate, behind the `Transcriber` trait (design notes, ADR 0011). ADR 0014 leaves the choice of model to a measurement on the real machine: a Hetzner `cx23`, 2 shared vCPU and 4 GB.

Measured there on 2026-12-28 with whisper.cpp's own program, two threads, its default settings (beam of 5, language detected), on two recordings of about 45 seconds, one Portuguese and one English:

| Model | File | Time per minute of audio | Peak memory | Result |
|---|---|---|---|---|
| `base` | 148 MB | about 25 s | 0.3 GB | wrong words in Portuguese |
| `small` | 488 MB | about 1 min 20 s | 0.9 GB | right words, one sentence dropped in each language |
| `large-v3-turbo-q5_0` | 574 MB | about 5 min 30 s | 0.9 GB | right words, one sentence dropped in each language |
| `medium-q5_0` | 539 MB | about 4 min 30 s | 1.3 GB | complete and correct in both |

Every model detected the language correctly. All wrote Portuguese with Brazilian spelling.

Limits of the measurement: the recordings were a synthetic voice reading prepared text, and there were only two. Real speech will do worse, and may rank the models differently.

## Decision
- The server transcribes with `ggml-medium-q5_0.bin`. Losing a sentence of a fact is worse than waiting for it: the note shows at once as "transcribing" (ADR 0011).
- The settings are the ones measured: beam of 5, two threads, language detected by the model.
- The backend decodes the FLAC recording itself (`claxon`), averages the channels into one and resamples to 16 kHz (`rubato`), which is what Whisper takes.
- The model is a file on disk, named by `OM_WHISPER_MODEL`. Without that setting the server starts, says transcription is off, and leaves recordings waiting. If the file cannot be loaded the server does not start.
- Each transcript records `whisper.cpp` and the model file's name.
- Whisper is C++, compiled as part of building the backend. That needs `cmake` and a C++ compiler on every machine that builds it: the owner's Mac, CI and the image's build stage. The image is compiled for named processor features (AVX2, FMA, F16C) instead of the build machine's own processor.
- Tests run the real program with the smallest model (`ggml-tiny-q5_1.bin`, 32 MB, fetched by `backend/scripts/fetch-test-model.sh` and checked against a fixed SHA-256). It is not kept in the repository.

## Consequences
- A note of one minute has its transcript four to five minutes later. While a transcription runs it uses both of the server's processors, so requests are slower.
- Memory is no constraint at this size; a long recording is held decoded in memory (about 4 MB a minute), well inside 4 GB.
- The choice is cheap to change: transcripts are derivations and carry the model's name, so a better model can redo them from the audio.
- Worth repeating with a real recording of the owner's voice.
- Getting the model file onto the server is a separate change to the infrastructure.
