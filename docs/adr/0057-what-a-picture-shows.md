# 0057. What a picture shows is kept as prose and as data, not as a diagram language

Date: 2026-12-30
Status: accepted

## Context
The third use of om is the photographed drawing: the photograph is the fact, and something searchable is derived from it. The owner asked for three things. The derived description must be detailed and close to the original. It must be text. And it must be possible to change one's mind about how a diagram is shown, and redo everything.

Diagram languages were considered as the thing to keep: Mermaid, Graphviz DOT, Eraser's. Each decides for itself where boxes go. A person who remembers a drawing by its arrangement, from the meeting where it was drawn, would be shown the same boxes arranged another way. That was tried on a real diagram: its description, with positions, drawn back by a few lines of code, matched the original's arrangement; no diagram language could.

## Decision
- **A picture is read in the background**, the way a recording is transcribed: creating an image entry adds a `read` job, and what a reader returns is stored as a `description` derivation with the reader's name. One worker serves both kinds of job (`jobs.rs`).
- **A reading is prose and, for a diagram, data.** The prose says everything the picture shows, with its words as written. The data is the diagram itself: every shape with its outline, words, colours and place, every line with its route and arrowheads, every loose word, and what the reader was unsure of. Positions are in the picture's own units.
- **No diagram language is stored.** The apps draw the diagram from the data, where it was drawn. Mermaid, DOT or another can be written from the same data by code, later, without a model and without touching what is stored.
- **Search looks in the prose and in every word of the diagram**, so a word on a box finds the picture.
- **The reader sits behind an interface** (`PictureReader`), like the transcriber. This decision connects none: the next one chooses it.
- **Everything can be read again**: asking adds a new job for every picture, and the newest description is the one shown. The older ones stay until dropped.

## Consequences
- The data's shape is ours and will change. It lives in the derivation's JSON column for that reason (rule 3), and a description that no longer fits the shape is still shown, without its diagram.
- It describes boxes, lines and words well. A sequence chart or a timeline fits less well; for those the prose carries the meaning until the shape grows.
- Until a reader is connected, pictures wait with `reading: waiting`. Nothing else changes for them.
- Positions come from a model looking at a photograph. On a clean diagram they were close; on a whiteboard photographed at an angle they will be rougher. The photograph is always shown beside what was made of it.
