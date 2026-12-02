---
id: TASK-0064
title: 'ASYNC-6: MySQL check times out client-side only, leaving the query running on the server'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:29'
labels:
  - code-review-rust
  - async
dependencies: []
parent_task_id: 'TASK-0154'
modified_files:
  - crates/checks/src/sql.rs
priority: medium
ordinal: 1000
dedup_key: 'ASYNC-6:crates/checks/src/sql.rs:mysql'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/sql.rs:42-47` (contrast `crates/checks/src/sql.rs:19-33`, `crates/checks/src/sql.rs:84-88`)

**What**: `postgres()` documents that dropping the connection on timeout does not cancel the query server-side and therefore sets `statement_timeout` to the check's timeout before running the query. `mysql()` calls `probe(check, options, None)`: no session setup at all. When `time::timeout` in `finish` fires, the future is dropped and the socket closed, but MySQL keeps executing a statement until it next tries to write to the client, so a slow or locked query outlives the check.

**Why it matters**: A timeout cancels, it does not roll back (ASYNC-6). The monitor re-runs on its interval, so every timed-out run can leave another query executing on the monitored database; a check meant to detect a struggling server adds load to it, and the pile-up is bounded only by the server's own limits.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The MySQL probe bounds the statement server-side to the check timeout before running the query (e.g. SET SESSION max_execution_time on MySQL, max_statement_time on MariaDB), or the limitation is handled another explicit way such as KILL QUERY from a second connection
- [x] #2 A setup statement the server does not support does not turn a healthy server into a down outcome
- [x] #3 A test covers the setup statement that is sent, as postgres_sessions_get_the_check_timeout_as_statement_timeout does for Postgres

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.02; parent link cleared at triage so the finding can join a wave.

mysql() runs SET SESSION max_execution_time = <ms> and, if the server rejects it, SET SESSION max_statement_time = <s> (MariaDB); a server that accepts neither still runs the query (Setup { required: false }). Test mysql_sessions_get_the_check_timeout_as_their_statement_limit covers the statements; mysql_container asserts @@max_execution_time and a new mariadb_container asserts @@max_statement_time and that the rejected MySQL statement does not make the server down (both ran green locally against Docker).

<!-- SECTION:NOTES:END -->
