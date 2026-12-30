# 0058. Pictures are read by the Mac app, with Claude Code under the owner's sign-in

Date: 2026-12-30
Status: accepted

## Context
ADR 0057 has pictures wait on the server to be read, and keeps what a reader returns. It left open who reads. A first version had the server call a vision model through a paid API, with a key carried to it by Terraform; it was written and set aside before it was merged, because the owner does not want to pay for an API now. He already has a Claude subscription, and Claude Code on his Mac can be started without a window, given a picture and asked for an answer in a fixed shape.

Tried on this Mac with an invented diagram: the answer came in about five seconds, as structured data. Started as it stands, Claude Code loads the user's settings, connectors and instructions, and one reading used about forty times more of the subscription's allowance than when all of that is switched off.

## Decision
- **The server reads nothing.** It keeps the queue of pictures waiting to be read and what each shows, and takes a reading from an app: `PUT /entries/{id}/description`, with the prose, the diagram, the reader's doubts and the name of what read it. The picture then stops waiting. Sent again, the newest is the one shown.
- **The Mac app reads, while it is open.** It takes the pictures that wait, one at a time, starts Claude Code without a window under the owner's own sign-in, and sends the server what came back. Claude Code is started with only the tool that opens a file, with no settings, connectors or project instructions, with the app's own instructions, and with any API key removed from its environment, so that it uses the subscription.
- **The Mac app leaves the App Sandbox.** Inside it, the app can neither start a program installed in the owner's home folder nor let that program reach its own sign-in. The app is built and installed on the owner's Mac by `apps/macos/install.sh` and is not distributed, so the sandbox was protecting him from his own code. The hardened runtime stays on.
- **A picture from the phone is read too**, the next time the Mac app is open: the queue is on the server, so nothing has to be carried between the devices.
- **What is asked and how the answer becomes a diagram is in the shared core** (ADR 0039). Starting the program is the Mac's part, behind a protocol, with a stand-in in tests.

## Consequences
- No key, no cost per picture, and nothing new on the server. Readings count against the subscription's limits.
- Nothing is read while the Mac app is closed, and the phone alone never gets a reading.
- Outside the sandbox the app can read and write whatever its user can. Putting it back means reading pictures some other way.
- Pictures leave the Mac for Anthropic, as anything given to Claude Code does.
- Anthropic's terms do not speak of a personal app starting Claude Code for its own owner; they forbid using a subscription on behalf of other people, which this is not. If om ever has a second user, this way of reading does not carry over.
- A cheaper model behind an API can replace the reader later: on the server, as first written (the branch is kept), or in the app. What is stored does not change.
