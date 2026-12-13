---
id: TASK-0358
title: 'ASYNC-6: Postgres store calls have no client-side deadline, so a connection that goes silent hangs the caller; the statement and lock timeouts are enforced by the server only'
status: Done
assignee: []
created_date: '2026-12-12 17:32'
updated_date: '2026-12-12 23:38'
labels:
  - code-review-rust
  - async
dependencies: []
parent_task_id: 'TASK-0363'
modified_files:
  - crates/store/src/lib.rs
  - crates/store/src/database.rs
priority: medium
ordinal: 1000
dedup_key: 'ASYNC-6:crates/store/src/lib.rs:Store::connect'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/lib.rs:105-114` (`LOCK_TIMEOUT`, `STATEMENT_TIMEOUT`), `crates/store/src/lib.rs:137-148` (`Store::connect`), `crates/store/src/database.rs:93-100` (`with_timeouts`)

**What**: TASK-0123 bounded Postgres calls with the session settings `statement_timeout` and `lock_timeout`. Both are enforced by the Postgres server, which then has to send the cancellation back. When the path to the server goes silent after a query is sent (a dropped route, a firewall or NAT entry that expired, the database host powered off, a failover that leaves the old address dark), no reply ever arrives and the client keeps waiting: sqlx sets only `TCP_NODELAY` on the socket (sqlx-core 0.9.1 `net/socket/mod.rs`), no keepalive and no read timeout, `PgPoolOptions::new()` bounds only `acquire` (30 s by default), and no store method wraps its query in `tokio::time::timeout`. The doc on `STATEMENT_TIMEOUT` says it makes "a stalled server or query" fail "the call instead of hanging it"; that holds for a server that is alive and slow, not for one that cannot be heard.

**Why it matters**: callers await store calls with no deadline of their own. `src/scheduler.rs:662` awaits `append_beat` inside each monitor's task, so every monitor stops checking at its next beat and stays stopped until the kernel gives up on the connection (many minutes, or never for a read with nothing unacknowledged); web requests and the rollup job hang the same way, each holding a pooled connection until the pool's 10 are gone. A monitoring tool goes blind exactly when its network is in trouble, and logs nothing while it does. The default verify-full TLS for remote servers shows a remote Postgres is a supported setup.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Every query a Store method sends to Postgres is bounded on the client as well: a call whose connection goes silent returns an error within a stated bound (somewhat above STATEMENT_TIMEOUT for one statement), and that connection is not handed back to the pool as healthy
- [x] #2 The timeout surfaces as a store Error that says the database did not answer within the bound, not as a bare Elapsed
- [x] #3 The doc on STATEMENT_TIMEOUT says which failures the server-side setting covers and which the client-side bound covers
- [x] #4 A test shows a store call against a server that stops answering (a paused container or a socket that accepts and never replies) returns an error instead of hanging

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.05; parent link cleared at triage so the wave can own it.

Every Store method that queries wraps its body in Store::bounded (Postgres: tokio timeout of ANSWER_WITHIN = STATEMENT_TIMEOUT + 1 min; SQLite unbounded); the rollup/prune jobs bound each statement; the Postgres session store is bounded too. Timeout -> Error::NoAnswer { within } ('the database did not answer within Ns'). A PgPoolOptions after_release hook pings within the bound and close_hard()s a silent connection instead of returning it to the pool. Test a_call_on_a_silent_connection_fails_within_the_bound (Postgres suite, through a silencing TCP proxy) passed locally with Docker. Startup migrations remain unbounded on the client: filed TASK-0369.

<!-- SECTION:NOTES:END -->
