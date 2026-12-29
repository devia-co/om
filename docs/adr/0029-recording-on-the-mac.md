# 0029. How the Mac app records, keeps and sends a voice note

Date: 2026-12-29
Status: accepted

## Context
The app now records voice notes, sends them to the server and plays them back (step 9). ADR 0012 fixed the format, FLAC with one channel, and left the sample rate and bit depth for this step. The end-to-end tests cannot be given a microphone (rule 7). A recording is a fact: once the person has pressed Stop it must not be lost because the network failed.

## Decision
- **Format.** 48 kHz, one channel, FLAC, asking the encoder for 16 bits. 48 kHz is what a Mac's microphone delivers, so nothing is resampled before being kept. Recording uses Apple's `AVAudioRecorder`; playback uses `AVAudioPlayer`.
- **Kept on disk first.** On Stop the file is moved into the app's own folder (`Application Support/Unsent`) together with a small note holding the entry's id and the time the recording began. Only then is it sent, and it is removed only after the server has confirmed the entry. The id is chosen by the app, and both requests can be repeated, so trying again cannot create a second entry.
- **Not a queue.** Nothing is sent by itself. A recording that did not get through is shown above the timeline with a "Try Again" button, also after the app is opened again.
- **When it happened.** An entry's `occurred_at` is the moment the recording began.
- **Test mode.** `OM_AUDIO=fixture` makes the app "record" a short spoken file that ships inside it (`Om/Fixtures/test-recording.flac`, 44 KB), play without sound, and keep unsent recordings in a temporary folder. `OM_AUDIO=refused` makes it behave as if the microphone had been refused. The end-to-end tests always set one of the two.
- **Split.** Everything that decides something (what is sent and when, what is kept, what is shown) lives in `OmCore` and is tested to 100% with a fake recorder and player and a real temporary folder. The pieces that touch hardware (`MicrophoneRecorder`, `SpeakerPlayer`) hold no decisions.

## Consequences
- **The microphone and the speakers are not covered by any automated test.** `MicrophoneRecorder` and `SpeakerPlayer` are checked only by using the app. What was checked without a microphone: macOS writes FLAC at 48 kHz mono and reads it back for playback.
- The bit depth of a real recording is not settled until one is made: writing FLAC by another route gave 24 bits unless 16-bit samples were handed over. Either is valid FLAC and the backend reads both. Check the first real recording.
- The server accepts files up to 64 MiB, roughly 20 to 40 minutes at this quality. A longer recording is refused and stays in the unsent list; there is no way yet to discard it from the app.
- The test file ships inside the app. It is small and holds nothing private.
- The app asks for the microphone the first time Record is pressed. Because the app is signed ad hoc, macOS may ask again after a new build.
- The detail view still does not show the detected language or when the entry reached the server, which `docs/design.md` lists.
