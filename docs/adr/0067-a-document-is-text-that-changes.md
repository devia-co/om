# 0067. A document is text that changes, started as an entry

Date: 2027-01-01
Status: accepted

## Context

A note is short and, once taken, is not edited: the owner decided so (issue 109). He also wants somewhere to write at length and come back to: a document, with headings, lists, numbering and tables (issue 130). He said plainly that a document is not immutable, and that the app need not go out of its way to say so.

Everything else in om is a fact that is never changed (rule 1). Scopes, for instance, are marks added beside an entry. Doing the same for a document, a new entry for each save, would keep the rule, but a document saves itself every time the typing stops: hundreds of whole copies a day of a text that is being worked on, none of which could ever be removed.

## Decision

- **A document is an entry of kind `document`.** The entry is the fact that the document was started, and when; it is created like any other, never changes, and is where the document sits in the timeline. So scopes, notes about it and everything else that hangs from an entry work unchanged.
- **What it says is kept apart, and is replaced.** A table of its own, `documents`, holds the Markdown and when it was last changed. `PUT /entries/{id}/document` replaces the text. This is the one place where the server changes what is stored, and rule 1 stays as it is for entries and files.
- **The later save is what it says.** Nothing is merged between two devices. One owner, rarely writing in two places at once.
- **What it said before is kept, quietly, at most once a day.** The first change of a day puts the text as it was in `document_versions`; the application can add to that table and neither change nor remove from it. A document saves itself without asking, so a mistake, or an old copy open elsewhere saving over a newer one, would otherwise lose text for good. Nothing shows these copies yet.
- **An entry says what its document says now.** In the timeline and in search the document's current text is the entry's `body`, with `changed_at`. Search finds what it says, not what it said.
- **In the apps** (which follow): it saves itself a moment after the typing stops; its title is its first words, `(untitled)` while there are none; buttons over the text ask the editor of ADR 0066 for headings, lists, numbering, bold and tables.

## Consequences

- Rule 1 has a stated exception, and a narrow one: the text of a document. A document is the owner's writing in progress, not a record of something that happened.
- The copy of a scope on disk will write a document as one `.md` file that follows it.
- If history is wanted on screen later, the copies are there from the first day.
- `editor_milkdown.js` is put together with the commands for headings, lists, bold and tables exposed, at the same versions as in ADR 0066.
