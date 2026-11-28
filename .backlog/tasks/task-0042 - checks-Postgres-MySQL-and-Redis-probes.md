---
id: TASK-0042
title: 'checks: Postgres, MySQL and Redis probes'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-4
  - checks
dependencies:
  - TASK-0018
  - TASK-0020
parent_task_id: 'TASK-0005'
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'plan-p4-db'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Connect + optional query probe (`SELECT 1` default) with timeout. Consider sqlx (already a dep) for pg/mysql, `redis` crate for PING. Adding a kind touches: core `Check` variant + serde, `checks::run`, form fields in the monitor editor (if p2-crud landed), metrics `kind` label.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 testcontainers tests per engine (gated in CI)
<!-- AC:END -->
