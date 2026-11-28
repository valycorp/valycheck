---
id: TASK-0050
title: 'Maintenance windows (silences)'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-6
  - scheduler
  - notify
dependencies:
  - TASK-0035
  - TASK-0023
  - TASK-0033
parent_task_id: 'TASK-0007'
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'plan-p6-maint'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Windows (one-off and recurring, timezone-aware with jiff) matched by labels like silences. Matching monitors report `Health::Maintenance` (no Transitions → no alerts); notify also mutes matching alerts. UI + TOML definitions.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Recurring window DST test
- [ ] #2 Monitor in window produces no alert, resumes after
<!-- AC:END -->
