# 0036. Pictures in the Mac app

Date: 2026-12-29
Status: accepted

## Context
The server takes pictures (ADR 0035). The owner wants to add photographs and screenshots, from files and from his gallery, and to see them in the timeline.

## Decision
- **Three ways in**: a file panel, the Photos library (the system's own picker, which needs no permission because the person chooses each picture), and dragging files onto the window.
- **A picture travels like a recording.** The app keeps its own copy on disk, sends the file, then the entry, and forgets the copy once the server confirms. One that does not get through waits in the same list, with the same reasons, Try Again and Discard. The person's own file is never moved or changed.
- **The app checks the type before sending**, the same way the server does, by how the file begins. A file that is not JPEG, PNG, HEIC or WebP is left out with a message, instead of being sent and refused.
- **A picture happened when it was taken**, if the camera wrote that into the file; otherwise when it was added. A screenshot carries no such date.
- **Pictures are fetched whole, when first shown**, and kept in memory until sign-out. No thumbnails: the list shows an icon and any typed text.
- **End-to-end tests add a prepared picture** (`OM_PICTURES=fixture`), as they record a prepared file. The system's panels are not driven by tests.
- The sandbox gains read access to files the person chooses, and nothing else.

## Consequences
- The file panel, the Photos picker, dragging, and reading a photograph's date are not covered by any automated test. They are tried by hand.
- Photos may hand over a converted copy of a picture rather than the original file.
- Many large pictures open at once all stay in memory. Fine for one person's use; thumbnails are the answer if it stops being so.
- The app cannot yet write an annotation or a typed note, though the server takes both. That is the next step.
- Pasting a picture from the clipboard is not there yet.
