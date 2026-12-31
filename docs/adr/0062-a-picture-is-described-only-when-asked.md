# 0062. A picture is described only when the owner asks, and the picture itself is what is shown

Date: 2026-12-31
Status: accepted

## Context
Until now every picture added was shown to a reader and described in words (ADR 0058), and a diagram was drawn again from that description and shown under the picture (ADR 0060).

Two things came of using it:

- Some pictures should not be described at all. A description of a photograph says who and what is in it, in words that are kept and searched. Whether that is wanted depends on the picture, and only the owner can say.
- Where the original is a good drawing, the one drawn again adds nothing beside it. What matters is the description in words; the drawing is a way to check that description.

## Decision
- **The owner chooses when adding a picture**: add it, or add it and have it described. Adding without describing is the default action.
- **A picture added without being described is shown to no reader.** The server queues nothing for it (`"read": false` on the new entry). It can be described later, on request, picture by picture.
- **The picture is what is looked at.** Under it come the description in words and what the reader was unsure of.
- **The diagram drawn from the description is shown only on request**, to compare with the picture and so check the description.

## Consequences
- Pictures added before this were all described; nothing changes for them.
- A picture not described is not found by what it shows, only by words typed about it.
- Checking a description is done by eye. Having a reader compare the two pictures is not decided.
- This replaces, in ADR 0060, showing the drawing under the picture; how it is drawn stands.
