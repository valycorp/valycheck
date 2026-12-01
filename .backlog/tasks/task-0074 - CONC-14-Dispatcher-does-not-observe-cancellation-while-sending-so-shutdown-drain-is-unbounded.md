---
id: TASK-0074
title: 'CONC-14: Dispatcher does not observe cancellation while sending, so shutdown drain is unbounded'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:16'
labels:
  - code-review-rust
  - conc
dependencies: []
parent_task_id: 'TASK-0156'
modified_files:
  - crates/notify/src/dispatch.rs
priority: medium
ordinal: 1000
dedup_key: 'CONC-14:crates/notify/src/dispatch.rs:Dispatcher::run'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/dispatch.rs:386` (`run`), `:495` (`flush_due`), `:512` (`send`)

**What**: `run` checks `cancel.cancelled()` only in the `select!` at the top of the loop. `Wake::Due => self.flush_due().await` and `Wake::Input(..) => self.handle(input).await` run outside it. `flush_due` iterates every due group and awaits `notifier.notify` for each, serially, without looking at the token. One webhook send may take `(retries + 1) * timeout` plus backoff (defaults: 3 x 10s + 3s; with `retries = 5`: 6 x timeout + 31s, and `timeout` has no upper bound); an SMTP send is bounded only by lettre's per-operation default. With several groups due (a restart restores every open group as due at once, see the module doc), the wait multiplies.

**Why it matters**: CONC-14 ("bound the drain"). After SIGTERM the dispatcher task keeps the process alive for minutes when a receiver is down or slow, which is exactly when many groups are due. An orchestrator's grace period (10s docker, 30s k8s) expires and SIGKILLs the process mid-send, after `notify` may have succeeded but before `record_send` ran, so the restart notifies again.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A cancelled token ends `Dispatcher::run` within a bounded time even while a send is in flight (e.g. race the send against `cancel.cancelled()` and stop iterating due groups once cancelled)
- [x] #2 A send abandoned at shutdown is treated as not done, so it is not recorded as a successful send
- [x] #3 A paused-clock test cancels during a hanging `Notifier::notify` and asserts `run` returns

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.04; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0156: Dispatcher::send races Notifier::notify against the cancel token and returns None when cancelled (send abandoned, not logged, group not marked flushed); flush_due stops iterating due groups once cancelled; run returns after any wake once cancelled. Store writes (save_alert/record_send) stay un-raced: they are local DB writes. Test: dispatch::tests::cancelling_abandons_a_send_in_flight (paused clock, hanging notifier).

<!-- SECTION:NOTES:END -->
