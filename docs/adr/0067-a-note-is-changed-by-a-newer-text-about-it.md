# 0067. A note is changed by a newer text about it

Date: 2027-01-01
Status: accepted

## Context

A note is now written in an editor (ADR 0066), and the owner wants om to be where he keeps his notes. A note that cannot be touched again after it is saved is not that: a list gets ticked, a paragraph gets rewritten for weeks.

Rule 1 stands: entries are never updated or deleted; a correction is a new entry pointing at the old one. Issue 109 first proposed that each save be a whole new note replacing the one before. That leaves the note with a different identity after every change, so everything that points at it (its scope, the notes about it, a search result kept open) would have to follow.

A scope already solved the same problem (ADR 0061): an entry is put in a scope by a later entry about it, and the newest one counts.

## Decision

- **A change is an entry of kind `edit`** whose `parent_id` is the note and whose `body` is the note's whole text from then on. Its `occurred_at` is when the change was made.
- **The newest change counts**, by when it was made and not by when it arrived. The server answers the note with that text as its `body`, and says when in `edited_at`. With no change, `body` is what was first written and `edited_at` is absent.
- **The note itself is not touched.** It keeps its identity, its moment and so its place in the timeline, its scope and the notes about it. What it said before is all still there, in the note and in its earlier changes: a history that costs nothing, and that nothing shows yet.
- **Changes are not rows** of the timeline and are not found by searching. A search finds the note by what it says now.
- **Only a note's text is changed**: an `edit` about a recording, a picture, a link or another change is refused (`unknown_parent`), as is one with no text (`empty_text`).
- No migration: `kind` is free text, and the rest is how entries are read.
- **In the core**, `change_note(id, words)` tells the server and, once taken, the note in the state says the new text. It is not kept for later when the server cannot be reached: the editor stays open with what was typed, and says so.

## Not decided here

- Showing what a note said before, or going back to it.
- Two devices changing the same note at once: the later change is the note, whole; nothing is merged.
- Saving while typing. A change is made when the person says so.
- Changing the words typed with a picture or a link.

## Consequences

- A note changed often leaves many entries behind. Each is the size of the note; at one person's pace that is nothing, and it is what rule 1 asks.
- The timeline's query reads one more thing per entry (the newest change), as it already does for the scope.
