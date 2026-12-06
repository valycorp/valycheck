---
id: TASK-0255
title: 'TEST-6: The dispatcher''s store-failure branches are documented but never exercised: both test stores always succeed'
status: Done
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-06 08:54'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0304'
modified_files:
  - crates/notify/src/dispatch/tests.rs
  - crates/notify/src/dispatch/fake.rs
priority: medium
ordinal: 1000
dedup_key: 'TEST-6:crates/notify/src/dispatch.rs:Dispatcher::restore'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/dispatch.rs:479` (`last_sends`), `:481-484` (`open_alerts`), `:496-499` (`latest_alerts`) in `restore`; `:551-553` in `update`; `:609-616` in `send`; also `:241-247` (`Clock::instant` overflow arms) and `:461` (`Wake::Input(None)`)

**What**: every `AlertStore` method documents what the dispatcher does when the store call fails: the alert's new state is kept in memory only, a failed `open_alerts` starts the run with no open alerts, a failed `latest_alerts` leaves resolutions untold, a failed `record_send` keeps the send in memory only, a failed `last_sends` re-notifies every group. No test drives any of them. The two fakes, `Memory` (`dispatch/tests.rs:15-70`) and `SendHistory` (`dispatch/fake.rs`), return `Ok` from every method, and the one test on the real `Store` (`the_store_keeps_what_the_dispatcher_restores`) only checks the happy path.

The same goes for the fallbacks in `Clock::instant` (a deadline past what an `Instant` can hold) and for `Wake::Input(None)`, the path that keeps flushing after the last handle is dropped.

**Why it matters**: TEST-6 (test error paths, not just happy paths). These branches decide what alerting does when SQLite is failing, which is the one situation in which the in-memory and stored views of an alert diverge. Each is a single `unwrap_or_else` or `if let Err` away from regressing into a panic, an early return that skips grouping, or a restore that stops halfway, and nothing would fail. The module doc on `AlertStore` makes these behaviours part of the crate's contract.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 An AlertStore fake for the dispatcher tests can be told, per method, to return an error
- [x] #2 A test per documented behaviour: a failed save_alert keeps the alert grouped and open in memory; a failed open_alerts starts with no open alerts and still alerts on a new transition; a failed latest_alerts sends no resolution; a failed record_send keeps the send as the group's last so it is not sent again before the next interval; a failed last_sends notifies every firing group again
- [x] #3 A test covers the last handle being dropped: the dispatcher keeps flushing groups due afterwards

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed in TASK-0304: Memory (crates/notify/src/dispatch/tests.rs) gains a Fails switch, per AlertStore method, and six dispatcher tests cover the five documented store failures and the last handle being dropped. Clock::instant's overflow fallbacks are not reachable on a 64-bit host; tracked in TASK-0312.
<!-- SECTION:NOTES:END -->
