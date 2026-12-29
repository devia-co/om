# 0042. The core keeps and sends what a person adds; photographs on Android

Date: 2026-12-29
Status: accepted

## Context
The Mac app keeps a recording or a picture on disk before sending it, so that losing the network or closing the app loses nothing, and shows what was not sent with the reason, a way to try again and a way to discard (ADR 0029 and the pull requests after it). That rule is neither a screen nor a device, so it belongs in the shared core (ADR 0039), and the Android app needs it for photographs (ADR 0040).

## Decision
- **The core keeps and sends.** Each app gives the core a folder of its own. A picture, a recording or a typed note is written there first, shown as waiting, and sent; it leaves the folder only when the server has it. What the server refuses stays, with the reason, until the person tries again or discards it.
- **The core decides what is a picture**, by how the file begins, with the same check as the server. It also makes the entry's id and, when the device does not know when a picture was taken, the time.
- **Typed notes go the same way.** One written with no network waits on disk like anything else. Nothing is sent by itself later: that would be sync, which is still out of scope. What waits is shown when the app next starts, for the person to send.
- **What arrives goes to the head of the timeline**, even an old photograph, so that the person sees it arrive. Reading the timeline again puts it in its place.
- **On Android, the phone's own camera app takes the photograph**, into the camera's folder in the gallery (`DCIM/Camera`), under a name like the camera's own. Only then does om read it and add it. To the gallery, and to whatever backs the gallery up, it is a photograph like any other. A photograph that was not taken leaves nothing behind.
- **From the gallery, the phone's own picker**, which needs no permission. The date a picture was taken is the one the phone has for it.
- **Android 10 is the oldest version supported**, up from 9: it is the first where an app adds a photograph to the gallery without asking for permission over all of it.

## Consequences
- The Mac app still has its own copy of this rule in Swift until it moves onto the core.
- The picker and the camera are other apps' screens, and the end-to-end tests do not drive them. They put a picture in where those would hand it over. Choosing from the gallery and taking a photograph are checked by hand, like the microphone on the Mac.
- Whether a particular backup app picks up a photograph taken this way is that app's doing. The owner checks his.
- A picture is read whole into memory to be sent. Fine for photographs; a reason to revisit before video.
