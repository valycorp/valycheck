---
id: TASK-0260
title: 'API-17: Groups::keys takes no receiver and computes from its arguments; it is a free function inside the impl block'
status: To Do
assignee: []
created_date: '2026-12-05 20:09'
updated_date: '2026-12-05 20:30'
labels:
  - code-review-rust
  - api
dependencies: []
parent_task_id: 'TASK-0303'
modified_files:
  - crates/notify/src/group.rs
  - crates/notify/src/dispatch.rs
priority: low
ordinal: 1000
dedup_key: 'API-17:crates/notify/src/group.rs:Groups::keys'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/group.rs:237-241` (`Groups::keys`), its one call at `crates/notify/src/dispatch.rs:542`

**What**: `Groups::keys(routes: &RouteTree, alert: &Alert) -> Vec<(String, GroupKey)>` is an associated function of `Groups` that never looks at a `Groups` value: it matches `alert` against `routes` and builds each group's key. It is called as `Groups::keys(&self.routes, alert)` from `Dispatcher::regroup`, next to two other free functions in the same module (`needs_update`, `later`).

**Why it matters**: API-17 (associated functions construct the type; general computation is a free function). The `Groups::` qualifier suggests the answer depends on the groups, and it does not: a reader has to open it to learn that it is pure. `fn group_keys(routes, alert)` in `group.rs` says so at the call site. Low: a rename and one call site.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Groups::keys is a module-level function in group.rs (or a method that uses the receiver), and regroup calls it without the Groups:: qualifier
<!-- AC:END -->
