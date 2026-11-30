---
id: TASK-0058
title: 'Auth: hashed, scoped API tokens and a read-only JSON API'
status: Done
assignee: []
created_date: '2026-11-30 21:02'
updated_date: '2026-11-30 21:17'
labels:
  - phase-7
  - auth
  - api
dependencies: []
parent_task_id: 'TASK-0055'
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'p7-api-tokens'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
API tokens for automation: created and revoked in the UI, shown once, stored hashed, each with scopes. They authenticate as `Authorization: Bearer` on a new read-only JSON API (`/api/v1/monitors`, `/api/v1/monitors/{id}`, alerts) and on `/metrics*` alongside `VALYCHECK_METRICS_TOKEN`. Split out of TASK-0055.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Handler tests for token create, revoke, scope checks and bearer auth on the API and metrics

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Hashed (SHA-256), scoped (read, metrics) API tokens with a /tokens page to create (shown once) and revoke; read-only JSON API at /api/v1/monitors, /api/v1/monitors/{id} and /api/v1/alerts behind Bearer tokens with the read scope; /metrics* accept a metrics-scoped token besides VALYCHECK_METRICS_TOKEN and are guarded once either exists. Store migration 0008. Decision recorded in plans/PLAN.md (2026-11-30).
<!-- SECTION:NOTES:END -->
