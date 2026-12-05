---
id: TASK-0238
title: 'ASYNC-5: Dispatcher flushes due groups one at a time, so a slow receiver stalls every other receiver and the dispatcher''s inputs'
status: To Do
assignee: []
created_date: '2026-12-05 20:07'
updated_date: '2026-12-05 20:30'
labels:
  - code-review-rust
  - async
dependencies: []
parent_task_id: 'TASK-0303'
modified_files:
  - crates/notify/src/dispatch.rs
priority: medium
ordinal: 1000
dedup_key: 'ASYNC-5:crates/notify/src/dispatch.rs:Dispatcher::flush_due'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/dispatch.rs:562-591` (`Dispatcher::flush_due`), the serial `self.send(batch, now).await` at `:574`, and the `select!` it runs outside of at `:452-457`

**What**: one `Wake::Due` runs `flush_due` to the end: it takes every group due at `now` (`Groups::due`, in `GroupKey` order, not per receiver) and awaits `Notifier::notify` for each, one after the other. Nothing else runs until the loop ends: the `select!` at the top of `run` is not polled, so no `Input::Transition`, `Input::Resolve` or `Input::Routes` is handled, and no cancellation check other than the per-iteration `is_cancelled`.

The cost per notification is bounded only by the receiver's own settings: a webhook or Alertmanager receiver that does not answer costs up to `(retries + 1) * timeout` plus backoff (defaults 3 x 10s + 3s = 33s; with `retries = 5`, 6 x timeout + 31s), an email receiver up to the SMTP `timeout` (30s). The default `group_by` is `[alertname, monitor]`, so one monitor down is one group: during an incident, N groups due against a receiver that hangs is N x 33s during which

- notifications to every other receiver due in the same flush wait their turn in `GroupKey` order (a pager behind a dead chat webhook, for example);
- after 256 queued inputs (`INPUT_CAPACITY`) every `DispatchHandle::transition` and `DispatchHandle::resolve` caller blocks, and `resolve` is what a monitor removal or pause waits on.

The module doc (`:22-24`) states that sends run one at a time and that a slow receiver delays the groups due after it; this finding is about how far that reaches: other receivers, and the ingestion of transitions.

**Why it matters**: ASYNC-5 (serial `.await` in a loop over independent items). Group sends are independent of each other: each has its own receiver, body and `SendLog`, and `last`/`groups` are only touched after a send returns. A single unreachable receiver delays alerts to every receiver, including the ones that work, at exactly the moment many monitors go down, and stalls alert ingestion behind it.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Due groups are sent with bounded concurrency, with at most one send in flight per receiver (so a receiver still sees its groups in a stable order) and an upper bound on sends in flight at once
- [ ] #2 A paused-clock test has one receiver whose notifier never answers and a second, healthy receiver with a group due at the same time, and asserts the healthy receiver is sent to while the first send is still in flight
- [ ] #3 A paused-clock test holds a send open and asserts DispatchHandle::transition and DispatchHandle::resolve for another monitor complete without waiting for it
- [ ] #4 Cancellation still bounds the run: no new send starts once cancelled, in-flight sends are abandoned unlogged as today, and cancelling_abandons_a_send_in_flight passes
<!-- AC:END -->
