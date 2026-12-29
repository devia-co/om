# 0032. The stand-in server is checked against the API description

Date: 2026-12-29
Status: accepted

## Context
The Mac app's end-to-end tests talk to a stand-in server written by hand, because the real backend cannot run on GitHub's macOS runners (ADR 0028). Nothing checked that the stand-in answers as the real server does: a field misread while writing it would make the app and the stand-in agree with each other and both be wrong. The owner's first real recording showed they agree today; nothing kept it so.

`docs/api/openapi.json` is generated from the backend's code, and the backend's tests fail when it is out of date. It is the one thing both sides can be held to.

## Decision
- The stand-in server moves from the end-to-end tests' folder into the logic package, as its own library, `OmStandIn`. The end-to-end tests and the logic tests both use it. It is not part of the app.
- A logic test runs the app's real client against the stand-in, over the network on the same machine, through every route the client has: refusals as well as successes. Each request and each answer is then checked against `docs/api/openapi.json`: the route and status exist, the content type is the one described, required fields are present, no field is undescribed, and each value is of the described kind.
- The reader of the description is a small one written for this, in the tests. It understands as much of the format as our file uses. Its own tests give it wrong exchanges and expect it to complain. A library would have been a new dependency for some 150 lines.
- The 100% coverage rule stays on the app's logic (`Sources/OmCore`). The stand-in is test support, and parts of it are used only by the end-to-end tests.

## What it found
The description listed the timeline's `before`, `limit` and `q` as required parts of the path. They are optional and go after the `?`. The server always behaved correctly; the description, and so the API page, was wrong. Fixed in the backend's annotation.

## Consequences
- A change to a shape in the backend now fails the macOS logic tests until the client and the stand-in follow, for backend-only pull requests too once they touch `docs/api/`. The macOS workflow must run when `docs/api/openapi.json` changes.
- This checks shapes, not behaviour. That the real server stores, transcribes and searches as the stand-in pretends is still shown only by the backend's own tests and by using the app.
- The microphone path remains outside any automated test (ADR 0029).
