# 0030. Keyword search: whole words, no accents, no index yet

Date: 2026-12-29
Status: accepted

## Context
The log holds notes in Portuguese and English, sometimes both in one note. `docs/design.md` asks for a first search over typed text and the newest transcript that works for both languages at once.

Postgres's language-aware search reduces words to a stem ("recordings" to "record"), which needs to know the language of each text and of each query. A wrong guess makes words unfindable.

## Decision
- **One language-neutral configuration**, `om_search`: words are kept whole and lower-cased, and accents are dropped (the `unaccent` extension). "gravacao" finds "gravação".
- **Every word typed must be present, and each may be the beginning of a longer word.** "transcri" finds "transcription" and "transcrição". This stands in for stemming without needing the language.
- **What is searched:** an entry's typed text and its newest transcript. Older transcripts and other derivations are not.
- **Where:** the timeline route takes the words, `GET /entries?q=`. Results are ordinary timeline pages, newest first, not ranked by relevance. The app has a search field above the timeline, and searches a moment after typing stops.
- **No index.** Each search reads the owner's entries. At one person's scale, a few thousand notes for years, that takes milliseconds.
- **Recording during a search** clears the search, so the new note is always shown.

## Consequences
- A word in the middle or end of another is not found ("cording" does not find "recording"), and neither are other forms that do not share a beginning ("went" for "go").
- What the transcriber misheard cannot be found by the right word. Search is only as good as the transcripts.
- Without an index, search slows down in proportion to the number of entries. The fix when it matters is a stored search column with a GIN index; the query is written so that only the database changes.
- No snippets or highlighting of what matched.
- The migration creates the `unaccent` extension, which the database's owner role must be allowed to do. On Neon it is.
- The app's end-to-end test searches the stand-in server, whose matching is a plain substring check. The real matching is tested with the backend, against Postgres.
