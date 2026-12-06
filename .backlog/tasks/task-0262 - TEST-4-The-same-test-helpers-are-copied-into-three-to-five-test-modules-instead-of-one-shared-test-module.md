---
id: TASK-0262
title: 'TEST-4: The same test helpers are copied into three to five test modules instead of one shared test module'
status: Done
assignee: []
created_date: '2026-12-05 20:09'
updated_date: '2026-12-06 08:54'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0304'
modified_files:
  - crates/notify/src/alert.rs
  - crates/notify/src/group.rs
  - crates/notify/src/webhook.rs
  - crates/notify/src/alertmanager.rs
  - crates/notify/src/template.rs
  - crates/notify/src/receiver.rs
  - crates/notify/src/route.rs
  - crates/notify/src/maintenance.rs
  - crates/notify/src/dispatch.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-4:crates/notify/src/dispatch/fake.rs:test helpers'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/alert.rs:274-276`, `crates/notify/src/group.rs:320-322`, `crates/notify/src/webhook.rs:201-203`, `crates/notify/src/alertmanager.rs:121-123`, `crates/notify/src/template.rs:308-310` (`fn at`); `crates/notify/src/template.rs:342-349`, `crates/notify/src/webhook.rs:230-237`, `crates/notify/src/receiver.rs:309-316`, `crates/notify/src/alertmanager.rs:144-156` (`fn parse` and its local `struct File`); `crates/notify/src/alert.rs:278-280`, `crates/notify/src/route.rs:626-628`, `crates/notify/src/maintenance.rs:431-433` (`fn labels`)

**What**: three helpers are defined again in each test module that needs them.

- `fn at(secs: i64) -> Timestamp`, five identical copies.
- `fn parse(toml: &str) -> Result<Receiver, String>` with its local `#[derive(Deserialize)] struct File { receiver: Vec<NamedReceiver> }`, three identical copies, plus a fourth variant in alertmanager.rs.
- `fn labels(pairs: &[(&str, &str)]) -> Labels`, three identical copies.

**Why it matters**: TEST-4 (shared setup through helper functions when the setup is identical across three or more tests). The copies are small and the tests that use them are clear, so the cost is not readability; it is that a change to the monitor or receiver TOML shape, or to the epoch the tests use, has to be made in each copy, and the duplicates have already started to differ (the fourth `parse` returns an `AlertmanagerReceiver`). The crate already has the place for them: a `#[cfg(test)]` module beside `dispatch::fake`.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 at, parse and labels are defined once in a cfg(test) module of the crate and each test module imports them; no test module defines its own copy
- [x] #2 The existing tests are unchanged in what they assert and pass

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed in TASK-0304: at, labels, receivers and parse live once in the cfg(test) module crates/notify/src/test_support.rs (receivers is the every-receiver form the receiver tests used; parse the first-receiver form, which the alertmanager tests now match on). The assertions of the existing tests are unchanged and ops test passes.
<!-- SECTION:NOTES:END -->
