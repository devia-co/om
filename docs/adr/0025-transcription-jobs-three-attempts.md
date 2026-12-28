# 0025. A transcription job is tried three times, and a restart counts

Date: 2026-12-28
Status: accepted

## Context
ADR 0011 makes transcription a background job with a status, a count of attempts and the last error, and says a job that was running when the process stopped must be picked up again. It leaves open how often a job is retried and what a restart does to the count.

The first transcriber is a speech model running on a small machine. Its most likely serious failure is running out of memory on a long recording, which kills the whole process.

## Decision
- One worker, in the backend process, takes waiting jobs one at a time, oldest first. Taking a job and marking it as running is a single statement, so a second worker could be added later without two of them taking the same job.
- A job is tried at most three times. A failed try puts it back to waiting with the reason in `last_error`; the third failure marks it as failed.
- The transcript and the job's change to done are saved in one transaction.
- On start, jobs found running go back to waiting, or to failed if that was their third try. **Being interrupted counts as a try.** Otherwise a recording that makes the server run out of memory would be retried on every restart, for ever.
- The transcriber is given the recording exactly as uploaded. Decoding belongs to each transcriber, because an API takes the file while a local model wants samples.
- The transcript's text goes in `content`; the detected language and the timed segments go in `detail`.

## Consequences
- A deploy that lands while a recording is being transcribed uses up one of its three tries.
- A failed job stays failed until someone queues a new one for the entry. Nothing does that yet; the app will need a way to ask.
- Retries are immediate. A fault that lasts minutes, such as the file store being down, can use up all three tries. Waiting between tries can be added when it is seen to matter.
