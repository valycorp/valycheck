---
id: TASK-0378
title: 'store: release clippy fails with large_futures on every bounded(async { ... }) call, so ops qa stops at release-lint'
status: Done
assignee: []
created_date: '2026-12-13 00:08'
updated_date: '2026-12-13 00:20'
labels:
  - code-review-rust
  - PERF
dependencies: []
parent_task_id: 'TASK-0381'
modified_files:
  - crates/store/src/lib.rs
  - crates/store/src/rollup/steps.rs
  - crates/store/src/admin.rs
  - crates/store/src/beats.rs
priority: high
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/lib.rs:259` (`Store::bounded`), `crates/store/src/rollup/steps.rs:267` and `:300` (`bounded`), and their callers in `crates/store/src/admin.rs`, `beats.rs` and the rest of the store

**What**: `cargo clippy --release --workspace --all-targets --all-features -- -D warnings` (the `release-lint` leg of `ops qa`) fails with clippy::large_futures in valycheck-store: 14 errors in the lib and 65 in lib test, futures of about 25 KB built by `self.bounded(async { ... })` and `bounded(pool.begin())`. Only the release profile trips the lint's size threshold, so `ops verify` (dev profile) is clean.

**Why it matters**: `ops qa` stops at release-lint, so its later legs (the ignored container tests, foundation-release, msrv-install, default-features) never run under the gate. Before TASK-0366 lifted the lettre advisories, `ops qa` stopped earlier at `ops deps`, which hid this.

**Origin**: discovered during TASK-0374 while verifying TASK-0366 (AC #2: ops qa runs past ops deps).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 cargo clippy --release --workspace --all-targets --all-features -- -D warnings passes (Box::pin the large futures or shrink them, not a blanket allow)
- [x] #2 ops qa runs through every leg, including the ignored container tests

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed at the two boxing points instead of at each of the 79 call sites: Store::bounded (crates/store/src/lib.rs) and rollup steps::postgres::bounded (crates/store/src/rollup/steps.rs) are now plain fns that Box::pin the wrapped future before building the returned one, so no store, rollup or caller future carries the ~25 KB sqlx begin() body inline. No allow added.

cargo clippy --release --workspace --all-targets --all-features -- -D warnings: clean. ops qa (worktree, ops 0.102.0 as mise.toml pins): 10/10, including test-ignored (container tests), foundation-release, msrv-install, default-features. Under the ops 0.98.2 on PATH (mise disable_tools ops), foundation-release reports dist.allow-dirty drift against that older template; with the pinned 0.102.0 there is none.
<!-- SECTION:NOTES:END -->
