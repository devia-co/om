# 0021. The API is described with OpenAPI, generated from the code

Date: 2026-12-28
Status: accepted

## Context
The owner wants documentation of the API that can be read without opening the Rust code. He does not review code, so a description written by hand would drift from the server without anyone noticing.

## Decision
- The API is described as an OpenAPI 3.1 document, `docs/api/openapi.json`.
- The document is generated from the backend's code by `om-backend openapi`. Each route is registered together with its description, so a route cannot be served without being documented, nor documented without being served.
- The copy in the repository is checked by the backend's tests, and so by CI:
  - it must equal what the code generates;
  - every route except `GET /health` and `POST /session` must be marked as needing a session;
  - every route and every answer must be explained in words;
  - every status that the HTTP tests receive from the server must be mentioned for that route.

## Consequences
- A pull request that changes the API shows the change as a diff of `docs/api/openapi.json`.
- The last check is only as thorough as the HTTP tests: an answer no test provokes can still go undocumented. The shape of each answer's body is taken from the same Rust types the server sends, but the pairing of a status with a body is written by hand.
- The JSON document is not pleasant to read as it is. A page that renders it, and where that page is published, are not decided here: the viewer would be a new tool (rule 13).
- The Mac app can later generate its networking code from the same document, which would make a mismatch between app and server a build failure. To be decided with step 8.
