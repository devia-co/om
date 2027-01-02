# 0069. Notes and documents are written and read in Cormorant

Date: 2027-01-02
Status: accepted

## Context

The owner asked for Cormorant, a serif typeface, where documents and notes are written (issue 139). Both are written and read in the editor's page (ADR 0066), which until now used each system's own sans-serif letter.

## Decision

- **The editor's page is set in Cormorant**, a little larger than before, since its letters are small for their size.
- **The page carries the font itself**: `core/src/editor_font.css` holds the Latin letters, upright and italic, in every weight from light to bold, as Google Fonts serves them (version 24). Nothing is fetched when a text is written, so it works with no network and tells nobody what is being read.
- The font is the Cormorant Project Authors', under the SIL Open Font License, kept beside it in `core/src/editor_font.LICENSE`.
- Code inside a text stays in the system's fixed-width letter.

## Consequences

- The page is about 100 kB larger. It is built once, inside the apps.
- Only Latin letters are carried: Greek or Cyrillic in a text fall back to the system's serif letter.
- The rows of the timeline and the rest of each app stay in the system's letter. Changing those means shipping the font in each app as well.
