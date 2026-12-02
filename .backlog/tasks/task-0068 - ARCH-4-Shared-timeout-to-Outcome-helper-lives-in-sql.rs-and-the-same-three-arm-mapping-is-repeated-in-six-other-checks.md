---
id: TASK-0068
title: 'ARCH-4: Shared timeout-to-Outcome helper lives in sql.rs and the same three-arm mapping is repeated in six other checks'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:29'
labels:
  - code-review-rust
  - architecture
dependencies: []
parent_task_id: 'TASK-0154'
modified_files:
  - crates/checks/src/sql.rs
  - crates/checks/src/redis.rs
  - crates/checks/src/lib.rs
priority: low
ordinal: 1000
dedup_key: 'ARCH-4:crates/checks/src/sql.rs:finish'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/sql.rs:78-89` (used from `crates/checks/src/redis.rs:19`, `crates/checks/src/redis.rs:51`); repeated mapping at `crates/checks/src/tcp.rs:15-19`, `crates/checks/src/dns.rs:28-34`, `crates/checks/src/docker.rs:41-47`, `crates/checks/src/smtp.rs:46-50`, `crates/checks/src/snmp.rs:80-89`, `crates/checks/src/websocket.rs:79-84`, `crates/checks/src/mqtt.rs:64-77`

**What**: `sql::finish(timeout, start, session)` turns a timed session into an `Outcome` and has nothing SQL-specific in it; the Redis check imports it as `crate::sql::finish`. The other checks each hand-write the same `match time::timeout(..).await { Ok(Ok(..)) => .., Ok(Err(..)) => down(..), Err(_elapsed) => down("... timed out after {timeout:?}") }`, with slightly different wording per check.

**Why it matters**: Shared code belongs in a module named for its concern (ARCH-4), next to `up`/`down` in `lib.rs` or in its own module; as it stands the Redis check depends on the SQL module for no domain reason, and the timeout reason text has drifted between checks ("timed out after", "connecting to X timed out after", "asking X for Y timed out after").
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 finish (or its successor) lives outside sql.rs, beside up/down or in a concern-named module, and redis no longer imports from crate::sql
- [x] #2 Checks whose timeout handling is the plain three-arm mapping use the shared helper; those that need more (mqtt progress, cert expiry) are left explicit

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.02; parent link cleared at triage so the finding can join a wave.

finish moved to lib.rs beside up/down (generic over E: Display) together with a new within(timeout, what, work) helper; redis no longer imports crate::sql. tcp, dns, docker, smtp, sql, redis and websocket use the shared helpers with unchanged reason texts; mqtt (progress-dependent reason) and snmp (extra wrong-community hint) stay explicit.

<!-- SECTION:NOTES:END -->
