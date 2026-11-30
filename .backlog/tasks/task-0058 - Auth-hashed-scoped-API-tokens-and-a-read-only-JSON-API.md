---
id: TASK-0058
title: 'Auth: hashed, scoped API tokens and a read-only JSON API'
status: To Do
assignee: []
created_date: '2026-11-30 21:02'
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
- [ ] #1 Handler tests for token create, revoke, scope checks and bearer auth on the API and metrics
<!-- AC:END -->
