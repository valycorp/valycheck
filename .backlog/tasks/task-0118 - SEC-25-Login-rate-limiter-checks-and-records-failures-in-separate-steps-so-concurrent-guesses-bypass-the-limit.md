---
id: TASK-0118
title: 'SEC-25: Login rate limiter checks and records failures in separate steps, so concurrent guesses bypass the limit'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:22'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0161'
modified_files:
  - crates/web/src/auth/limiter.rs
  - crates/web/src/auth.rs
  - crates/web/src/auth/second_factor.rs
priority: high
ordinal: 1000
dedup_key: 'SEC-25:crates/web/src/auth/limiter.rs:Limiter'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/auth/limiter.rs:46-70` (`Limiter::check` / `Limiter::fail`); callers `crates/web/src/auth.rs:353-362` (`login`), `crates/web/src/auth/second_factor.rs:130-139` (`submit_code`), `:247-252` (`disable`), `:275-280` (`regenerate`)

**What**: Every caller does `limiter.check(client, now)`, then awaits the slow verification (argon2 on a blocking thread, or store round-trips for a TOTP/recovery code), and only afterwards calls `limiter.fail(client, now)`. `check` reserves nothing, so every request that is in flight before the first five failures land sees `failures < MAX_FAILURES` and is admitted. A client that opens N connections and posts N guesses at once gets N guesses per window instead of 5.

**Why it matters**: The limiter is the only brute-force defence for the admin password and, with a stolen password, for the 6-digit TOTP code (three steps are accepted, so each guess has a 3-in-10^6 chance; a few thousand concurrent guesses per 15-minute window makes that practical). The module docs promise "a stolen password does not buy unlimited code guesses". No test exercises concurrent attempts.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The limiter exposes one atomic operation that counts an attempt before verification starts (reserve, then clear or keep on the outcome), and `login`, `submit_code`, `disable` and `regenerate` use it
- [x] #2 A test fires more than MAX_FAILURES concurrent wrong logins from one address and asserts at most MAX_FAILURES reach verification
- [x] #3 Same test for `/login/code` with a pending second factor

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

Limiter::attempt reserves the failure before verification; Attempt::fail/succeed/release settle it (drop keeps it). login, submit_code, and (via the verified_totp helper) disable and regenerate use it. Tests: auth::tests::concurrent_wrong_logins_reach_verification_at_most_max_failures_times and auth::tests::totp::concurrent_wrong_codes_reach_verification_at_most_max_failures_times, plus limiter unit test attempts_in_flight_count_before_their_outcome.

<!-- SECTION:NOTES:END -->
