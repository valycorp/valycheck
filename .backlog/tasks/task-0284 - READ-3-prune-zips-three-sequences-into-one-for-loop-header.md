---
id: TASK-0284
title: 'READ-3: prune zips three sequences into one for-loop header'
status: Done
assignee: []
created_date: '2026-12-05 20:17'
updated_date: '2026-12-06 01:19'
labels:
  - code-review-rust
  - readability
dependencies: []
parent_task_id: 'TASK-0305'
modified_files:
  - crates/store/src/rollup.rs
priority: low
ordinal: 1000
dedup_key: 'READ-3:crates/store/src/rollup.rs:prune'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/rollup.rs:433` (in the `prune` step that `rollup_steps!` writes for each backend)

**What**: `for ((sql, cutoff), total) in DELETES.into_iter().zip(cutoffs).zip(&mut deleted) {` builds a two-level `zip` in the header of a `for` loop and destructures the nested tuple in the pattern. The reader has to unpack the pairing (statement, its cutoff, the counter it adds to) while also reading the loop body, which opens a transaction and loops over batches.

**Why it matters**: the pairing is the one fact the loop depends on, and it is stated only by the shape of the tuple. Binding the zipped iterator to a name first says what is being iterated; a small named struct per table (`table`, `sql`, `cutoff`, `deleted`) or indexing `cutoffs` and `deleted` by the same position states it outright.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The for header iterates a named binding (or an indexed table of the three deletes) and carries no iterator chain
- [x] #2 prune's behaviour and its tests are unchanged

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
`prune` (crates/store/src/rollup/steps.rs) binds the zipped iterator to `tables` before its loop: `let tables = super::DELETES.into_iter().zip(cutoffs).zip(&mut deleted);` then `for ((sql, cutoff), total) in tables`. The header carries no iterator chain and the name says what is iterated. The indexed-table shape the task also allows is not available here: the workspace denies `clippy::indexing_slicing` (tried it; `ops verify` rejected `DELETES[table]`). `DELETES` moved from inside the function to the module so the query-plan test can explain the real statements. Behaviour and tests unchanged: the prune tests pass on SQLite (`ops test`) and Postgres (`ops test-ignored`).
<!-- SECTION:NOTES:END -->
