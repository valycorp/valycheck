---
id: TASK-0099
title: 'FN-3: Alerts::start takes six positional handles under an allow(too_many_arguments)'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:20'
labels:
  - code-review-rust
  - structure
dependencies: []
parent_task_id: 'TASK-0152'
modified_files:
  - src/app/alerting.rs
  - src/app.rs
priority: low
ordinal: 1000
dedup_key: 'FN-3:src/app/alerting.rs:Alerts::start'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app/alerting.rs:214-225`, `src/app.rs:138-145`

**What**: `Alerts::start(file, store, metrics, base_url, maintenance, shutdown)` has six parameters, over the workspace's own `too-many-arguments-threshold = 5`, and suppresses the lint with `#[allow(clippy::too_many_arguments, ..)]`.

**Why it matters**: The single caller, `Parts::build`, already assembles the same handles; a small struct (or passing `&Settings` for `base_url`) removes the suppression.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Alerts::start takes at most five parameters, grouped by an options struct or existing types
- [x] #2 The allow(clippy::too_many_arguments) is removed

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0152: Alerts::start(file, base_url, Wiring) groups store, metrics, clock, maintenance and shutdown in a Wiring struct; the allow is removed. It returns the dispatcher future for the caller to supervise.

<!-- SECTION:NOTES:END -->
