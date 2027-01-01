# 0066. A note is written in an editor, as Markdown, in a page of the core's

Date: 2027-01-01
Status: accepted

## Context

A written note was one small field: enough for a sentence. The owner wants om to be where he takes notes (issue 109), which means headings, lists, tables and more than a line, written as they will look.

The issue proposed Milkdown in a web view, and asked for a better fit if there was one. Two things had to be weighed against this project's rules: facts are never changed (rule 1), and no language or tool is added without the owner (rule 13).

## Decision

- **A note's text is Markdown**: CommonMark with GitHub's additions (tables, task lists, strikethrough). It is the `body` of a `text` entry, as before. Nothing in the server or in the data changes: a note written in the old field is Markdown already.
- **The editor is a page of the shared core's**, shown by each app in a web view, as the video player is (ADR 0065). `editor_page(text, editable)` builds it; the page says `ready`, `changed` with the Markdown, and `height`. One page serves both apps and both uses: written in, or only read, which is how a saved note is shown.
- **The editing is Milkdown's.** `core/src/editor_milkdown.js` is `@milkdown/kit` 7.28.1 (its core, the commonmark and gfm presets, and the history, clipboard and listener plugins), put together once as one file with esbuild 0.28.2, and kept in the repository with its licence beside it, as the API page's script is (ADR 0024). npm and esbuild are run by hand on the day the version is raised; they are not tools of this repository, and neither CI nor the apps' builds know them. The apps carry no Node: the file is JavaScript that the web view of the system runs.
- **The lean build, on purpose.** With code colouring and formulas the file is 8 MB; without, half a megabyte. They can be added when wanted.
- **The JavaScript of om's own stays a few lines**, in `core/src/editor.html`: start the editor with the text, say what it has become. Rule 13 names this second exception.
- **A note is added when the person says so.** Until then what is typed is the screen's, kept when the phone is turned.

## Not decided here

- **Changing a note that was saved.** Facts are never changed, so an edit will be a new entry pointing at the one it replaces, and the timeline will show the newest. That is the next step, and needs its own record.
- Pictures inside a note, and notes that point at each other.
- A note's row in the timeline shows its Markdown as typed (`# Title`); a plain reading of it belongs in the core.

## To be found out

- **Typing with the on-screen keyboard on a real phone**, in a web view: the cursor staying in view, selecting, pasting, autocorrect. The journeys type with key presses, which says nothing about that. The owner tries it; if it is not good enough, the platforms' own text fields with Markdown typed as Markdown are the way back, and nothing kept would change.
- The Mac follows once the phone has answered that.

## Consequences

- A file of half a megabyte that nobody reads is in the repository, and is part of every app.
- The page is only tested through the apps' journeys, and once by hand in a simulated browser: it starts, draws headings, lists, task lists, tables and quotes, and says `ready`.
