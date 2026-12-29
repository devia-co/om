# 0019. Sign-in: enrolment by command, 30-day sessions, lockout

Date: 2026-12-27
Status: accepted. How long a lock lasts is replaced by [0043](0043-a-wrong-code-costs-a-minute.md).

## Context
[ADR 0010](0010-authentication-and-public-endpoint.md) chose authenticator-app codes (TOTP) and left two things to be designed when the feature was built: how the authenticator is enrolled and how a session works. It also noted that a six-digit code can be guessed, so attempts must be limited.

The owner considers this whole arrangement temporary: good enough for one person now, to be revisited when there is more than one.

## Decision

**Enrolment.** The owner runs `om-backend enrol` once, connected to the database as its owner. The command creates a random secret, stores it in the database and shows it once, as a QR code in the terminal and as text. Running it again replaces the secret and lifts any lock; that is also the recovery path for a lost phone. The application's database role cannot create or replace a secret.

This replaces one consequence of ADR 0010, which expected Terraform to generate and place the secret. The secret is now in neither the Terraform state nor GitHub, and the server never accepts an enrolment from the network.

**Signing in.** `POST /session` with the six digits. There is one owner, so no name is asked for. A code is accepted for its own 30 seconds and the 30 seconds either side, and never twice.

**Sessions.** A correct code returns a random token, which the app keeps in the Keychain and sends with each request. The server stores only the token's SHA-256. A session stops working after 30 days without use, or when the device signs out. Each use restarts the 30 days.

**Lockout.** Three wrong codes in a row lock sign-in for 1 hour. After a lock ends, each further wrong code locks it again for twice as long, up to 24 hours. A correct code clears the count. While locked, every code is refused, the right one included.

## Consequences
- Someone guessing has about 370 tries a year, each with a 3 in a million chance: roughly one chance in a thousand per year of getting in.
- Anyone who can reach the server can keep sign-in locked by sending wrong codes. Devices already signed in are not affected, and the owner can lift the lock by enrolling again, at the cost of setting the phone up again. Accepted for now.
- Enrolling again does not end existing sessions. Ending them all is a statement the database owner can run; there is no command for it yet.
- With more than one person, sign-in must also ask who is signing in, and the lock must become per person. The secret is already stored per owner.
- The end-to-end tests sign in without a human by enrolling a throwaway database and computing the code from the secret, as an authenticator app does.
