# 0063. A description of a diagram is checked by drawing it and comparing the drawing with the picture

Date: 2026-12-31
Status: accepted

## Context
What is kept of a picture is its description (ADR 0058), and the owner decides only whether a picture is described (ADR 0062). He should not have to judge whether the description is right: nothing told him when a box, a word or an arrow had been missed, other than looking himself.

A diagram's description holds enough to draw it again (ADR 0060). That gives a way to test it without a person: whatever the drawing lacks or has wrong, the description lacks or has wrong.

## Decision
- **After a diagram is read, the app that had it read checks the reading.** It draws the diagram from the reader's answer and gives a reader both pictures, the original and the drawing, asking what differs in content and arrangement. Differences of style are not differences.
- **Differences found are put right by reading again**, with the earlier answer and the list of differences in front of the reader. At most twice; then the description is kept as it is.
- **The outcome is kept with the description**: whether it matched, what still differed, what compared them, and how many times it was read again. It is part of the derivation, so it is replaced when the picture is read again.
- A picture that is no diagram has nothing to draw, and is not checked.
- What a checker is asked, what is made of its answer, and when to read again live in the shared core (rule 11). Drawing the picture and starting a reader are the app's.

## Consequences
- A diagram costs at least two readers' turns, and up to six.
- The check is made by a reader of the same kind as the one checked: it catches omissions and slips, not everything.
- A fault in how diagrams are drawn can show up as a difference that the description does not have. Such faults are to be fixed in the drawing code.
- The server's own reader, where there is one, does not check.
