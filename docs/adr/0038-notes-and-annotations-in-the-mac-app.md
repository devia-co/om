# 0038. Typed notes and annotations in the Mac app

Date: 2026-12-29
Status: accepted

## Context
The server takes typed text and annotations (ADR 0035). The second use case in `docs/design.md` is a picture with an annotation by text or by voice; the app could add pictures (ADR 0036) but not say anything about them.

## Decision
- **Under every entry, "Notes about this"**: what has been written or said about it, oldest first, a field to type another, and a button to record one. Any entry can be annotated, not only pictures: the model makes no difference between them.
- **An annotation is also a row of its own in the timeline**, marked as being about another entry, with a way back to that entry. It is a fact with its own time, and the timeline hides no facts.
- **Adding an annotation leaves the entry it is about on screen**, where the new note appears under it.
- **A spoken annotation is an ordinary recording that knows what it is about.** It is kept on disk and sent like any other, and remembers its entry if sending fails or the app is closed.
- **Typed text is sent at once and not kept on disk.** If sending fails, the words stay in the field with the reason, and trying again sends the very same entry, so a lost answer cannot make two notes.
- **A typed note about nothing else** is written from the toolbar.

## Consequences
- "Notes about this" shows only annotations among the entries already loaded. An old entry's annotations can be missing until older pages are loaded; the server has no way yet to ask for the annotations of one entry.
- Text typed while the app is closed abruptly is lost, unlike a recording.
- A picture still cannot be given text at the moment it is added, though the server allows it. A note right after does the same job.
