---
id: TASK-0146
title: 'DUP-1: second_factor: disable and regenerate repeat the same rate-limited code check'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:22'
labels:
  - code-review-rust
  - duplication
dependencies: []
parent_task_id: 'TASK-0161'
modified_files:
  - crates/web/src/auth/second_factor.rs
priority: low
ordinal: 1000
dedup_key: 'DUP-1:crates/web/src/auth/second_factor.rs:disable'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/auth/second_factor.rs:243-255` (`disable`) and `:271-283` (`regenerate`); `submit_code` `:129-143` is a third variant of the same sequence

**What**: Both handlers contain an identical 13-line block: load the stored TOTP or redirect, `limiter.check` with the "Too many wrong codes" page, `check(..)` the typed code, `limiter.fail` + `refused` on a wrong one, `limiter.succeed`. Only what happens after the code is accepted differs.

**Why it matters**: This is the security-critical gate of the account page; the fix for the limiter race (SEC-25) has to be applied to each copy, and a copy that drifts is an auth bug.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 One helper performs "require a valid second factor, rate-limited" and returns either the stored TOTP or the response to send; `disable` and `regenerate` (and, where it fits, `submit_code`) call it

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

verified_totp(state, client, session, typed) loads the stored TOTP, takes the rate-limited attempt and checks the code; it returns ControlFlow::Continue(totp) or Break(response). disable and regenerate both call it. submit_code stays separate, since its page, its "turned off meanwhile" case and its session handling differ.

<!-- SECTION:NOTES:END -->
