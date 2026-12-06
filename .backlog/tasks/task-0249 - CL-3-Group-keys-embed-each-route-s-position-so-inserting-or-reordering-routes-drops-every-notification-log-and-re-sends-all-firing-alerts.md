---
id: TASK-0249
title: 'CL-3: Group keys embed each route''s position, so inserting or reordering routes drops every notification log and re-sends all firing alerts'
status: Done
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-06 09:09'
labels:
  - code-review-rust
  - cl
dependencies: []
parent_task_id: 'TASK-0303'
modified_files:
  - crates/notify/src/route.rs
  - crates/notify/src/group.rs
  - crates/notify/src/dispatch.rs
priority: medium
ordinal: 1000
dedup_key: 'CL-3:crates/notify/src/group.rs:GroupKey::of'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/route.rs:417-424` (`Route::path`), `crates/notify/src/group.rs:42-62` (`GroupKey::of`), `crates/notify/src/dispatch.rs:532-546` (`Dispatcher::regroup`), `:471-507` (`restore`)

**What**: a `GroupKey` is `<route path>:{...}`, and a route's path is its 1-based position among its siblings ("Stable while the file's routes are"). The send log (`Dispatcher::last`, and the `notifications` rows restored by `last_sends`) is keyed by `(receiver, GroupKey)`.

`regroup` keeps a log entry only when the new routes produce the same key for some alert (`live`), and a group with no log is notified as soon as something in it fires (`needs_update(None, ..)`). So adding one `[[route]]` before the others, or moving one, shifts the path of every route after it: every key changes, every log entry is dropped, and every firing alert is sent again to the receiver that already has it, at once (its group is due immediately because the alert is older than `group_wait`). The same happens on a restart after such an edit, because the stored log rows carry the old keys. Reordering routes that have different matchers can be a real configuration change; adding a first `continue = true` route, or a new team route above the default, need not change where any alert goes.

The plan documents the key format (plans/PLAN.md, 2026-11-29: key `<route path>:{label="value",...}`) and `DispatchHandle::set_routes` documents that a group whose key and receiver are unchanged keeps its log. Neither says that the key moves when a sibling is inserted above it.

**Why it matters**: CL-3 (an implicit assumption). The dispatch logic assumes a group's key identifies the same group across a reload and a restart; it identifies a position in a list. A routine edit to the routes re-notifies every alert that is firing, to every receiver, which for a paging receiver is a page storm during an ongoing incident.

Changing the key is a change to a recorded plan decision, so the fix should record the new decision in plans/PLAN.md.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A group keeps its identity, and so its notification log, when a route is inserted before it or sibling routes are reordered without changing what the route matches or where it sends; a test adds a route above an existing one through DispatchHandle::set_routes with an alert already notified and asserts nothing is sent again
- [x] #2 Stored notification rows written before the change still suppress a repeat after a restart: a test restarts the dispatcher on a store whose log rows were written under the old keys and asserts no new send (or a migration is described if the stored format changes)
- [x] #3 plans/PLAN.md records the group key decision that replaces the route position, with its date

<!-- AC:END -->
