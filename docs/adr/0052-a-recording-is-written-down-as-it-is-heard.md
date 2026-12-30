# 0052. A recording is written down as it is heard

Date: 2026-12-30
Status: accepted

## Context
A recording was held in memory until it was stopped. If the app was closed before that (by the system, by a crash, by the battery), everything said was lost, and the longer the note the more likely and the more costly. The log exists so that what is said is not lost.

## Decision
- **The shared core writes the samples to a file in the app's folder as the microphone hands them over**, next to a small description: the sample rate, when the recording started, and the entry it is about.
- **Stopped, cancelled or ended by signing out, the files are removed.** A stopped recording is by then kept as any other.
- **When the app next starts with a session, or someone signs in, files left there are a recording that was never stopped.** It is encoded as FLAC and joins what is waiting to be sent, dated when it was started. The files are removed as they are read, so it is found once.
- **Raw samples, not FLAC, are what is written**: a FLAC file is only whole once it is finished, and the point is a file that is usable however abruptly it ends. A minute is under 6 MB at 48 kHz.
- **If the disk refuses, the recording goes on in memory** as before.

It is in the core, so the Mac and Android apps both have it without a line of their own.

## Consequences
- A recovered recording waits with a "send" of its own, like anything kept from a previous run; it is not sent by itself.
- At most the last fraction of a second, still on its way from the microphone, is lost.
- The samples are on disk unencrypted while a recording is under way, in the app's own folder, as recordings waiting to be sent already are.
