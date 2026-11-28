---
id: TASK-0037
title: 'notify: minijinja templates with defaults per receiver'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-3
  - notify
dependencies:
  - TASK-0035
parent_task_id: 'TASK-0004'
modified_files:
  - crates/notify/src/template.rs
priority: medium
ordinal: 1000
dedup_key: 'plan-p3-tmpl'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
minijinja environment with default subject/body per receiver kind; user overrides in receiver config. Template context mirrors Alertmanager's (status, alerts, commonLabels, externalURL = VALYCHECK_BASE_URL). Templates validated at config load.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Default templates snapshot-tested
- [ ] #2 Broken user template fails config validation
<!-- AC:END -->
