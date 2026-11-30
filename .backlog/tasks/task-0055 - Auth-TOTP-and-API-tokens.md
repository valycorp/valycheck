---
id: TASK-0055
title: 'Auth: TOTP and API tokens'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-30 22:17'
labels:
  - phase-7
  - auth
dependencies:
  - TASK-0028
parent_task_id: 'TASK-0008'
modified_files: []
priority: low
ordinal: 1000
dedup_key: 'plan-p7-auth'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
TOTP second factor for the admin; hashed, scoped API tokens for automation.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Handler tests for TOTP enrol/verify and token auth

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Closed: split into TASK-0057 (TOTP, PR #49) and TASK-0058 (API tokens and JSON API, PR #50), both Done; their handler tests cover TOTP enrol/verify and token auth.
<!-- SECTION:NOTES:END -->
