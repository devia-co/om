# 0035. Pictures, typed text and annotations in the server

Date: 2026-12-29
Status: accepted

## Context
The second use case in `docs/design.md` is a picture with an annotation by text or by voice. The server took only voice entries. The tables already allowed more (a `kind`, a `body`, a file, a `parent_id`), so nothing in the database changes.

## Decision
- **Three kinds of entry.** `voice` as before. `image`: a picture stored beforehand, with or without text typed at the same moment (`body`). `text`: typed text alone.
- **An annotation is an entry with a `parent_id`**, of any kind: text typed about a picture, or a voice note about it, which is transcribed like any recording. Rule 1 holds: the picture is never changed, and an annotation is a fact of its own with its own time.
- **Text typed together with a picture lives on the picture's entry.** "At 14:03 I uploaded this photo and wrote X" is one fact. Text added later is an annotation.
- **Pictures are JPEG, PNG, HEIC or WebP**, up to the same 64 MiB as recordings. The server checks that a file begins as its type says, and nothing more: it does not open the picture, read its size or its camera data.
- **The timeline returns every entry, annotations included**, each with its `parent_id`. Grouping an annotation under its picture is for the app to do.
- **Search already covers typed text**, since ADR 0030 indexes `body` with the transcript.
- **Sending the same entry again** now also means the same text and the same parent; an id reused with other text is refused.

## Consequences
- No vision model yet: a picture has no description and is found only by what was typed or said about it. Reading text from pictures, and diagrams, come with the third use case.
- The time a photograph was taken is whatever the client sends as `occurred_at`; the server does not read it from the file.
- A picture's camera data (place, device) stays inside the file as uploaded. Nothing strips it and nothing shows it.
- An app that knows only voice entries will show pictures badly. No such entry exists until the app can create them.
- No thumbnails: a client fetches the whole file to show a picture.
