---
id: TASK-0040
title: 'Wire scheduler transitions into the notify dispatcher'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 12:19'
labels:
  - phase-3
  - integration
dependencies:
  - TASK-0036
  - TASK-0038
  - TASK-0039
  - TASK-0027
parent_task_id: 'TASK-0004'
modified_files:
  - src/main.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p3-wire'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Binary subscribes the dispatcher to scheduler transitions; config reload updates routes/receivers live; notification send results feed the `/metrics` counters registered in phase 1.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 E2E: fixture monitor goes down → one webhook + one email; recovers → one resolved each
- [ ] #2 Reloading routes takes effect without restart
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0026 (feat/metrics): the counter is valycheck_notifications_total{receiver, result}; call Metrics::record_notification(receiver_name, sent_ok) with the same Metrics the web server serves.
<!-- SECTION:NOTES:END -->
