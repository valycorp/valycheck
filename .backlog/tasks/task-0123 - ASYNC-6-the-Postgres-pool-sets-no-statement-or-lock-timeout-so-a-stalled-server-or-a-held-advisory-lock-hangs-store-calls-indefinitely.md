---
id: TASK-0123
title: 'ASYNC-6: the Postgres pool sets no statement or lock timeout, so a stalled server or a held advisory lock hangs store calls indefinitely'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:33'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0159'
modified_files:
  - crates/store/src/lib.rs
  - crates/store/src/rollup.rs
priority: medium
ordinal: 1000
dedup_key: 'ASYNC-6:crates/store/src/lib.rs:Store::connect'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
<!-- scan confidence: candidates to inspect -->

**File**: `crates/store/src/lib.rs:129` (`PgPoolOptions::new().connect_with(..)`), `crates/store/src/rollup.rs:439-443` (`pg_advisory_xact_lock`)

**What**: SQLite connections get `busy_timeout(BUSY_TIMEOUT)` (5 s), so every SQLite call is bounded. The Postgres branch has no counterpart: `PgPoolOptions::new()` is used with defaults (only the 30 s acquire timeout applies), no `statement_timeout` / `lock_timeout` is set through `PgConnectOptions::options`, and `begin_exclusive` waits on `pg_advisory_xact_lock` with no bound. No caller adds one either: the scheduler awaits `append_beat` (`src/scheduler.rs:512`) and the upkeep job awaits `roll_up` / `prune` (`src/jobs.rs:42,49`) bare.

**Why it matters**: A half-open connection, a server stuck on I/O, or another instance that holds the rollup advisory lock and stalls makes those awaits never finish. The monitor task that is storing a beat stops checking, and the upkeep loop stops rolling up and pruning, without an error being logged. The two backends also differ in a way the crate docs do not mention.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Postgres connections carry a bounded `statement_timeout` and `lock_timeout` (named constants, documented like `BUSY_TIMEOUT`), or each store call is wrapped in a timeout that maps to a domain error
- [x] #2 The rollup job gives up, with an error, when the advisory lock is not obtained within the bound instead of waiting forever
- [x] #3 The Postgres suite covers a second run blocked on the lock returning an error rather than hanging

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.

PgConnectOptions now carry statement_timeout = STATEMENT_TIMEOUT (2 min) and lock_timeout = LOCK_TIMEOUT (= BUSY_TIMEOUT, 5 s), named constants in lib.rs; a URL options parameter that sets either wins. The rollup advisory lock wait is bounded by lock_timeout (55P03). rollup::tests::a_run_blocked_on_the_lock_gives_up runs in the Postgres suite; ran it locally with Docker: passed.

<!-- SECTION:NOTES:END -->
