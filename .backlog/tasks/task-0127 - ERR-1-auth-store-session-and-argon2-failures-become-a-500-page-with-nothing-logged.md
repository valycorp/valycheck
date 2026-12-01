---
id: TASK-0127
title: 'ERR-1: auth: store, session and argon2 failures become a 500 page with nothing logged'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:22'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0161'
modified_files:
  - crates/web/src/auth.rs
  - crates/web/src/auth/second_factor.rs
priority: medium
ordinal: 1000
dedup_key: 'ERR-1:crates/web/src/auth.rs:internal'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/auth.rs:222-226` (`fn internal<E>(_cause: E) -> Failure`); used by about 45 `map_err(internal)` sites in `crates/web/src/auth.rs` (194, 323-325, 331, 348, 360, 369, 386, 392, 421-427) and `crates/web/src/auth/second_factor.rs` (57-63, 91-101, 136, 144, 151, 161-163, 196-198, 214-227, 243, 258, 271, 284, 288)

**What**: `internal` discards its argument. It is the handling site (the error is turned into the "Something went wrong on our side" page), yet the cause is neither logged nor counted. The other modules of this crate log at the same point (`tokens::internal`, `maintenance::internal`, `detail::internal`, `alerts::internal`, `badge::Failure`).

**Why it matters**: A failing login, logout, setup or TOTP step leaves no trace: an operator sees 500s in the request metrics and has nothing to diagnose them with (a locked database, a session-store error, an argon2 or getrandom failure, a panicked blocking task all look the same).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `internal` takes `impl Display` (or `Error`) and logs the cause with `tracing::error!` before returning `Failure::Internal`, without putting it in the response
- [x] #2 A test or a captured-log assertion shows a store failure during login produces one error event

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

internal(cause: impl Display) logs tracing::error!("auth: {cause}") before returning Failure::Internal; the page is unchanged. Test a_store_failure_during_login_is_logged_once closes the store and asserts exactly one auth error event.

<!-- SECTION:NOTES:END -->
