---
id: TASK-0265
title: 'TEST-11: URL-credential tests in redis and mqtt discard the outcome of the run they inspect'
status: To Do
assignee: []
created_date: '2026-12-05 20:10'
updated_date: '2026-12-05 20:30'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0302'
modified_files:
  - crates/checks/src/redis.rs
  - crates/checks/src/mqtt.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-11:crates/checks/src/redis.rs:the_url_asks_for_auth_and_a_database'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/redis.rs:316-318` (`the_url_asks_for_auth_and_a_database`), `crates/checks/src/mqtt.rs:523-535` (`the_url_logs_in`)

**What**: Both tests check which bytes a URL with credentials makes the check send, and throw the outcome of `run` away: `run(&check(..)).await;` at `redis.rs:317`, and three times in `mqtt.rs` (`:525`, `:531`, with the same shape). The only assertions read the server's record of what it received. The fixture servers answer well in every case (`+OK`, `+PONG`; `CONNACK_OK`), so the check is expected to be up, but no test says so.

**Why it matters**: If the exchange breaks after the command is sent (the reply is misread, AUTH or the login is judged refused, the CONNECT flags are set and then the reply mishandled), these tests stay green because the bytes still went out. One `assert_eq!(outcome.verdict, Verdict::Up, "{outcome:?}")` per run ties the sent bytes to a check that actually passed. `mqtt::an_accepted_connection_is_up` (`mqtt.rs:506-520`) already does both and is the model.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Every `run` in `the_url_asks_for_auth_and_a_database` and `the_url_logs_in` has its outcome asserted to be up (`Verdict::Up`, with the outcome in the message)
- [ ] #2 The existing assertions on the bytes the server received are unchanged
<!-- AC:END -->
