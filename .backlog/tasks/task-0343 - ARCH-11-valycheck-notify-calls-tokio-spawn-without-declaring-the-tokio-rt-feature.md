---
id: TASK-0343
title: 'ARCH-11: valycheck-notify calls tokio::spawn without declaring the tokio `rt` feature'
status: Done
assignee: []
created_date: '2026-12-12 17:28'
updated_date: '2026-12-12 23:30'
labels:
  - code-review-rust
  - architecture
dependencies: []
parent_task_id: 'TASK-0362'
modified_files:
  - crates/notify/Cargo.toml
priority: low
ordinal: 1000
dedup_key: 'ARCH-11:crates/notify/Cargo.toml:dependencies.tokio'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/Cargo.toml:34` (used at `crates/notify/src/dispatch.rs:675`, `crates/notify/src/dispatch.rs:676`)

**What**: The crate's `[dependencies]` entry is `tokio = { workspace = true, features = ["macros", "sync", "time"] }`, but `Dispatcher::start_send` calls `tokio::spawn` twice, which needs the `rt` feature. The workspace declares tokio with `default-features = false`, so `rt` reaches this crate only through feature unification: `cargo tree -p valycheck-notify -e features -i tokio` shows it switched on by hyper-util (via reqwest) and other dependencies, not by this manifest. (`rt` is listed under `[dev-dependencies]` only.)

**Why it matters**: ARCH-11 asks each member to opt into the features it needs from a `default-features = false` workspace entry. As written the crate builds only because a dependency happens to enable `rt`; a reqwest/hyper-util/lettre upgrade or a feature trim that drops it breaks this crate's build with an error that points nowhere near the cause.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 crates/notify/Cargo.toml lists `rt` among the tokio features under [dependencies]
- [x] #2 The manifest names every tokio feature the non-test code uses (spawn, select!, sync channels, time)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.04; parent link cleared at triage so the wave can own it.

tokio features under [dependencies] are now macros, rt, sync, time, with a comment naming what each covers (spawn, select!, channels, sleeps/timeouts).

<!-- SECTION:NOTES:END -->
