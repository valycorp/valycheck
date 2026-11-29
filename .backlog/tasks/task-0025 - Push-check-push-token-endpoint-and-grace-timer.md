---
id: TASK-0025
title: 'Push check: /push/{token} endpoint and grace timer'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 22:36'
labels:
  - phase-1
  - checks
  - web
dependencies:
  - TASK-0024
  - TASK-0023
  - TASK-0020
parent_task_id: 'TASK-0002'
modified_files:
  - crates/web/src/push.rs
  - src/scheduler.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p1-push'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Passive check. `GET/POST /push/{token}` (random 128-bit+ token per monitor, constant-time compare, optional `status`/`msg`/`ping` query) records an Up outcome. Scheduler side: the monitor task waits for a push or the grace period; on grace expiry it records Down. No auth beyond the token.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Push within grace keeps Up; missing push → Pending/Down per retries
- [ ] #2 Unknown token → 404 without timing leak
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0018 (PR #9): checks::run returns a Down "push checks are passive" outcome for Push; the scheduler must never call run for Push monitors.
<!-- SECTION:NOTES:END -->
