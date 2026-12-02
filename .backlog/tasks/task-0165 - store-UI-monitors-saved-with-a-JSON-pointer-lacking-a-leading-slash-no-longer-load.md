---
id: TASK-0165
title: 'store: UI monitors saved with a JSON pointer lacking a leading slash no longer load'
status: To Do
assignee: []
created_date: '2026-12-01 22:26'
updated_date: '2026-12-02 19:53'
labels:
  - code-review-rust
  - api-design
dependencies: []
parent_task_id: 'TASK-0174'
modified_files:
  - crates/store/src/monitors.rs
  - crates/core/src/assertion.rs
priority: medium
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/monitors.rs:44`

**What**: TASK-0108 made `Assertion::JsonPointer`'s pointer a validated `JsonPointer` (empty or `/`-prefixed, `~` only as `~0`/`~1`). Before it, the web form accepted any trimmed text, so a UI monitor saved earlier may hold `"pointer": "status"` in its `check_json`. Loading that row now fails `serde_json::from_str` and surfaces as `Error::corrupt("check_json", ..)`.

**Why it matters**: A monitor that was merely permanently down (`no JSON value at status`) becomes a row the store refuses to read, which may break listing or scheduling UI monitors until it is fixed by hand. MQTT and SMTP rows are not affected: the form already refused their invalid combinations through `check_rules`.

**Origin**: discovered during TASK-0158 while fixing TASK-0108.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A stored check whose JSON pointer no longer parses is migrated (e.g. a leading / added) or reported per monitor without breaking the others
- [ ] #2 A test loads a check_json row holding pointer "status"
<!-- AC:END -->
