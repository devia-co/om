# 0024. The API is read as a local page drawn by Scalar; nothing is served

Date: 2026-12-28
Status: accepted

## Context
ADR 0021 generates `docs/api/openapi.json` from the code and left open how the owner reads it. JSON is not comfortable to read. The first proposal was a page served by the backend at `/docs`; the owner does not want the documentation public, and a page behind sign-in would need a sign-in screen for browsers, which does not exist.

## Decision
The documentation is a file in the repository, `docs/api/index.html`, opened in a browser from disk. The server serves no documentation.

- **Generated and checked.** `om-backend api-page` writes the page from the same description as `openapi.json`. The tests fail when the kept copy is out of date, so a pull request that changes the API also changes the page.
- **The description is inside the page.** A page opened from a file may not read another file, so the JSON is written into it.
- **Drawn by Scalar.** `docs/api/scalar.js` is `@scalar/api-reference` 1.89.0 (`dist/browser/standalone.js`, MIT, licence beside it), kept in the repository so the page needs no network. The owner agreed to this tool under rule 13. A test pins the file's SHA-256: replacing it is a deliberate upgrade.
- **No network.** Scalar has features that talk to its maker's services (an assistant, a request proxy, usage reporting). They are turned off in the page's settings, and the page also carries a content security policy that allows only that one script and forbids every request, so the guarantee does not rest on the settings. The button that sends test requests is hidden for the same reason.
- **The description names the server**, `https://om.devia.co`, so examples show whole addresses.

## Consequences
- Reading the documentation needs the repository and a browser, and nothing else. It is as current as the checkout.
- The repository carries a 4.9 MB script nobody here wrote. It runs only in the reader's browser, on this page, without network access.
- Requests cannot be tried from the page. That is done with `curl` or the app.
- Verified once by rendering the page in Firefox from disk with the policy in place. No automated test opens it in a browser.
