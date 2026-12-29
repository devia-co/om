# 0043. Three wrong codes cost a minute, not an hour

Date: 2026-12-29
Status: accepted. Replaces the length of the lock in [0019](0019-sign-in-enrolment-sessions-and-lockout.md); the rest of 0019 stands.

## Context
ADR 0019 locked sign-in for an hour after three wrong codes. The owner met it on the first evening with the phone app: he typed the code of the wrong account three times and was shut out for an hour. He is the only user, and asked for a minute.

The server is on the public internet, though, and a six-digit code can be guessed. A lock that stayed at a minute would give anyone about 1,400 guesses a day.

## Decision
- **The first lock lasts 1 minute**, after three wrong codes in a row.
- **Each further wrong code doubles it**: 2, 4, 8 minutes and so on, up to 24 hours. (Before: 1, 2, 4, 8, 16, 24 hours.)
- Everything else is as in 0019: a correct code clears the count; while locked, every code is refused, the right one included.

## Consequences
- A slip costs the owner a minute. A second slip right after costs two.
- Someone guessing without stopping gets three guesses, then eleven more in the first day and a half, then one a day: about 380 in the first year, each with 3 chances in a million (the server takes the code before and the code after as well). That is about 1 chance in 900 in a year, the same order as before.
- Someone guessing can still keep the owner from signing in on a new device, as before. Sessions already open keep working.
