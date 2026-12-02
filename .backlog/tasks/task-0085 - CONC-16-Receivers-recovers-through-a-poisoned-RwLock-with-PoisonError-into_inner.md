---
id: TASK-0085
title: 'CONC-16: Receivers recovers through a poisoned RwLock with PoisonError::into_inner'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:20'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0152'
modified_files:
  - src/app/alerting.rs
priority: medium
ordinal: 1000
dedup_key: 'CONC-16:src/app/alerting.rs:Receivers'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app/alerting.rs:113`, `src/app/alerting.rs:123`

**What**: `Receivers::current` and `Receivers::replace` call `.read()` / `.write()` with `.unwrap_or_else(PoisonError::into_inner)`. The comment argues a swap is a single assignment; CONC-16 names exactly that argument as not an exemption, because nobody rechecks it when the critical section grows.

**Why it matters**: A panic while holding the lock is carried on past instead of failing the task through the supervised path. `Arc<RwLock<Arc<Senders>>>` read on every notification and replaced wholesale on reload is also the shape a `tokio::sync::watch` or `arc-swap` holds with no poisoning to bypass.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 No PoisonError::into_inner on the receivers lock: either propagate with expect("... poisoned") or replace the RwLock with a watch channel / ArcSwap that has no poisoning
- [x] #2 Reload and notify behaviour is unchanged, covered by a test

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0152: Receivers holds a tokio watch::Sender<Arc<Senders>> (no poisoning); replace merges under send_modify. Covered by a_reload_keeps_the_dropped_receivers_and_sends_count_by_receiver.

<!-- SECTION:NOTES:END -->
