---
id: TASK-0287
title: 'ARCH-1: rollup.rs holds 587 lines of production code: the level model, the per-backend steps, the jobs and the chart query in one file'
status: Done
assignee: []
created_date: '2026-12-05 20:17'
updated_date: '2026-12-06 01:19'
labels:
  - code-review-rust
  - architecture
dependencies: []
parent_task_id: 'TASK-0305'
modified_files:
  - crates/store/src/rollup.rs
priority: low
ordinal: 1000
dedup_key: 'ARCH-1:crates/store/src/rollup.rs:rollup'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/rollup.rs` (lines 1 to 587 are production code; the file runs to 961 with its tests)

**What**: the module is past the 500-line mark for production code alone and carries four separable parts:

- the model: `Level`, `ChartRange`, `Bucket`, `RollupReport`, `PruneReport`, the `*_US` constants and the `per_level!` / `select_rollups_from!` macros;
- the backend steps that `rollup_steps!` compiles into the `sqlite` and `postgres` modules, with their two `begin_exclusive` functions;
- the public jobs `Store::roll_up` and `Store::prune`, which dispatch on the pool;
- the chart read path, `Store::rollups`, which is a query and not a job at all.

The theme is one, so this is not a module of unrelated concerns; the cost is navigation. A reader of the chart query passes 450 lines of job machinery, and the per-backend modules are nested inside the file that also defines what they share. Every other module in the crate is under 350 lines of production code.

**Judgment**: `AGENTS.md` prefers existing patterns over new abstractions, so this is a file split and nothing more: `rollup.rs` plus a `rollup/` directory with the steps (or the chart query) in their own file, keeping the `store_tests!` suite where it is.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 No file under crates/store/src holds more than 500 lines of production code
- [x] #2 The chart query (ChartRange, bucket_width, Store::rollups) or the per-backend step modules live in their own file, with the tests still discovered by the crate's SUITE
- [x] #3 ops verify and ops test pass with no behavioural change

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
File split only. The `rollup_steps!` macro and its `sqlite` and `postgres` modules moved verbatim to crates/store/src/rollup/steps.rs; the model, the jobs and the chart query stay in rollup.rs with the `store_tests!` suite, which is still in the crate's SUITE. Production lines by the task's own measure (the line before the first `#[cfg(test)]`): rollup.rs 321, rollup/steps.rs 295; the largest other file in crates/store/src is monitors.rs at 345. What the move needed beyond the cut: `roll_level`, `prune`, `rollups_of_rollups` and `postgres::LOCK` are `pub(crate)` because the jobs and the tests now reach them from the parent; the two backend modules are `pub(super)`; the range-read statements are the `beats_in_window!` / `rollups_in_window!` macros so the plan test runs the real SQL. `ops verify`, `ops test` and `ops test-ignored` pass.
<!-- SECTION:NOTES:END -->
