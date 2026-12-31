# 0060. A diagram is drawn on white paper, with words sized to fit

Date: 2026-12-31
Status: accepted

Adds to [0057](0057-what-a-picture-shows.md), which has the apps draw a diagram again from its data.

## Context
The first real picture read by the Mac was a dense architecture diagram: some fifty shapes, thirty links and forty loose lines of words. The reading was good. The drawing made from it could not be read. Every word was the same size, a fiftieth of the drawing's height, which was several times too large for the boxes, so words ran over their boxes and over one another. In the Mac's dark appearance the words were light, on the pale fills the reader had reported from a white page. And nothing told the screen how large any word had been in the picture.

## Decision
- **The paper is white and the ink dark, whatever the device's colours.** The fills and strokes a reader reports were chosen for a white page; only there do they read. Words on a dark fill are white.
- **The core says how tall letters are** (rule 11: it is a rule, not a screen). For a box, the size at which its lines fit inside it, and no more than a fifth above the size most boxes have, so that a large box does not shout. For a group, the usual size, smaller when its title is wider than it. For loose words, the size that makes them as wide as they were in the picture.
- **Readers say where a loose line of words begins and ends**, not only its middle, one item a line. The server keeps that width next to the position. Readings kept before this have none, and their loose words take the usual size.
- **Lines and arrowheads scale with the letters**, so a dense drawing has fine lines and a simple one bold ones.
- Letter widths are estimated (a letter is taken as 0.57 of its height wide), not measured: the core has no fonts. The estimate leaves a tenth of the box to spare.

## Consequences
- A diagram looks the same in the light and the dark appearance, like the picture next to it.
- Word sizes are derived when the timeline is read, not stored, so changing the rule needs no reading again. The width of loose words is stored, and only new readings have it.
- A drawing as dense as that one is small on a phone. Looking closer (zooming) is not built.
- A proportional font is only roughly 0.57 wide: a line of wide letters can still touch the edge of its box.
