---
id: TASK-0084
title: 'PERF-16: Dispatcher::last keeps one SendLog per receiver and group forever'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:16'
labels:
  - code-review-rust
  - perf
dependencies: []
parent_task_id: 'TASK-0156'
modified_files:
  - crates/notify/src/dispatch.rs
priority: low
ordinal: 1000
dedup_key: 'PERF-16:crates/notify/src/dispatch.rs:Dispatcher::send'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/dispatch.rs:291` (field), `:530` (insert), `:363` (full scan)

**What**: `last: BTreeMap<(String, GroupKey), SendLog>` gains an entry on every first successful send of a (receiver, group) pair and no code path removes one: not when the group's last alert resolves and the group is dropped (`Groups::flushed`), not when `regroup` swaps in routes that no longer produce the key, not when a receiver is removed. Each entry holds two fingerprint sets. `group()` additionally scans every value (`self.last.values().any(..)`) for each resolved muted alert. Restore only loads sends "that still reported something firing", so the in-memory map is strictly larger than what a restart would rebuild.

**Why it matters**: PERF-16 / SEC-33: a map with no size cap or eviction. Group keys embed label values (by default the monitor name), so the map grows with every monitor that ever alerted, including renamed and deleted ones, for the life of the process. Slow growth, but unbounded, and the stale entries also keep the `told()` scan linear in history rather than in open alerts.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 An entry is removed (or replaced by nothing) once its send reported nothing firing and its group is gone, matching what `last_sends` would restore
- [x] #2 Entries whose key no longer exists after `regroup` are dropped, without changing the documented no-renotify behaviour for keys that persist
- [x] #3 A test fires and resolves an alert and asserts the dispatcher holds no log entry for the finished group

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.04; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0156: flush_due drops the (receiver, group) log entry once the group is gone and its last send reported nothing firing; regroup retains only entries whose (receiver, key) the new routes give some regrouped alert (Groups::keys), so persisting keys keep no-renotify. Tests: a_finished_group_leaves_no_log_entry, new_routes_drop_the_log_of_groups_they_no_longer_give.

<!-- SECTION:NOTES:END -->
