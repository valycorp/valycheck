---
id: TASK-0042
title: 'checks: Postgres, MySQL and Redis probes'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 16:37'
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
- [x] #1 testcontainers tests per engine (gated in CI)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Implemented on feat/checks-db. Container tests (postgres:17-alpine, mysql:8.4, redis:7-alpine) live in crates/checks (sql.rs, redis.rs) and are #[ignore]d with a reason, so `ops test` stays Docker-free; `ops qa` runs them through its `test-ignored` leg, so the CI qa job covers them (skip without Docker except when CI is set). They use the docker CLI rather than the testcontainers crate to keep bollard out of the tree. Redis speaks RESP itself (no redis crate); rediss:// is not supported yet.
<!-- SECTION:NOTES:END -->
