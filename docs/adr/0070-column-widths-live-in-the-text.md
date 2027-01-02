# 0070. The widths of a table's columns are kept in the text

Status: accepted (2027-01-02)

## Context

The owner asked to set the width of a table's columns with the mouse (issue 155). A note or a document is Markdown (ADR 0066, ADR 0067), and a Markdown table has no place for widths. He was asked where they should live and chose the text itself.

## Decision

- **A line after the table holds the widths**: `<!-- widths: 70 30 -->`, one number for each column, shares of a hundred. It is a comment, so it is still Markdown and nothing that shows Markdown shows it. It travels with the text: to the other device, to the copy on disk, to anything the text is sent to later.
- **The editor never sees that line.** The page takes it out of the text on the way in and gives the columns their widths; on the way out it puts it back after the table it belongs to. Tables are matched by their order in the text; lines inside a fence of code are not tables.
- **Shares, not points.** The page turns shares into points for the room there is, and does so again when the window changes size, so a table laid out on a wide Mac fits a phone. Laying out is not a change to the text: nothing is saved for it.
- **Dragging is the editor library's own** (`columnResizing` from the same `@milkdown/kit` 7.28.1, added to the one file of ADR 0066, which was put together again with the same esbuild). After a drag only the dragged column has a width; the page gives the others the width they are seen with, so that every column keeps its share.
- **Until a column is dragged, a table has no line of widths**, and each column is as wide as what is in it asks for, within the page.
- **The phone shows the widths and does not change them**: a finger does not drag a thin edge well.

## Consequences

- A table moved by hand in the raw text away from its line of widths loses them; a line of widths whose count of numbers is not the table's count of columns is ignored.
- The words of the line ("widths") are in what the server searches. Harmless, and not worth a rule.
- The server and the data do not change.
