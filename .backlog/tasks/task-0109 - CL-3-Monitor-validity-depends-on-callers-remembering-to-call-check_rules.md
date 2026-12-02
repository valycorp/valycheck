---
id: TASK-0109
title: 'CL-3: Monitor validity depends on callers remembering to call check_rules'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:25'
labels:
  - code-review-rust
  - cognitive-load
dependencies: []
parent_task_id: 'TASK-0158'
modified_files:
  - crates/core/src/monitor.rs
priority: low
ordinal: 1000
dedup_key: 'CL-3:crates/core/src/monitor.rs:Monitor'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/monitor.rs:107-151`, `:168-186`

**What**: `Monitor` implements `Deserialize` through `TryFrom<MonitorDef>`, which checks only that the name is not blank. The remaining rules (interval >= `MIN_INTERVAL`, `Check::check_rules`, `check_labels`) live in a separate `Monitor::check_rules` whose doc says "`valycheck.toml` and the web forms both apply them, so a monitor breaks them nowhere". That is a convention upheld by two call sites today (`src/config.rs:328`, `crates/web/src/manage/form.rs:483`); the type itself has all-`pub` fields and a deserialized `Monitor` that was never checked is indistinguishable from one that was.

**Why it matters**: CL-3: make preconditions explicit via types or guard clauses rather than relying on undocumented/convention-only invariants. A third construction path (an import, an API endpoint, a backup restore) that deserializes a `Monitor` and forgets the second call will run sub-second intervals or publish metrics with reserved/colliding label names. Since deserialization already goes through `TryFrom<MonitorDef>`, the rules can run there for free.

Minor, same function: the message at `crates/core/src/monitor.rs:146` hardcodes "1s" instead of formatting `MIN_INTERVAL`, so the text drifts if the constant changes.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `TryFrom<MonitorDef> for Monitor` applies the same rules as `Monitor::check_rules`, so a deserialized `Monitor` is always rule-abiding (or an equivalent single validated construction path exists)
- [x] #2 The web form path still reports rule violations per monitor; `src/config.rs` no longer needs a separate `check_rules` pass (or keeps it only for cross-monitor rules)
- [x] #3 The minimum-interval message is derived from `MIN_INTERVAL`

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.03; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0158: TryFrom<MonitorDef> runs Monitor::check_rules and prefixes errors with "monitor `name`: ", so src/config.rs dropped its separate pass (existing config tests pass unchanged). Web form still calls check_rules. MIN_INTERVAL message derived from a const Interval.

<!-- SECTION:NOTES:END -->
