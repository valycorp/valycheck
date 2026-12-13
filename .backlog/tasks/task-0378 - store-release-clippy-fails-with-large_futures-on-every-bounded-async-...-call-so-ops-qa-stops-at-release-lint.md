---
id: TASK-0378
title: 'store: release clippy fails with large_futures on every bounded(async { ... }) call, so ops qa stops at release-lint'
status: To Do
assignee: []
created_date: '2026-12-13 00:08'
updated_date: '2026-12-13 00:13'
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
- [ ] #1 cargo clippy --release --workspace --all-targets --all-features -- -D warnings passes (Box::pin the large futures or shrink them, not a blanket allow)
- [ ] #2 ops qa runs through every leg, including the ignored container tests
<!-- AC:END -->
