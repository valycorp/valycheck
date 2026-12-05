---
id: TASK-0256
title: 'READ-4: the doc comment that describes compare() is attached to MAX_SHOWN'
status: To Do
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-05 20:30'
labels:
  - code-review-rust
  - structure
dependencies: []
parent_task_id: 'TASK-0300'
modified_files:
  - crates/core/src/assert.rs
priority: low
ordinal: 1000
dedup_key: 'READ-4:crates/core/src/assert.rs:MAX_SHOWN'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/assert.rs:150-155` (`MAX_SHOWN`), `:169` (`compare`)

**What**: The `///` block above `const MAX_SHOWN` opens with two lines that describe `compare`: "Whether `actual op expected` holds; the error is why not, naming the value `subject`: `/status is "down", expected == "ok"`." They are followed by the const's own three sentences. `compare`, defined nineteen lines lower, has no doc of its own.

**Why it matters**: READ-4. The const's rustdoc states a function's contract and the function's contract is only found by reading the const's doc; the two reads as one paragraph about one item, and the reader has to work out where one ends. The comment block is the only place the format of a down reason's `subject` prefix is specified for `compare` itself (`Assertion::evaluate`'s doc lists the resulting strings). Nothing is wrong in the content; it is attached to the wrong item.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The two lines that describe compare() sit on compare, and MAX_SHOWN keeps only the sentences about the bound and why it exists
<!-- AC:END -->
