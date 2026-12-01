---
id: TASK-0102
title: 'SEC-5: PushCheck derives Debug and prints its push token'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:25'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0158'
modified_files:
  - crates/core/src/check.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-5:crates/core/src/check.rs:PushCheck'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check.rs:259-267`

**What**: `PushCheck` is `#[derive(Debug, ...)]` over `pub token: String`, which its own doc calls "the secret that identifies this monitor in its push URL". Every other secret-bearing check in this file (`HttpCheck`, `DatabaseCheck`, `RedisCheck`, `MqttCheck`, `WebSocketCheck`, `SnmpCheck`) has a hand-written, destructuring `Debug` that redacts; `PushCheck` is the one that was missed. Because `Check` and `Monitor` derive `Debug`, `{monitor:?}` / `{check:?}` of any push monitor prints the token in full (e.g. the `panic!("not push: {monitor:?}")` in `crates/web/src/manage/tests.rs:270`, and any future `tracing` field `?monitor`).

**Why it matters**: The token is the only credential on `/push/{token}`: whoever reads it from a log line, panic message or test failure output can forge heartbeats and keep a dead service looking up. SEC-5 asks for the secret field to be redacted in `Debug` (a newtype whose `Debug` writes a placeholder, or a destructuring manual impl like the sibling types).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `format!("{:?}", PushCheck { .. })` and the Debug of an enclosing `Check`/`Monitor` never contain the token (shown as `***` like the sibling checks)
- [x] #2 The redaction is done by destructuring `self` or by a secret newtype, so a newly added field cannot be silently printed or dropped
- [x] #3 A test asserts the Debug output of a push check does not contain its token

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.03; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0158: PushCheck (crates/core/src/check/push.rs) has a destructuring Debug showing the token as ***; test debug_never_shows_the_token covers PushCheck, Check and Monitor Debug.

<!-- SECTION:NOTES:END -->
