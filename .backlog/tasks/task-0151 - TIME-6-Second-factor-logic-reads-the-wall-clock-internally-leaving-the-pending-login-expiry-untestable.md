---
id: TASK-0151
title: 'TIME-6: Second-factor logic reads the wall clock internally, leaving the pending-login expiry untestable'
status: To Do
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:06'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0161'
modified_files:
  - crates/web/src/auth/second_factor.rs
priority: low
ordinal: 1000
dedup_key: 'TIME-6:crates/web/src/auth/second_factor.rs:awaiting_code'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/auth/second_factor.rs:58` (`await_code`: `jiff::Timestamp::now()`), `:64` (`awaiting_code`), `:85` (`check`: `SystemTime::now()`), `:217` (`confirm`)

**What**: The deadline of a pending second-factor login and the TOTP step are computed from clocks read inside the helpers. The pure parts (`totp::step_at`, `Secret::matching_step`, `Limiter`) already take the instant as a parameter; these helpers do not. `auth/tests.rs` and `auth/tests/totp.rs` contain no case for a pending login that has passed `PENDING_SECS`, and the TOTP tests compute codes from the real `SystemTime::now()`.

**Why it matters**: The five-minute expiry that stops a password-only session from waiting indefinitely for a code is a security property with no test, and it cannot get one without sleeping 300 seconds.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 `await_code`, `awaiting_code` and `check` take the current instant (or a clock held in `AppState`) from the handler
- [ ] #2 A test sets the clock past the deadline and asserts `GET` and `POST /login/code` redirect to `/login`
- [ ] #3 A test pins the clock for a TOTP code at a step boundary
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
