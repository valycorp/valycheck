---
id: TASK-0257
title: 'TIME-6: AlertmanagerNotifier reads Timestamp::now itself for endsAt instead of the dispatcher''s clock'
status: Done
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-06 09:13'
labels:
  - code-review-rust
  - time
dependencies: []
parent_task_id: 'TASK-0303'
modified_files:
  - crates/notify/src/alertmanager.rs
  - crates/notify/src/dispatch.rs
priority: low
ordinal: 1000
dedup_key: 'TIME-6:crates/notify/src/alertmanager.rs:AlertmanagerNotifier'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/alertmanager.rs:82` (`now: fn() -> Timestamp`), `:90` (`now: Timestamp::now`), `:97-99` (`Notifier::notify`)

**What**: the `endsAt` of a firing alert is `later(now, ends_after)`, with `now` read from the wall clock inside the notifier, through a private function pointer. The dispatcher that called the notifier has a `Clock` (`dispatch.rs:196-248`) and read it for this very flush (`flush_due`, `:563`); that reading is what `SendLog::at` records, but `Notification` does not carry it, so the notifier takes its own.

**Why it matters**: TIME-6 (no clock reads in the middle of business logic). The one clock the crate injects does not reach the one place that puts a timestamp on the wire to another system. Under the test `Clock` (`Clock::starting_at`, or the scheduler's), `endsAt` still comes from the real time, so the notifier's tests have to reach into the private field (`alertmanager.rs:158-164`) to pin it, a dependant cannot drive it, and in production the two readings differ by however long the sends before this one in the same flush took. The value itself is not critical (5h by default), but the same field would be read for anything time-based added to the notifier later.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 AlertmanagerNotifier receives the send time from the caller (the Notification, or a Clock handed to it by the dispatcher's owner) and no longer reads the wall clock or keeps a private now function pointer
- [x] #2 The existing tests get their endsAt from the injected time without setting a private field, and one runs the notifier under Clock::starting_at and asserts endsAt follows that clock

<!-- AC:END -->
