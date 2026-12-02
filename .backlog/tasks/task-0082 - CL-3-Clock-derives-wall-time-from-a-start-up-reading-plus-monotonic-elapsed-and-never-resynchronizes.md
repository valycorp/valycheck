---
id: TASK-0082
title: 'CL-3: Clock derives wall time from a start-up reading plus monotonic elapsed and never resynchronizes'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:16'
labels:
  - code-review-rust
  - cl
dependencies: []
parent_task_id: 'TASK-0156'
modified_files:
  - crates/notify/src/dispatch.rs
priority: medium
ordinal: 1000
dedup_key: 'CL-3:crates/notify/src/dispatch.rs:Clock'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/dispatch.rs:155-192` (`Clock`), used at `:374`, `:410`, `:470`, `:488`, `:496`

**What**: `Clock::system()` reads `Timestamp::now()` once and from then on `Clock::now()` is `origin + tokio Instant elapsed`. It assumes, without saying so, that the wall clock at start-up was right and that the monotonic clock and the wall clock advance together for the life of the process. Neither holds in general: a host with no RTC (a Raspberry Pi, a fresh VM or container) starts before NTP has stepped the clock, so `origin` is wrong by an arbitrary amount for the whole run; and the monotonic clock does not advance while a VM is paused or a host is suspended, so the dispatcher's time falls behind permanently. Meanwhile transitions arrive stamped by the scheduler's own wall-clock readings, and `Notification::test` and `AlertmanagerNotifier` call `Timestamp::now` directly.

**Why it matters**: The dispatcher's `now` decides whether a maintenance window covers an alert (`group` -> `Windows::covering(labels, now)`), is written to the send log as `SendLog::at`, and is compared with `alert.started_at()` (a real wall-clock time) for `group_wait`. With a skewed clock, windows mute and unmute at the wrong time, the notification log shows wrong times, and alerts that "started in the future" wait an extra skew before first notifying. The design is sound for tests under a paused tokio clock; the unstated invariant is the problem in production (CL-3; TIME-6 is satisfied by the injection itself).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The production clock reads real wall time for `now()` (or periodically re-anchors `origin`), while tests keep a deterministic clock tied to tokio's paused time
- [x] #2 Timer deadlines (`Clock::instant`) are still computed against tokio's monotonic clock
- [x] #3 The remaining assumption, if any, is documented on `Clock`

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.04; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0156: Clock is now Clock(Source) with Source::System (reads Timestamp::now() on every call) and Source::Tokio { origin, start } (tests, follows paused tokio time). Clock::instant computes Instant::now() + (at - now()), so deadlines stay tokio-monotonic. The remaining assumption (a wall-clock step while sleeping shifts that one wake-up, corrected on the next) is documented on Clock.

<!-- SECTION:NOTES:END -->
