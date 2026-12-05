---
id: TASK-0196
title: 'API-2: Monitor exposes public fields while its rules are only applied by callers that remember check_rules()'
status: To Do
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:16'
labels:
  - code-review-rust
  - api
dependencies: []
parent_task_id: 'TASK-0224'
modified_files:
  - crates/core/src/monitor.rs
priority: medium
ordinal: 1000
dedup_key: 'API-2:crates/core/src/monitor.rs:Monitor'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/monitor.rs:111-129 (pub fields), crates/core/src/monitor.rs:148-155 (check_rules), crates/core/src/monitor.rs:177-179 (blank-name rule only in TryFrom<MonitorDef>)`

**What**: `Monitor` documents invariants (interval at least `MIN_INTERVAL`, labels pass `check_labels`, name not blank, check passes its rules) but every field is `pub` and the only enforcement is `TryFrom<MonitorDef>` (the TOML path) plus whoever remembers to call `Monitor::check_rules()`. The blank-name rule is not even in `check_rules`; it sits in `TryFrom<MonitorDef>` alone, so any other constructor has to restate it. The type doc's claim that a deserialized monitor always passes `check_rules` holds for one of the construction paths only.

**Why it matters**: API-2: a type that encodes an invariant must enforce it; a public field lets any caller bypass the check and leaves every construction site re-checking. `crates/store/src/monitors.rs:42-58` (`decode`) builds a `Monitor` field by field from a database row and does not call `check_rules()`, so a stored interval below one second, a reserved or `__`-prefixed label, or two labels that collapse to one Prometheus name reach the scheduler and `/metrics` unchecked. `crates/web/src/manage/form.rs:489-491` shows the other cost: the form must build the literal and then remember the call.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A `Monitor` whose interval is below `MIN_INTERVAL`, whose name is blank or whose labels fail `check_labels` cannot be constructed outside `crates/core` (private fields with accessors and one fallible constructor, or field types that carry the rules such as a validated labels type and a monitor-interval type)
- [ ] #2 The blank-name rule and the interval/label rules are applied by the same single constructor, used by the TOML path, the web form and the store's row decoding
- [ ] #3 A test shows that building a monitor from parts with a 500ms interval, a `kind` label or a blank name returns the rule error on every construction path the crate offers
<!-- AC:END -->
