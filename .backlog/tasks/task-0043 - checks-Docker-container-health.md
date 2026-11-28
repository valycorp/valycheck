---
id: TASK-0043
title: 'checks: Docker container health'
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
dedup_key: 'plan-p4-docker'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Container running/health status via Docker socket (bollard), configurable socket path. Adding a kind touches: core `Check` variant + serde, `checks::run`, form fields in the monitor editor (if p2-crud landed), metrics `kind` label.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Test against a mocked Docker API or testcontainers
<!-- AC:END -->
