# 0055. Transcripts are in Portuguese or English, and silence has no words

Date: 2026-12-30
Status: accepted

## Context
The transcriber let the model choose among every language it knows. A voice note with no speech in it came back from production as one Korean word. With the smallest model, silence came back as "[BLANK_AUDIO]". Both are the model writing something where there is nothing to write.

## Decision
- **The language is the likelier of Portuguese and English**, which are the languages the owner's notes are said in. The model is asked how likely each language is, and only those two are compared.
- **A stretch the model itself takes for silence is left out** (its own "no speech" figure above 0.6, the threshold whisper.cpp uses). A recording with no speech has an empty transcript.

## Consequences
- A note said in a third language would be transcribed as if it were Portuguese or English, badly. Adding a language is one word in one list.
- Transcripts are derivations (rule 2): the ones already made stay as they are until they are made again.
- Tested with the smallest model on silence and on faint hiss. The model in production is larger and was not run on those; the first real quiet note there is the check.
