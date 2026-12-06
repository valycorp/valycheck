---
id: TASK-0290
title: 'CL-3: IDLE_TIMEOUT is documented as an idle timeout but acts as 7 days from login, since a request never extends the session'
status: Done
assignee: []
created_date: '2026-12-05 20:19'
updated_date: '2026-12-06 09:11'
labels:
  - code-review-rust
  - clarity
dependencies: []
parent_task_id: 'TASK-0307'
modified_files:
  - crates/web/src/auth.rs
priority: medium
ordinal: 1000
dedup_key: 'CL-3:crates/web/src/auth.rs:session_layer'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/auth.rs:65` (`IDLE_TIMEOUT`), `crates/web/src/auth.rs:106` (`session_layer`)

**What**: `IDLE_TIMEOUT` is documented as "A session ends after this long without a request" and `plans/PLAN.md` says "a session ends after 7 idle days". `session_layer` passes it as `Expiry::OnInactivity(IDLE_TIMEOUT)` and sets nothing else.

tower-sessions 0.15 (the pinned version) does not treat a request as activity. Its own docs on `Expiry::OnInactivity` say: "Reading a session is not considered activity for expiration purposes. `Session` expiration is computed from the last time the session was modified." The middleware saves the session, and so recomputes `expiry_date`, only when it was modified during the request or when `with_always_save(true)` is set (`tower-sessions-0.15.0/src/service.rs:225`). Neither holds here: an ordinary GET changes nothing in the session. The sqlx store's `load` then selects `WHERE id = ? AND expiry_date > ?` with the current time (`tower-sessions-sqlx-store-0.16.0/src/sqlite_store.rs:161`).

So the stored `expiry_date` is the sign-in time plus 7 days, and it moves only when something writes the session (sign-in, the second factor's pending marker, TOTP enrolment). An admin who uses valycheck every day is sent to the login page exactly one week after signing in; an admin who signs in once and never returns has the same week. The timeout is absolute, not idle.

**Why it matters**: the code relies on a property of a dependency that the dependency documents it does not have. The effect fails closed (sessions are shorter than intended, not longer), so this is a behaviour bug rather than a hole: with the second factor on, every admin does a full two-step login each week.

**Fix direction**: decide which behaviour is wanted and make the code and the docs agree. For a true idle timeout, write the session at most every few hours on an authenticated request (a small touch in `require_admin`, or `with_always_save(true)` if a session write on every request is accepted; note that would add a write per request to the same SQLite file the scheduler writes beats to). For an absolute week, say so in the constant's doc and in the plan. Either way the choice should be stated where `IDLE_TIMEOUT` is defined, with the tower-sessions behaviour named.

<!-- scan confidence: verified by reading auth.rs and the pinned tower-sessions 0.15.0, tower-sessions-core 0.15.0 and tower-sessions-sqlx-store 0.16.0 sources in the cargo registry; not reproduced at runtime -->
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The session's lifetime in code matches what the IDLE_TIMEOUT doc says: either an authenticated request extends it (an idle timeout), or the doc and plans/PLAN.md say the session ends a fixed time after sign-in.
- [x] #2 A test with a controllable clock signs in, makes requests as time passes, and checks the session is still (or no longer) the admin's according to the chosen rule; today no test covers session expiry at all.
- [x] #3 If requests extend the session, the extension is written at most once per configurable interval, not on every request.
- [x] #4 The doc of IDLE_TIMEOUT names the tower-sessions behaviour it relies on, so a dependency upgrade that changes it is caught by the test above.

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Wave TASK-0307: chose the idle timeout, which is what the constant's doc and plans/PLAN.md ("7 idle days") already promised, so the plan text needed no change. `require_admin` now extends an admin session through `touch`: the session keeps the time it was last extended (`touched`, read from the already-loaded record, so no extra query), and a request an hour or more after that (`TOUCH_INTERVAL_SECS`, a constant, not operator-configurable) writes it again. tower-sessions saves the modified session after the response, which is what moves its expiry; the IDLE_TIMEOUT doc names that tower-sessions behaviour.

Tests (auth/tests.rs): `requests_extend_the_session_at_most_once_per_interval` (20 half-hourly requests, 10 saves) and `the_session_lives_a_week_after_the_last_request_not_after_signing_in` (alive 12 days after sign-in with a request every 6 days, ended 8 days after the last one). `pass_time` moves the test clock and pulls the stored expiry back by as much, since tower-sessions' store compares it with the real clock. Both fail with the touch removed.
<!-- SECTION:NOTES:END -->
