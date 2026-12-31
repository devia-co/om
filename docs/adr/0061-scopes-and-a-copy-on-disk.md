# 0061. An entry is put in a scope by a mark, and one scope is copied to the Mac's disk

Date: 2026-12-31
Status: accepted

## Context
The owner wants other tools on his Mac to be able to read some of what is in om, and only some: the entries he has said belong to one part of his life, and nothing else. om keeps nothing on the device (everything is asked of the server each time), so today there is nothing for such a tool to read. He does not want sync, and a copy that is a little behind is fine.

Facts are immutable (rule 1), so an entry cannot gain a column that changes when he changes his mind about where it belongs.

## Decision
- **A scope is a name the owner gives.** An entry is in a scope only when he has explicitly put it there. Nothing is put in a scope by guessing.
- **Putting an entry in a scope is a new entry**, of kind `scope`, that annotates it (`parent_id`), with the scope's name as its text. The newest mark counts; a mark with no name takes the entry out. This is how corrections and notes already work, and it needs no migration: `kind` is free text.
- **Marks are not rows of the timeline** and are not searched. Each entry comes back with the scope it is in now, and `GET /scopes` lists the names in use.
- **The Mac app copies one chosen scope to disk.** When it reads entries from the server, each one in the chosen scope is written as a plain text file in a folder of the owner's choosing; one that is no longer in it has its file removed. Entries in no scope, or in another, are never written. The copy goes one way only.
- The rule for what is written, and the text of a file, live in the shared core (rule 11); choosing the scope and the folder is the Mac's.

## Consequences
- What is on disk is only as fresh as the last time the app read the timeline, and holds only the entries it has read.
- Files written are outside om's control: anything that can read the folder can read them. That is the point, and it is why nothing is written without a mark.
- A mark is a fact like any other, so the history of where an entry belonged is kept.
- The phone shows scopes but writes no copy.
