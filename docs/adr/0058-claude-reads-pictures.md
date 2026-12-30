# 0058. Claude reads pictures, through Anthropic's API

Date: 2026-12-30
Status: accepted

## Context
ADR 0057 left the reader of pictures to be chosen. Reading a photographed whiteboard means reading handwriting, telling which line joins which box, and saying where everything is. The server is the cheapest machine Hetzner rents: a model small enough to run on it does none of that well. The owner agreed to an outside service, paid by him.

## Decision
- **The reader is Claude, called through Anthropic's API**, with Anthropic's own Rust library (`anthropic`). It sits behind `PictureReader`, so another can replace it.
- **The model is a setting**, `OM_READER_MODEL`, and is `claude-opus-5-6` when unset. Each description records the model that wrote it. Which model reads the owner's drawings best is to be found by trying a few on real ones; changing it is one setting and `om-backend read-again`.
- **Reading is on only when the server has a key** (`ANTHROPIC_API_KEY`). Without one it says so when it starts, and pictures wait.
- **The picture is prepared before it is sent**: turned upright (a phone stores which way is up as a note beside the pixels), and made no larger than the model sees a picture at. Positions in the answer are then in a size the server knows, and it stores that size with the diagram.
- **The answer has a fixed shape**, which the API enforces: prose, whether it is a diagram, shapes, links, loose words, doubts. What the model is asked for is kept apart from what is stored (ADR 0057), so either can change alone.
- **If the model declines a picture, the API asks another** (Anthropic's server-side fallback).
- **Tests never reach the service.** They use the library's stand-in, and one test runs the real program against something on the same machine that answers as the API would.

## Consequences
- **Pictures leave the server.** Each is sent to Anthropic to be read. The model chosen is offered only with Anthropic keeping requests for thirty days. Recordings are still transcribed on the server and go nowhere.
- **It costs money per picture**: a picture is at most about 4,800 tokens going in, and a crowded diagram a few thousand coming out. With the default model that is a few US cents a picture.
- **HEIC pictures are not read yet**: their job fails saying so. The phone app and the Mac's screenshots produce JPEG and PNG.
- **Nothing here has met the real service.** The request's shape comes from the library and its documentation. The first picture read in production is the first real test; a refusal by the service is recorded on the picture's job, in words.
- A new library in the server, and a second one (`image`) to turn and shrink pictures.
