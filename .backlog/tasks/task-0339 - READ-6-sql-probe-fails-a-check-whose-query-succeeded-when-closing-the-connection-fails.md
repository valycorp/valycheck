---
id: TASK-0339
title: 'READ-6: sql probe fails a check whose query succeeded when closing the connection fails'
status: Done
assignee: []
created_date: '2026-12-12 17:27'
updated_date: '2026-12-12 23:29'
labels:
  - code-review-rust
  - readability
dependencies: []
parent_task_id: 'TASK-0361'
modified_files:
  - crates/checks/src/sql.rs
priority: low
ordinal: 1000
dedup_key: 'READ-6:crates/checks/src/sql.rs:probe'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/sql.rs:128` (`probe`), `Error::Close` at `crates/checks/src/sql.rs:39,48`

**What**: After the check's query has succeeded, `probe` ends with `conn.close().await.map_err(Error::Close)`, inside the timed session. A close that fails, or that is slow enough to cross the deadline, turns the outcome into down ("closing the connection failed: ..." or "timed out after ...") although the server answered everything the check asked.

The other checks in this crate treat the farewell the opposite way, and say why:

- `crates/checks/src/smtp.rs:202-207` (`quit`): "the server has already answered all the check asks of it, so a server slow to answer QUIT must not turn a passed check into a timeout"
- `crates/checks/src/mqtt.rs:208-209`: `let _ = send(&mut conn, "DISCONNECT", ...)`, "A broker that already answered is up whether or not it reads this."
- `crates/checks/src/websocket.rs:129-131`: `let _ = ws.close(None).await;`, "The check has passed"

**Why it matters**: The same situation is judged two ways depending on the check kind (READ-6, consistent patterns for similar problems), and the database checks can report a false down for a server that ran the query.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A Postgres or MySQL check whose query succeeded is up whether or not the connection closes cleanly, as the SMTP, MQTT and WebSocket checks are
- [x] #2 The close is still attempted, so the server is not left with an abandoned session
- [x] #3 Error::Close is removed if nothing constructs it any more

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.02; parent link cleared at triage so the wave can own it.

sql::probe now runs connect, setup and query within the timeout and returns the connection; once the query has passed, latency is taken and conn.close() is attempted within what is left of the timeout, its result ignored, as SMTP/MQTT/WebSocket do. Error::Close removed (no producer left).

<!-- SECTION:NOTES:END -->
