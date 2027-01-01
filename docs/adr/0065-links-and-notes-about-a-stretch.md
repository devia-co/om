# 0065. A link is an entry; a note can be about a stretch of what it annotates

Date: 2027-01-01
Status: accepted

## Context
The owner wants to keep videos that matter to him, play them inside the app, and write what he thinks at the minute and second it is about. A video and, later, a page for something he wants are the same thing to him: an address worth keeping, with reflections attached. Notes about an entry already exist: an entry that names the one it annotates.

## Decision
- **A new kind of entry, `link`**: an `http` or `https` address, with what the app found out about where it leads (a title, who made it) and, as for a picture, words typed with it. It has no file. Search finds it by its words, its title and its maker.
- **A note can carry a `span`**: the stretch, in milliseconds, of the entry it annotates that it is about, or a single moment of it. Any entry that annotates another may carry one, so that it will serve a voice recording as well as a video.
- **Both live in the entry's `meta`**, the column for what is not yet settled. No migration. Like everything else in an entry, they are never changed.
- **The shared core reads an address** and says which YouTube video it leads to and where it starts, so that no app does.
- **The apps play a video with YouTube's own player** inside a web view and put om's own controls around it. The owner agreed to JavaScript for the few lines that ask the player where it is and move it; nothing else is written in it.
- **A stretch is marked with two buttons**, start and end, while the video plays.
- **No copy of the video is kept.** YouTube's terms do not allow downloading, and the owner chose not to. If a video is taken down, the entry keeps its address, its title and the notes.

## Consequences
- A video whose maker turned embedding off opens at YouTube instead of in the app.
- YouTube's own marks stay visible inside the player; they cannot be restyled or covered.
- Keeping a video's captions as searchable text, and marking a stretch by selecting them, are left for later: YouTube hands captions only to a video's owner, so fetching them has to be tried before it is promised.
- Recording what is watched without being asked to is a collector and a separate decision.
