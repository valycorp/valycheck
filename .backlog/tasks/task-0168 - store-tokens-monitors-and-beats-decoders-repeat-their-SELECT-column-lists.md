---
id: TASK-0168
title: 'store: tokens, monitors and beats decoders repeat their SELECT column lists'
status: Done
assignee: []
created_date: '2026-12-01 22:33'
updated_date: '2026-12-02 20:03'
labels:
  - code-review-rust
  - duplication
dependencies: []
parent_task_id: 'TASK-0174'
modified_files:
  - crates/store/src/tokens.rs
  - crates/store/src/monitors.rs
  - crates/store/src/beats.rs
  - crates/store/src/rollup.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/tokens.rs` (tokens, token_by_hash), `crates/store/src/monitors.rs` (two monitor SELECTs), `crates/store/src/beats.rs` and `crates/store/src/rollup.rs` (both feed `beats::decode`)

**What**: The same unchecked contract TASK-0130 removed from alerts.rs remains at smaller scale: each of these decoders reads columns by name, and the SELECT lists feeding it are written out more than once (two copies each, one of them across files). Left out of TASK-0130, whose acceptance criteria and modified files covered alerts.rs only.

**Why it matters**: A column added to one of these decoders compiles and fails only when the missed query runs, with a ColumnNotFound database error.

**Origin**: discovered during TASK-0159 while fixing TASK-0130.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Each of these decoders has its column list defined once beside it (as select_alerts! does) and every query feeding it uses that definition; query text on the wire is unchanged

<!-- AC:END -->
