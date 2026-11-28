---
id: TASK-0016
title: 'core: rollup maths (uptime %, avg, p95)'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-1
  - core
dependencies:
  - TASK-0013
parent_task_id: 'TASK-0002'
modified_files:
  - crates/core/src/rollup.rs
priority: medium
ordinal: 1000
dedup_key: 'plan-p1-rollup'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Pure functions/types for bucket aggregates: up/down/maintenance counts, uptime %, avg and p95 response time, and merging buckets (minute→hour→day). p95 merge strategy must be documented (e.g. keep a small histogram per bucket, since p95s cannot be averaged).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Merge of buckets is associative (proptest)
- [ ] #2 Uptime % excludes maintenance/paused time per documented rule
<!-- AC:END -->
