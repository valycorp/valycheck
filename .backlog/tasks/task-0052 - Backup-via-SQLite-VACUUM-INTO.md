---
id: TASK-0052
title: 'Backup via SQLite VACUUM INTO'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-6
  - store
  - ops
dependencies:
  - TASK-0020
parent_task_id: 'TASK-0007'
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'plan-p6-backup'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`valycheck backup <path>` subcommand and optional scheduled backup into the data dir with rotation. Document restore.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Backup of a live DB opens and passes integrity_check
<!-- AC:END -->
